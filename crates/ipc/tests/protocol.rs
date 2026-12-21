use std::net::Ipv4Addr;

use app_core::conf::DnsChoice;
use app_core::{Secret, WgKey};
use app_ipc::*;
use tokio::io::{AsyncWriteExt, duplex};

const SERVER_PUB: &str = "fBDBNyQwzgoMplxv42RcI9apIEhUNpFEZ13JPDL4WQQ=";
const FAKE_PRIV: &str = "UFJJVkFURS1LRVktRk9SLVRFU1RTLU9OTFktMDAwMDA=";

fn connect_message() -> ClientMessage {
    ClientMessage::Request {
        id: 7,
        request: Request::Connect(ConnectRequest {
            server_id: 1_009_800,
            endpoint: Ipv4Addr::new(187, 13, 199, 173),
            peer_public_key: WgKey::from_base64(SERVER_PUB).unwrap(),
            private_key: Secret::new(WgKey::from_base64(FAKE_PRIV).unwrap()),
            options: ConnectOptions {
                kill_switch: true,
                dns: DnsChoice::Custom(vec!["9.9.9.9".parse().unwrap()]),
                allow_lan: true,
            },
        }),
    }
}

#[tokio::test]
async fn connect_roundtrip() {
    let (mut a, mut b) = duplex(4096);
    write_frame(&mut a, &connect_message()).await.unwrap();
    let got: ClientMessage = read_frame(&mut b).await.unwrap().unwrap();
    let ClientMessage::Request {
        id: 7,
        request: Request::Connect(c),
    } = got
    else {
        panic!("unexpected message: {got:?}");
    };
    assert_eq!(c.server_id, 1_009_800);
    assert_eq!(c.private_key.expose().to_base64(), FAKE_PRIV);
    assert!(c.options.kill_switch);
    // Debug output of a received request never shows the private key.
    assert!(!format!("{c:?}").contains(FAKE_PRIV));
}

#[tokio::test]
async fn server_messages_roundtrip() {
    let (mut a, mut b) = duplex(4096);
    let msgs = vec![
        ServerMessage::HelloAck {
            protocol: PROTOCOL_VERSION,
            service_version: "0.1.0".into(),
        },
        ServerMessage::Response {
            id: 1,
            result: Err(IpcError::new(
                ErrorCode::ServerMismatch,
                "endpoint does not match",
            )),
        },
        ServerMessage::Event {
            event: Event::Stats(TunnelStats {
                rx_bytes: 1,
                tx_bytes: 2,
                last_handshake_unix_ms: Some(3),
                at_unix_ms: 4,
            }),
        },
        ServerMessage::Response {
            id: 2,
            result: Ok(Response::Status(StatusReport::disconnected(5))),
        },
    ];
    for m in &msgs {
        write_frame(&mut a, m).await.unwrap();
    }
    for m in &msgs {
        let got: ServerMessage = read_frame(&mut b).await.unwrap().unwrap();
        assert_eq!(&got, m);
    }
}

async fn read_raw(json: &str) -> Result<Option<ClientMessage>, FrameError> {
    let (mut a, mut b) = duplex(MAX_FRAME_LEN + 16);
    let len = u32::try_from(json.len()).unwrap();
    a.write_all(&len.to_le_bytes()).await.unwrap();
    a.write_all(json.as_bytes()).await.unwrap();
    drop(a);
    read_frame(&mut b).await
}

#[tokio::test]
async fn rejects_raw_config_or_path_in_connect() {
    for extra in [
        r#""conf":"[Interface]\nPostUp = calc.exe""#,
        r#""configPath":"C:\\Windows\\evil.conf""#,
        r#""port":1234"#,
    ] {
        let json = format!(
            r#"{{"type":"request","id":1,"request":{{"command":"connect","serverId":1,"endpoint":"1.2.3.4",
            "peerPublicKey":"{SERVER_PUB}","privateKey":"{FAKE_PRIV}",
            "options":{{"killSwitch":true,"dns":{{"kind":"nord"}}}},{extra}}}}}"#
        );
        let err = read_raw(&json).await.unwrap_err();
        assert!(matches!(err, FrameError::Malformed(_)), "{extra}: {err:?}");
    }
}

#[tokio::test]
async fn malformed_key_error_does_not_quote_payload() {
    let json = format!(
        r#"{{"type":"request","id":1,"request":{{"command":"connect","serverId":1,"endpoint":"1.2.3.4",
        "peerPublicKey":"{SERVER_PUB}","privateKey":"{}",
        "options":{{"killSwitch":true,"dns":{{"kind":"nord"}}}}}}}}"#,
        &FAKE_PRIV[..40]
    );
    let err = read_raw(&json).await.unwrap_err().to_string();
    assert!(!err.contains(&FAKE_PRIV[..20]), "{err}");
}

#[tokio::test]
async fn rejects_invalid_endpoint_and_unknown_command() {
    let bad_ip = format!(
        r#"{{"type":"request","id":1,"request":{{"command":"connect","serverId":1,"endpoint":"evil.example.com",
        "peerPublicKey":"{SERVER_PUB}","privateKey":"{FAKE_PRIV}",
        "options":{{"killSwitch":true,"dns":{{"kind":"nord"}}}}}}}}"#
    );
    assert!(read_raw(&bad_ip).await.is_err());
    let unknown = r#"{"type":"request","id":1,"request":{"command":"runScript","path":"x"}}"#;
    assert!(read_raw(unknown).await.is_err());
}

#[tokio::test]
async fn rejects_oversized_and_empty_frames() {
    let (mut a, mut b) = duplex(64);
    a.write_all(&u32::MAX.to_le_bytes()).await.unwrap();
    let err = read_frame::<_, ClientMessage>(&mut b).await.unwrap_err();
    assert!(matches!(err, FrameError::TooLarge(_)));

    let (mut a, mut b) = duplex(64);
    a.write_all(&0u32.to_le_bytes()).await.unwrap();
    let err = read_frame::<_, ClientMessage>(&mut b).await.unwrap_err();
    assert!(matches!(err, FrameError::Empty));
}

#[tokio::test]
async fn clean_eof_and_truncated_frame() {
    let (a, mut b) = duplex(64);
    drop(a);
    assert!(
        read_frame::<_, ClientMessage>(&mut b)
            .await
            .unwrap()
            .is_none()
    );

    let (mut a, mut b) = duplex(64);
    a.write_all(&10u32.to_le_bytes()).await.unwrap();
    a.write_all(b"{\"ty").await.unwrap();
    drop(a);
    assert!(read_frame::<_, ClientMessage>(&mut b).await.is_err());
}

#[test]
fn server_messages_use_camel_case_and_ok_error_results() {
    let ack = serde_json::to_value(ServerMessage::HelloAck {
        protocol: PROTOCOL_VERSION,
        service_version: "0.1.0".into(),
    })
    .unwrap();
    assert_eq!(
        ack,
        serde_json::json!({"type": "helloAck", "protocol": 1, "serviceVersion": "0.1.0"})
    );
    let ok = serde_json::to_value(ServerMessage::Response {
        id: 3,
        result: Ok(Response::Accepted),
    })
    .unwrap();
    assert_eq!(
        ok,
        serde_json::json!({"type": "response", "id": 3, "result": {"ok": {"kind": "accepted"}}})
    );
    let err = ServerMessage::Response {
        id: 4,
        result: Err(IpcError::new(ErrorCode::Busy, "busy")),
    };
    let json = serde_json::to_value(&err).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"type": "response", "id": 4, "result": {"error": {"code": "busy", "message": "busy"}}})
    );
    assert_eq!(serde_json::from_value::<ServerMessage>(json).unwrap(), err);
}

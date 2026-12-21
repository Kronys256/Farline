//! Protocol messages.

use std::net::Ipv4Addr;

use app_core::conf::DnsChoice;
use app_core::{PrivateKey, WgKey};
use serde::{Deserialize, Serialize};

/// Messages sent by the UI or the dev CLI.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum ClientMessage {
    Hello {
        protocol: u32,
        /// Free-form client name for the service log (`ui`, `devcli`).
        client: String,
    },
    Request {
        id: u64,
        request: Request,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "camelCase", deny_unknown_fields)]
pub enum Request {
    Connect(ConnectRequest),
    Disconnect,
    Status,
    /// Turns the connection into an event stream ([`ServerMessage::Event`]).
    Subscribe,
}

/// Everything the service needs to build a tunnel. The service builds the
/// configuration itself and checks the server against the NordVPN API.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectRequest {
    /// NordVPN server id, looked up again by the service.
    pub server_id: u64,
    /// Must equal the server's `station` according to the API.
    pub endpoint: Ipv4Addr,
    /// Must equal the server's WireGuard public key according to the API.
    pub peer_public_key: WgKey,
    pub private_key: PrivateKey,
    pub options: ConnectOptions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectOptions {
    pub kill_switch: bool,
    pub dns: DnsChoice,
    /// Keep the local network (printers, NAS, casting) reachable outside the
    /// tunnel. DNS to the local network stays blocked.
    #[serde(default)]
    pub allow_lan: bool,
}

impl Default for ConnectOptions {
    fn default() -> Self {
        Self {
            kill_switch: true,
            dns: DnsChoice::Nord,
            allow_lan: false,
        }
    }
}

/// Messages sent by the service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ServerMessage {
    HelloAck {
        protocol: u32,
        service_version: String,
    },
    Response {
        id: u64,
        /// `{"ok": ...}` or `{"error": {"code": ..., "message": ...}}`.
        #[serde(with = "outcome")]
        result: Result<Response, IpcError>,
    },
    Event {
        event: Event,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Response {
    /// `connect` accepted (progress follows as events) or `disconnect` done.
    Accepted,
    Status(StatusReport),
    Subscribed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Event {
    State(StatusReport),
    Stats(TunnelStats),
}

/// Connection states, as shown by the UI. `Connected` is only reported after a
/// real WireGuard handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TunnelState {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
    Disconnecting,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusReport {
    pub state: TunnelState,
    pub server: Option<ServerInfo>,
    /// Unix time in milliseconds when the current state was entered.
    pub since_unix_ms: u64,
    /// `true` while traffic outside the tunnel is blocked (WireGuard's own
    /// rules or the manager's transition guard).
    pub traffic_blocked: bool,
    pub conflict: Option<Conflict>,
    pub error: Option<IpcError>,
}

impl StatusReport {
    pub fn disconnected(since_unix_ms: u64) -> Self {
        Self {
            state: TunnelState::Disconnected,
            server: None,
            since_unix_ms,
            traffic_blocked: false,
            conflict: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub id: u64,
    pub hostname: String,
    pub endpoint: Ipv4Addr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelStats {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    /// Unix time in milliseconds of the last handshake, if any.
    pub last_handshake_unix_ms: Option<u64>,
    pub at_unix_ms: u64,
}

/// Something on the system prevents a clean connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Conflict {
    /// The official NordVPN app is connected: Internet traffic goes through
    /// one of its adapters.
    OfficialAppConnected,
    /// Another adapter (in practice the official NordVPN app, even when it is
    /// not connected) holds 10.5.0.2, the address NordLynx requires. The user
    /// has to quit that app.
    TunnelAddressInUse,
}

impl Conflict {
    /// English explanation for logs and the dev CLI (the UI translates the code).
    pub fn describe(self) -> &'static str {
        match self {
            Self::OfficialAppConnected => {
                "the official NordVPN app is connected: disconnect it first"
            }
            Self::TunnelAddressInUse => {
                "another network adapter uses 10.5.0.2, usually the official NordVPN app even when it is disconnected: quit it first"
            }
        }
    }
}

/// Stable error codes; the UI turns them into human sentences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    ProtocolMismatch,
    InvalidRequest,
    EndpointNotPublic,
    InvalidDns,
    ServerUnknown,
    ServerMismatch,
    ServerOffline,
    ApiUnreachable,
    ConflictOfficialApp,
    HandshakeTimeout,
    TunnelFailed,
    Busy,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[error("{code:?}: {message}")]
pub struct IpcError {
    pub code: ErrorCode,
    /// Developer-facing English detail. Never contains a secret.
    pub message: String,
}

impl IpcError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Serializes `Result` as `{"ok": value}` / `{"error": value}` instead of
/// serde's default `{"Ok": ...}` / `{"Err": ...}`.
mod outcome {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{IpcError, Response};

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    enum Outcome<T, E> {
        Ok(T),
        Error(E),
    }

    #[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
    pub fn serialize<S: Serializer>(
        result: &Result<Response, IpcError>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match result {
            Ok(v) => Outcome::<&Response, &IpcError>::Ok(v),
            Err(e) => Outcome::Error(e),
        }
        .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Result<Response, IpcError>, D::Error> {
        Ok(
            match Outcome::<Response, IpcError>::deserialize(deserializer)? {
                Outcome::Ok(v) => Ok(v),
                Outcome::Error(e) => Err(e),
            },
        )
    }
}

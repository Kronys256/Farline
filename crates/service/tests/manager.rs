//! Manager state machine against a fake backend and a fake NordVPN directory.

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use app_core::conf::DnsChoice;
use app_core::model::Server;
use app_core::{ApiError, Secret, WgKey};
use app_ipc::*;
use app_service::backend::{
    BackendError, GuardExtras, GuardMode, PersistedState, RawStats, ServerDirectory, TunnelBackend,
};
use app_service::manager::{Manager, Timeouts};

const SERVER_PUB: &str = "fBDBNyQwzgoMplxv42RcI9apIEhUNpFEZ13JPDL4WQQ=";
const OTHER_PUB: &str = "WBEzmcit5IBYxszAL6nW5wddp2TKnL+nuK2/z2evCWs=";
const FAKE_PRIV: &str = "UFJJVkFURS1LRVktRk9SLVRFU1RTLU9OTFktMDAwMDA=";
const STATION: Ipv4Addr = Ipv4Addr::new(187, 13, 199, 173);

#[derive(Default)]
struct FakeBackend {
    running: AtomicBool,
    /// When true, the tunnel "answers" handshakes.
    peer_answers: AtomicBool,
    conflict: AtomicBool,
    fail_start: AtomicBool,
    fail_guard: AtomicBool,
    starts: AtomicU32,
    guards: Mutex<Vec<GuardMode>>,
    lan: Mutex<Vec<bool>>,
    peers: Mutex<Vec<Option<Ipv4Addr>>>,
    conf: Mutex<Option<String>>,
    state: Mutex<Option<PersistedState>>,
    started_at: Mutex<Option<SystemTime>>,
}

impl FakeBackend {
    fn last_guard(&self) -> Option<GuardMode> {
        self.guards.lock().unwrap().last().copied()
    }
}

impl TunnelBackend for FakeBackend {
    fn conflict(&self) -> Option<Conflict> {
        self.conflict
            .load(Ordering::SeqCst)
            .then_some(Conflict::OfficialAppConnected)
    }
    fn set_guard(&self, mode: GuardMode, extras: GuardExtras) -> Result<(), BackendError> {
        if self.fail_guard.load(Ordering::SeqCst) && mode != GuardMode::Off {
            return Err(BackendError::new("firewall unavailable"));
        }
        self.guards.lock().unwrap().push(mode);
        self.lan.lock().unwrap().push(extras.lan);
        self.peers.lock().unwrap().push(extras.peer);
        Ok(())
    }
    fn start_tunnel(&self, conf: &Secret<String>) -> Result<(), BackendError> {
        if self.fail_start.load(Ordering::SeqCst) {
            return Err(BackendError::new("service creation failed"));
        }
        *self.conf.lock().unwrap() = Some(conf.expose().clone());
        self.restart_tunnel()
    }
    fn restart_tunnel(&self) -> Result<(), BackendError> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        self.running.store(true, Ordering::SeqCst);
        *self.started_at.lock().unwrap() = Some(SystemTime::now());
        Ok(())
    }
    fn stop_tunnel(&self) -> Result<(), BackendError> {
        self.running.store(false, Ordering::SeqCst);
        *self.conf.lock().unwrap() = None;
        Ok(())
    }
    fn tunnel_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
    fn stats(&self) -> Option<RawStats> {
        if !self.tunnel_running() {
            return None;
        }
        let hs = self
            .peer_answers
            .load(Ordering::SeqCst)
            .then(|| SystemTime::now() + Duration::from_millis(1));
        Some(RawStats {
            rx_bytes: 100,
            tx_bytes: 200,
            last_handshake: hs,
        })
    }
    fn load_state(&self) -> Option<PersistedState> {
        self.state.lock().unwrap().clone()
    }
    fn save_state(&self, state: Option<&PersistedState>) {
        *self.state.lock().unwrap() = state.cloned();
    }
}

struct FakeDirectory {
    server: Option<Server>,
    /// Shared, so a test can make the API fail after a first connection.
    fail: Arc<AtomicBool>,
}

impl ServerDirectory for FakeDirectory {
    fn lookup(&self, id: u64) -> impl Future<Output = Result<Option<Server>, ApiError>> + Send {
        std::future::ready(if self.fail.load(Ordering::SeqCst) {
            Err(ApiError::RateLimited)
        } else {
            Ok(self.server.clone().filter(|s| s.id == id))
        })
    }
}

fn server() -> Server {
    Server {
        id: 1_009_800,
        hostname: "fr1282.nordvpn.com".into(),
        name: "France #1282".into(),
        station: STATION,
        load: 13,
        online: true,
        country_code: Some("FR".into()),
        city_id: Some(2_867_102),
        city_name: Some("Marseille".into()),
        public_key: WgKey::from_base64(SERVER_PUB).unwrap(),
        p2p: true,
        virtual_location: false,
        version: Some("2.1.0".into()),
    }
}

fn request(kill_switch: bool) -> ConnectRequest {
    ConnectRequest {
        server_id: 1_009_800,
        endpoint: STATION,
        peer_public_key: WgKey::from_base64(SERVER_PUB).unwrap(),
        private_key: Secret::new(WgKey::from_base64(FAKE_PRIV).unwrap()),
        options: ConnectOptions {
            kill_switch,
            dns: DnsChoice::Nord,
            allow_lan: false,
        },
    }
}

fn timeouts() -> Timeouts {
    Timeouts {
        handshake: Duration::from_secs(2),
        tick: Duration::from_millis(100),
        stale_handshake: Duration::from_secs(180),
        restart_attempts: 2,
    }
}

fn setup(directory: FakeDirectory) -> (Arc<FakeBackend>, Manager<FakeBackend, FakeDirectory>) {
    let backend = Arc::new(FakeBackend::default());
    let manager = Manager::new(Arc::clone(&backend), directory, timeouts());
    (backend, manager)
}

fn ok_directory() -> FakeDirectory {
    FakeDirectory {
        server: Some(server()),
        fail: Arc::default(),
    }
}

async fn wait_for(
    manager: &Manager<FakeBackend, FakeDirectory>,
    state: TunnelState,
) -> StatusReport {
    for _ in 0..200 {
        let s = manager.status();
        if s.state == state {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("state {state:?} not reached, still {:?}", manager.status());
}

#[tokio::test]
async fn local_network_keeps_the_manager_guard_as_kill_switch() {
    let (backend, manager) = setup(ok_directory());
    backend.peer_answers.store(true, Ordering::SeqCst);
    let mut req = request(true);
    req.options.allow_lan = true;

    manager.connect(req).await.unwrap();
    let report = wait_for(&manager, TunnelState::Connected).await;

    assert!(report.traffic_blocked);
    // WireGuard's own blocking is off (no /0 route): the manager's guard,
    // with the local network let through, is the kill switch.
    let conf = backend.conf.lock().unwrap().clone().unwrap();
    assert!(conf.contains("AllowedIPs = 0.0.0.0/1, 128.0.0.0/1, ::/1, 8000::/1"));
    let guards = backend.guards.lock().unwrap().clone();
    assert_eq!(guards, vec![GuardMode::BlockAll, GuardMode::Tunnel]);
    assert_eq!(*backend.lan.lock().unwrap(), vec![true, true]);
    assert!(backend.load_state().unwrap().allow_lan);
}

#[tokio::test]
async fn connects_after_handshake_with_kill_switch() {
    let (backend, manager) = setup(ok_directory());
    backend.peer_answers.store(true, Ordering::SeqCst);
    let mut events = manager.subscribe();

    manager.connect(request(true)).await.unwrap();
    let report = wait_for(&manager, TunnelState::Connected).await;

    assert_eq!(report.server.unwrap().hostname, "fr1282.nordvpn.com");
    assert!(report.traffic_blocked);
    let conf = backend.conf.lock().unwrap().clone().unwrap();
    assert!(conf.contains("AllowedIPs = 0.0.0.0/0, ::/0"));
    assert!(conf.contains(&format!("Endpoint = {STATION}:51820")));
    // Everything blocked while starting, then only the tunnel let through.
    let guards = backend.guards.lock().unwrap().clone();
    assert_eq!(guards, vec![GuardMode::BlockAll, GuardMode::Tunnel]);
    assert!(backend.load_state().is_some());

    let mut seen = Vec::new();
    while let Ok(Event::State(s)) = events.try_recv() {
        seen.push(s.state);
    }
    assert_eq!(seen.first(), Some(&TunnelState::Connecting));
    assert_eq!(seen.last(), Some(&TunnelState::Connected));
}

#[tokio::test]
async fn without_kill_switch_ipv6_stays_blocked() {
    let (backend, manager) = setup(ok_directory());
    backend.peer_answers.store(true, Ordering::SeqCst);
    manager.connect(request(false)).await.unwrap();
    let report = wait_for(&manager, TunnelState::Connected).await;
    assert!(!report.traffic_blocked);
    assert_eq!(backend.last_guard(), Some(GuardMode::BlockIpv6));
    let conf = backend.conf.lock().unwrap().clone().unwrap();
    assert!(conf.contains("AllowedIPs = 0.0.0.0/1, 128.0.0.0/1, ::/1, 8000::/1"));
}

#[tokio::test]
async fn rejects_invalid_requests_synchronously() {
    let (backend, manager) = setup(ok_directory());
    let mut bad = request(true);
    bad.endpoint = Ipv4Addr::new(192, 168, 1, 10);
    assert_eq!(
        manager.connect(bad).await.unwrap_err().code,
        ErrorCode::EndpointNotPublic
    );
    let mut bad = request(true);
    bad.options.dns = DnsChoice::Custom(vec!["10.0.0.1".parse().unwrap()]);
    assert_eq!(
        manager.connect(bad).await.unwrap_err().code,
        ErrorCode::InvalidDns
    );
    assert_eq!(backend.starts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn refuses_when_official_app_is_connected() {
    let (backend, manager) = setup(ok_directory());
    backend.conflict.store(true, Ordering::SeqCst);
    let err = manager.connect(request(true)).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::ConflictOfficialApp);
    assert_eq!(manager.status().state, TunnelState::Disconnected);
}

#[tokio::test]
async fn refuses_endpoint_or_key_not_matching_the_api() {
    for tamper in [0, 1] {
        let (backend, manager) = setup(ok_directory());
        let mut req = request(true);
        if tamper == 0 {
            req.endpoint = Ipv4Addr::new(185, 1, 2, 3); // attacker's server
        } else {
            req.peer_public_key = WgKey::from_base64(OTHER_PUB).unwrap();
        }
        manager.connect(req).await.unwrap();
        let report = wait_for(&manager, TunnelState::Error).await;
        assert_eq!(report.error.unwrap().code, ErrorCode::ServerMismatch);
        assert_eq!(
            backend.starts.load(Ordering::SeqCst),
            0,
            "nothing must be started"
        );
        assert!(backend.guards.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn unknown_server_and_api_failure() {
    let (_, manager) = setup(FakeDirectory {
        server: None,
        fail: Arc::default(),
    });
    manager.connect(request(true)).await.unwrap();
    assert_eq!(
        wait_for(&manager, TunnelState::Error)
            .await
            .error
            .unwrap()
            .code,
        ErrorCode::ServerUnknown
    );

    let (_, manager) = setup(FakeDirectory {
        server: Some(server()),
        fail: Arc::new(AtomicBool::new(true)),
    });
    manager.connect(request(true)).await.unwrap();
    assert_eq!(
        wait_for(&manager, TunnelState::Error)
            .await
            .error
            .unwrap()
            .code,
        ErrorCode::ApiUnreachable
    );
}

#[tokio::test]
async fn failed_switch_keeps_the_tunnel_and_its_start_time() {
    let fail = Arc::new(AtomicBool::new(false));
    let (backend, manager) = setup(FakeDirectory {
        server: Some(server()),
        fail: Arc::clone(&fail),
    });
    backend.peer_answers.store(true, Ordering::SeqCst);
    manager.connect(request(true)).await.unwrap();
    let connected = wait_for(&manager, TunnelState::Connected).await;
    tokio::time::sleep(Duration::from_millis(30)).await;

    // The API cannot be reached for the switch: nothing is touched.
    fail.store(true, Ordering::SeqCst);
    let mut events = manager.subscribe();
    manager.connect(request(true)).await.unwrap();
    let report = loop {
        if let Event::State(s) = events.recv().await.unwrap()
            && s.state != TunnelState::Connecting
        {
            break s;
        }
    };
    assert_eq!(report.state, TunnelState::Connected);
    assert_eq!(report.error.unwrap().code, ErrorCode::ApiUnreachable);
    assert_eq!(
        report.since_unix_ms, connected.since_unix_ms,
        "the tunnel never dropped"
    );
    assert_eq!(backend.starts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn handshake_timeout_cleans_up() {
    let (backend, manager) = setup(ok_directory());
    manager.connect(request(true)).await.unwrap();
    let report = wait_for(&manager, TunnelState::Error).await;
    assert_eq!(report.error.unwrap().code, ErrorCode::HandshakeTimeout);
    assert!(!backend.tunnel_running());
    assert!(backend.load_state().is_none());
    // First connection attempt: nothing to protect, traffic is released.
    assert_eq!(backend.last_guard(), Some(GuardMode::Off));
    assert!(!report.traffic_blocked);
}

#[tokio::test]
async fn start_failure_is_reported() {
    let (backend, manager) = setup(ok_directory());
    backend.fail_start.store(true, Ordering::SeqCst);
    manager.connect(request(true)).await.unwrap();
    let report = wait_for(&manager, TunnelState::Error).await;
    assert_eq!(report.error.unwrap().code, ErrorCode::TunnelFailed);
}

#[tokio::test]
async fn disconnect_releases_everything() {
    let (backend, manager) = setup(ok_directory());
    backend.peer_answers.store(true, Ordering::SeqCst);
    manager.connect(request(true)).await.unwrap();
    wait_for(&manager, TunnelState::Connected).await;
    manager.disconnect().await;
    let report = manager.status();
    assert_eq!(report.state, TunnelState::Disconnected);
    assert!(!report.traffic_blocked);
    assert!(!backend.tunnel_running());
    assert!(backend.conf.lock().unwrap().is_none());
    assert!(backend.load_state().is_none());
    assert_eq!(backend.last_guard(), Some(GuardMode::Off));
}

#[tokio::test]
async fn crashed_tunnel_is_blocked_then_restarted() {
    let (backend, manager) = setup(ok_directory());
    backend.peer_answers.store(true, Ordering::SeqCst);
    manager.connect(request(true)).await.unwrap();
    wait_for(&manager, TunnelState::Connected).await;

    // The tunnel process dies.
    backend.running.store(false, Ordering::SeqCst);
    manager.tick().await;
    let report = manager.status();
    assert_eq!(report.state, TunnelState::Reconnecting);
    assert!(report.traffic_blocked);
    assert_eq!(backend.last_guard(), Some(GuardMode::BlockAll));
    assert_eq!(backend.starts.load(Ordering::SeqCst), 2);

    // Next tick: fresh handshake, back to connected through the new adapter.
    manager.tick().await;
    assert_eq!(manager.status().state, TunnelState::Connected);
    assert_eq!(backend.last_guard(), Some(GuardMode::Tunnel));
}

#[tokio::test]
async fn gives_up_after_restart_attempts_but_keeps_blocking() {
    let (backend, manager) = setup(ok_directory());
    backend.peer_answers.store(true, Ordering::SeqCst);
    manager.connect(request(true)).await.unwrap();
    wait_for(&manager, TunnelState::Connected).await;
    for _ in 0..3 {
        backend.running.store(false, Ordering::SeqCst);
        manager.tick().await;
    }
    let report = manager.status();
    assert_eq!(report.state, TunnelState::Error);
    assert!(report.traffic_blocked);
    assert_eq!(backend.last_guard(), Some(GuardMode::BlockAll));
}

#[tokio::test]
async fn init_adopts_running_tunnel_and_resumes_protection() {
    let info = ServerInfo {
        id: 1,
        hostname: "fr1.nordvpn.com".into(),
        endpoint: STATION,
    };
    // Running tunnel: adopted as connected.
    let (backend, manager) = setup(ok_directory());
    backend.save_state(Some(&PersistedState {
        server: info.clone(),
        kill_switch: true,
        allow_lan: false,
    }));
    backend.running.store(true, Ordering::SeqCst);
    manager.init().await;
    assert_eq!(manager.status().state, TunnelState::Connected);
    assert_eq!(backend.last_guard(), Some(GuardMode::Tunnel));
    // Without the server's address, the guard would block the tunnel itself.
    assert_eq!(*backend.peers.lock().unwrap(), vec![Some(STATION)]);

    // Dead tunnel with kill switch: traffic stays blocked while reconnecting.
    let (backend, manager) = setup(ok_directory());
    backend.save_state(Some(&PersistedState {
        server: info,
        kill_switch: true,
        allow_lan: false,
    }));
    manager.init().await;
    assert_eq!(manager.status().state, TunnelState::Reconnecting);
    assert_eq!(backend.last_guard(), Some(GuardMode::BlockAll));

    // Nothing persisted: clean slate.
    let (backend, manager) = setup(ok_directory());
    backend.running.store(true, Ordering::SeqCst);
    manager.init().await;
    assert_eq!(manager.status().state, TunnelState::Disconnected);
    assert!(!backend.tunnel_running());
}

#[tokio::test]
async fn session_speaks_the_protocol() {
    let (backend, manager) = setup(ok_directory());
    backend.peer_answers.store(true, Ordering::SeqCst);
    let (client, server_side) = tokio::io::duplex(16 * 1024);
    let m = manager.clone();
    let task = tokio::spawn(async move { app_service::session::serve(server_side, m).await });

    let (mut rd, mut wr) = tokio::io::split(client);
    write_frame(
        &mut wr,
        &ClientMessage::Hello {
            protocol: PROTOCOL_VERSION,
            client: "test".into(),
        },
    )
    .await
    .unwrap();
    let ack: ServerMessage = read_frame(&mut rd).await.unwrap().unwrap();
    assert!(matches!(
        ack,
        ServerMessage::HelloAck {
            protocol: PROTOCOL_VERSION,
            ..
        }
    ));

    write_frame(
        &mut wr,
        &ClientMessage::Request {
            id: 1,
            request: Request::Connect(request(true)),
        },
    )
    .await
    .unwrap();
    let resp: ServerMessage = read_frame(&mut rd).await.unwrap().unwrap();
    assert_eq!(
        resp,
        ServerMessage::Response {
            id: 1,
            result: Ok(Response::Accepted)
        }
    );

    write_frame(
        &mut wr,
        &ClientMessage::Request {
            id: 2,
            request: Request::Subscribe,
        },
    )
    .await
    .unwrap();
    let resp: ServerMessage = read_frame(&mut rd).await.unwrap().unwrap();
    assert_eq!(
        resp,
        ServerMessage::Response {
            id: 2,
            result: Ok(Response::Subscribed)
        }
    );
    // Events until connected.
    loop {
        let msg: ServerMessage = read_frame(&mut rd).await.unwrap().unwrap();
        if let ServerMessage::Event {
            event: Event::State(s),
        } = msg
            && s.state == TunnelState::Connected
        {
            break;
        }
    }
    drop(wr);
    drop(rd);
    task.await.unwrap().ok();
}

#[tokio::test]
async fn session_rejects_wrong_protocol() {
    let (_, manager) = setup(ok_directory());
    let (client, server_side) = tokio::io::duplex(4096);
    tokio::spawn(async move { app_service::session::serve(server_side, manager).await });
    let (mut rd, mut wr) = tokio::io::split(client);
    write_frame(
        &mut wr,
        &ClientMessage::Hello {
            protocol: 999,
            client: "old".into(),
        },
    )
    .await
    .unwrap();
    let msg: ServerMessage = read_frame(&mut rd).await.unwrap().unwrap();
    let ServerMessage::Response { result: Err(e), .. } = msg else {
        panic!("{msg:?}")
    };
    assert_eq!(e.code, ErrorCode::ProtocolMismatch);
}

#[cfg(windows)]
#[tokio::test]
async fn named_pipe_end_to_end() {
    use app_ipc::client::{ClientError, ManagerClient, ServerCheck};
    use app_service::platform::windows::pipe;

    let _ = tracing_subscriber::fmt()
        .with_env_filter("debug")
        .with_test_writer()
        .try_init();
    let name = format!(r"\\.\pipe\{}-test-{}", app_brand::ID, std::process::id());
    let (backend, manager) = setup(ok_directory());
    backend.peer_answers.store(true, Ordering::SeqCst);
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = {
        let name = name.clone();
        tokio::spawn(async move {
            pipe::serve_on(&name, manager, async {
                let _ = stop_rx.await;
            })
            .await
        })
    };

    // The pipe ACL lets this (interactive, non-elevated) user in.
    let mut client = loop {
        match ManagerClient::connect_at(&name, "test", ServerCheck::Unverified).await {
            Ok(c) => break c,
            Err(ClientError::ServiceNotRunning) => {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Err(e) => panic!("{e:?}"),
        }
    };
    assert_eq!(client.service_version, env!("CARGO_PKG_VERSION"));
    let Response::Status(s) = client.request(Request::Status).await.unwrap() else {
        panic!("expected a status")
    };
    assert_eq!(s.state, TunnelState::Disconnected);
    client.request(Request::Subscribe).await.unwrap();
    client
        .request(Request::Connect(request(true)))
        .await
        .unwrap();
    loop {
        if let Event::State(s) = client.next_event().await.unwrap()
            && s.state == TunnelState::Connected
        {
            break;
        }
    }

    // Another process (here: another server) cannot take over the pipe name.
    let (_, squatter) = setup(ok_directory());
    assert!(
        pipe::serve_on(&name, squatter, std::future::ready(()))
            .await
            .is_err()
    );

    // In production the client only talks to the manager service:
    // this test process is not it.
    let err = ManagerClient::connect_at(&name, "test", ServerCheck::Service)
        .await
        .unwrap_err();
    assert!(matches!(err, ClientError::UntrustedServer { .. }), "{err}");

    drop(client);
    stop_tx.send(()).unwrap();
    server.await.unwrap().unwrap();
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn unix_socket_end_to_end() {
    use app_ipc::client::{ClientError, ManagerClient, ServerCheck};
    use app_service::platform::linux::socket;

    let dir = std::env::temp_dir().join(format!("{}-test-{}", app_brand::ID, std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("manager.sock").to_str().unwrap().to_owned();
    let (backend, manager) = setup(ok_directory());
    backend.peer_answers.store(true, Ordering::SeqCst);
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<()>();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = {
        let path = path.clone();
        tokio::spawn(async move {
            let ready = || ready_tx.send(()).unwrap();
            socket::serve_on(&path, manager, ready, async {
                let _ = stop_rx.await;
            })
            .await
        })
    };
    ready_rx.await.unwrap();

    let mut client = ManagerClient::connect_at(&path, "test", ServerCheck::Unverified)
        .await
        .unwrap();
    client.request(Request::Subscribe).await.unwrap();
    client
        .request(Request::Connect(request(true)))
        .await
        .unwrap();
    loop {
        if let Event::State(s) = client.next_event().await.unwrap()
            && s.state == TunnelState::Connected
        {
            break;
        }
    }

    // A second manager does not take the socket of a running one.
    let (_, second) = setup(ok_directory());
    assert!(
        socket::serve_on(&path, second, || {}, std::future::ready(()))
            .await
            .is_err()
    );
    // In production the client only talks to the service's own socket.
    let err = ManagerClient::connect_at(&path, "test", ServerCheck::Service).await;
    assert!(err.is_err(), "{err:?}");

    drop(client);
    stop_tx.send(()).unwrap();
    server.await.unwrap().unwrap();
    assert!(matches!(
        ManagerClient::connect_at(&path, "test", ServerCheck::Unverified).await,
        Err(ClientError::ServiceNotRunning)
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn a_kill_switch_that_cannot_be_enforced_fails_the_connection() {
    let (backend, manager) = setup(ok_directory());
    backend.peer_answers.store(true, Ordering::SeqCst);
    backend.fail_guard.store(true, Ordering::SeqCst);

    manager.connect(request(true)).await.unwrap();
    let report = wait_for(&manager, TunnelState::Error).await;

    assert_eq!(report.error.unwrap().code, ErrorCode::TunnelFailed);
    assert_eq!(backend.starts.load(Ordering::SeqCst), 0);
}

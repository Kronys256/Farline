//! Connection state machine of the manager service.
//!
//! The manager owns the authoritative connection state. It never trusts the
//! client: requests are validated, the server is looked up again in the
//! NordVPN API, and the configuration is built here from typed values.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use app_core::Secret;
use app_core::conf::{ConfError, TunnelSpec, validate_dns};
use app_core::model::Server;
use app_ipc::{
    ConnectOptions, ConnectRequest, ErrorCode, Event, IpcError, ServerInfo, StatusReport,
    TunnelState, TunnelStats,
};
use tokio::sync::broadcast;
use tracing::{info, warn};

use crate::backend::{
    GuardExtras, GuardMode, PersistedState, RawStats, ServerDirectory, TunnelBackend,
};

#[derive(Debug, Clone, Copy)]
pub struct Timeouts {
    /// Time allowed for the first WireGuard handshake.
    pub handshake: Duration,
    /// Monitor period (stats, tunnel health).
    pub tick: Duration,
    /// A handshake older than this while connected means the peer is unreachable.
    pub stale_handshake: Duration,
    /// Automatic restarts of a crashed tunnel before giving up.
    pub restart_attempts: u32,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            handshake: Duration::from_secs(15),
            tick: Duration::from_secs(1),
            stale_handshake: Duration::from_secs(180),
            restart_attempts: 3,
        }
    }
}

struct Inner {
    report: StatusReport,
    kill_switch: bool,
    allow_lan: bool,
    /// Handshakes before this instant do not count (set at each (re)start).
    handshake_baseline: SystemTime,
    restarts: u32,
}

struct Shared<B, D> {
    backend: Arc<B>,
    directory: D,
    timeouts: Timeouts,
    inner: Mutex<Inner>,
    events: broadcast::Sender<Event>,
    /// Serializes operations that touch the system.
    op_lock: tokio::sync::Mutex<()>,
    /// Incremented by every connect/disconnect: an older operation stops early.
    generation: AtomicU64,
}

pub struct Manager<B, D>(Arc<Shared<B, D>>);

impl<B, D> Clone for Manager<B, D> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<B, D> std::fmt::Debug for Manager<B, D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Manager")
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn to_ms(t: SystemTime) -> Option<u64> {
    t.duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn conf_error(e: &ConfError) -> IpcError {
    let code = match e {
        ConfError::EndpointNotPublic(_) | ConfError::SameKeys => ErrorCode::EndpointNotPublic,
        ConfError::DnsCount | ConfError::DnsNotAllowed(_) => ErrorCode::InvalidDns,
    };
    IpcError::new(code, e.to_string())
}

/// Checks a request before anything is touched. Pure, for unit tests.
pub fn validate_request(req: &ConnectRequest) -> Result<(), IpcError> {
    if !app_core::conf::is_public_unicast_v4(req.endpoint) {
        return Err(IpcError::new(
            ErrorCode::EndpointNotPublic,
            format!("{} is not a public unicast IPv4 address", req.endpoint),
        ));
    }
    validate_dns(&req.options.dns).map_err(|e| conf_error(&e))?;
    if req.private_key.expose() == &req.peer_public_key {
        return Err(IpcError::new(
            ErrorCode::InvalidRequest,
            "private and public keys are identical",
        ));
    }
    Ok(())
}

/// Checks that the server returned by the API matches the request.
pub fn verify_server(req: &ConnectRequest, server: Option<&Server>) -> Result<(), IpcError> {
    let Some(server) = server else {
        return Err(IpcError::new(
            ErrorCode::ServerUnknown,
            format!("server {} is not a NordVPN WireGuard server", req.server_id),
        ));
    };
    if server.station != req.endpoint || server.public_key != req.peer_public_key {
        return Err(IpcError::new(
            ErrorCode::ServerMismatch,
            format!(
                "endpoint or public key does not match server {}",
                server.hostname
            ),
        ));
    }
    if !server.online {
        return Err(IpcError::new(
            ErrorCode::ServerOffline,
            format!("{} is offline", server.hostname),
        ));
    }
    Ok(())
}

impl<B: TunnelBackend, D: ServerDirectory> Manager<B, D> {
    pub fn new(backend: Arc<B>, directory: D, timeouts: Timeouts) -> Self {
        let (events, _) = broadcast::channel(64);
        Self(Arc::new(Shared {
            backend,
            directory,
            timeouts,
            inner: Mutex::new(Inner {
                report: StatusReport::disconnected(now_ms()),
                kill_switch: true,
                allow_lan: false,
                handshake_baseline: SystemTime::now(),
                restarts: 0,
            }),
            events,
            op_lock: tokio::sync::Mutex::new(()),
            generation: AtomicU64::new(0),
        }))
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        // A poisoned lock only means a panic elsewhere: the state is still usable.
        self.0
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn status(&self) -> StatusReport {
        self.inner().report.clone()
    }

    /// Status plus a fresh conflict check (asked by clients on demand).
    pub async fn status_with_conflict(&self) -> StatusReport {
        let mut report = self.status();
        report.conflict = self.blocking(super::backend::TunnelBackend::conflict).await;
        report
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.0.events.subscribe()
    }

    fn set_state(&self, update: impl FnOnce(&mut StatusReport)) {
        let report = {
            let mut inner = self.inner();
            let before = inner.report.state;
            let since_before = inner.report.since_unix_ms;
            update(&mut inner.report);
            // A restored report keeps its own start time (a failed switch
            // leaves the running tunnel as it was).
            if inner.report.state != before && inner.report.since_unix_ms == since_before {
                inner.report.since_unix_ms = now_ms();
                info!(from = ?before, to = ?inner.report.state, "state change");
            }
            inner.report.clone()
        };
        let _ = self.0.events.send(Event::State(report));
    }

    async fn blocking<T: Send + 'static>(&self, f: impl FnOnce(&B) -> T + Send + 'static) -> T {
        let backend = Arc::clone(&self.0.backend);
        tokio::task::spawn_blocking(move || f(&backend))
            .await
            .expect("backend task panicked")
    }

    /// Applies a firewall guard. While everything is blocked, the endpoint of
    /// the current server stays reachable so that the tunnel can handshake.
    /// Returns whether the rules are in place.
    fn guard(&self, mode: GuardMode) -> bool {
        let extras = GuardExtras {
            peer: self.status().server.map(|s| s.endpoint),
            lan: self.inner().allow_lan,
        };
        if let Err(e) = self.0.backend.set_guard(mode, extras) {
            warn!(?mode, error = %e, "could not apply firewall guard");
            return false;
        }
        true
    }

    /// The kill switch was asked for and cannot be enforced: rather than run
    /// unprotected, the connection fails.
    async fn fail_unguarded(&self, was_protected: bool) {
        self.fail_after_touching(
            was_protected,
            IpcError::new(
                ErrorCode::TunnelFailed,
                "the firewall rules of the kill switch could not be applied",
            ),
        )
        .await;
    }

    /// Restores state after a manager restart: adopts a running tunnel, or
    /// resumes protection if the tunnel died while the kill switch was on.
    pub async fn init(&self) {
        let persisted = self.blocking(TunnelBackend::load_state).await;
        let running = self.blocking(TunnelBackend::tunnel_running).await;
        match persisted {
            Some(state) if running => {
                info!(server = %state.server.hostname, "adopting running tunnel");
                {
                    let mut inner = self.inner();
                    inner.kill_switch = state.kill_switch;
                    inner.allow_lan = state.allow_lan;
                    inner.handshake_baseline = SystemTime::UNIX_EPOCH;
                }
                // The server first: the guard lets its address through.
                self.set_state(|r| {
                    r.state = TunnelState::Connected;
                    r.server = Some(state.server);
                    r.traffic_blocked = state.kill_switch;
                    r.error = None;
                });
                self.guard(if state.kill_switch {
                    GuardMode::Tunnel
                } else {
                    GuardMode::BlockIpv6
                });
            }
            Some(state) if state.kill_switch => {
                warn!("tunnel was down at startup with kill switch on: keeping traffic blocked");
                {
                    let mut inner = self.inner();
                    inner.kill_switch = true;
                    inner.allow_lan = state.allow_lan;
                    inner.restarts = 0;
                }
                self.set_state(|r| {
                    r.state = TunnelState::Reconnecting;
                    r.server = Some(state.server);
                    r.traffic_blocked = true;
                });
                self.guard(GuardMode::BlockAll);
            }
            _ => {
                if running || persisted.is_some() {
                    info!("cleaning up a stale tunnel");
                    let _ = self.blocking(TunnelBackend::stop_tunnel).await;
                }
                self.blocking(|b| b.save_state(None)).await;
                self.guard(GuardMode::Off);
            }
        }
    }

    /// Validates the request, then brings the tunnel up in the background.
    /// Progress and failures are reported as state events.
    pub async fn connect(&self, req: ConnectRequest) -> Result<(), IpcError> {
        validate_request(&req)?;
        if let Some(c) = self.blocking(super::backend::TunnelBackend::conflict).await {
            return Err(IpcError::new(ErrorCode::ConflictOfficialApp, c.describe()));
        }
        let generation = self.0.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let this = self.clone();
        tokio::spawn(async move { this.bring_up(generation, req).await });
        Ok(())
    }

    fn superseded(&self, generation: u64) -> bool {
        self.0.generation.load(Ordering::SeqCst) != generation
    }

    #[allow(clippy::too_many_lines)]
    async fn bring_up(&self, generation: u64, req: ConnectRequest) {
        let _op = self.0.op_lock.lock().await;
        if self.superseded(generation) {
            return;
        }
        let previous = self.status();
        let was_protected = matches!(
            previous.state,
            TunnelState::Connected | TunnelState::Reconnecting
        ) || previous.traffic_blocked;
        let ConnectOptions {
            kill_switch,
            dns,
            allow_lan,
        } = req.options.clone();

        self.set_state(|r| {
            r.state = TunnelState::Connecting;
            r.error = None;
            r.conflict = None;
        });

        // Phase A: verification. Nothing on the system is touched yet.
        let server = match self.0.directory.lookup(req.server_id).await {
            Ok(s) => s,
            Err(e) => {
                warn!(error = %e, "server lookup failed");
                let err = IpcError::new(ErrorCode::ApiUnreachable, e.to_string());
                self.fail_before_touching(&previous, err);
                return;
            }
        };
        if let Err(err) = verify_server(&req, server.as_ref()) {
            warn!(code = ?err.code, "server verification failed");
            self.fail_before_touching(&previous, err);
            return;
        }
        let server = server.expect("verified above");
        let info = ServerInfo {
            id: server.id,
            hostname: server.hostname.clone(),
            endpoint: server.station,
        };
        let spec = TunnelSpec {
            private_key: req.private_key,
            peer_public_key: server.public_key,
            endpoint: server.station,
            dns,
            kill_switch,
            allow_lan,
        };
        let conf = match spec.render() {
            Ok(c) => c,
            Err(e) => {
                self.fail_before_touching(&previous, conf_error(&e));
                return;
            }
        };
        drop(spec);
        if self.superseded(generation) {
            return;
        }
        self.set_state(|r| r.server = Some(info.clone()));

        // Phase B: bring the tunnel up.
        let baseline = SystemTime::now();
        {
            let mut inner = self.inner();
            inner.kill_switch = kill_switch;
            inner.allow_lan = allow_lan;
            inner.handshake_baseline = baseline;
            inner.restarts = 0;
        }
        if kill_switch {
            if !self.guard(GuardMode::BlockAll) {
                self.fail_unguarded(was_protected).await;
                return;
            }
            self.set_state(|r| r.traffic_blocked = true);
        }
        let started = self
            .blocking(move |b| {
                let conf: Secret<String> = conf;
                if b.tunnel_running() {
                    b.stop_tunnel()?;
                }
                b.start_tunnel(&conf)
            })
            .await;
        if let Err(e) = started {
            warn!(error = %e, "tunnel start failed");
            self.fail_after_touching(
                was_protected && kill_switch,
                IpcError::new(ErrorCode::TunnelFailed, e.to_string()),
            )
            .await;
            return;
        }
        let persisted = PersistedState {
            server: info,
            kill_switch,
            allow_lan,
        };
        self.blocking(move |b| b.save_state(Some(&persisted))).await;
        // The adapter exists once the tunnel service reports running: with the
        // kill switch, let the tunnel through but keep blocking everything
        // else, so that a crash of the tunnel process leaves no gap.
        let guarded = self.guard(if kill_switch {
            GuardMode::Tunnel
        } else {
            GuardMode::BlockIpv6
        });
        if kill_switch && !guarded {
            self.fail_unguarded(was_protected).await;
            return;
        }

        // Wait for a real handshake.
        let deadline = tokio::time::Instant::now() + self.0.timeouts.handshake;
        loop {
            if self.superseded(generation) {
                return;
            }
            let stats = self.blocking(TunnelBackend::stats).await;
            if stats
                .and_then(|s| s.last_handshake)
                .is_some_and(|h| h >= baseline)
            {
                info!("handshake completed");
                self.set_state(|r| {
                    r.state = TunnelState::Connected;
                    r.traffic_blocked = kill_switch;
                });
                return;
            }
            if tokio::time::Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        warn!("no handshake before timeout");
        self.fail_after_touching(
            was_protected && kill_switch,
            IpcError::new(
                ErrorCode::HandshakeTimeout,
                "the server did not answer the WireGuard handshake",
            ),
        )
        .await;
    }

    /// A failure before the system was touched: a running tunnel is kept.
    fn fail_before_touching(&self, previous: &StatusReport, err: IpcError) {
        if previous.state == TunnelState::Connected {
            let mut restored = previous.clone();
            restored.error = Some(err);
            self.set_state(|r| *r = restored);
        } else {
            self.set_state(|r| {
                r.state = TunnelState::Error;
                r.error = Some(err);
            });
        }
    }

    async fn fail_after_touching(&self, keep_blocking: bool, err: IpcError) {
        let _ = self.blocking(TunnelBackend::stop_tunnel).await;
        self.blocking(|b| b.save_state(None)).await;
        self.guard(if keep_blocking {
            GuardMode::BlockAll
        } else {
            GuardMode::Off
        });
        self.set_state(|r| {
            r.state = TunnelState::Error;
            r.traffic_blocked = keep_blocking;
            r.error = Some(err);
        });
    }

    /// Stops the tunnel and removes every manager rule.
    pub async fn disconnect(&self) {
        self.0.generation.fetch_add(1, Ordering::SeqCst);
        let _op = self.0.op_lock.lock().await;
        self.set_state(|r| r.state = TunnelState::Disconnecting);
        if let Err(e) = self.blocking(TunnelBackend::stop_tunnel).await {
            warn!(error = %e, "tunnel stop failed");
        }
        self.blocking(|b| b.save_state(None)).await;
        self.guard(GuardMode::Off);
        self.set_state(|r| {
            *r = StatusReport::disconnected(now_ms());
        });
    }

    /// Periodic health check: statistics, crash recovery, stale handshakes.
    pub async fn tick(&self) {
        let Ok(_op) = self.0.op_lock.try_lock() else {
            return; // an operation is in progress
        };
        let current = self.status().state;
        if !matches!(current, TunnelState::Connected | TunnelState::Reconnecting) {
            return;
        }
        let running = self.blocking(TunnelBackend::tunnel_running).await;
        if !running {
            self.recover_crashed_tunnel().await;
            return;
        }
        let Some(stats) = self.blocking(TunnelBackend::stats).await else {
            return;
        };
        self.publish_stats(stats);

        let (baseline, kill_switch) = {
            let inner = self.inner();
            (inner.handshake_baseline, inner.kill_switch)
        };
        let fresh = stats.last_handshake.is_some_and(|h| {
            h >= baseline
                && SystemTime::now().duration_since(h).unwrap_or_default()
                    < self.0.timeouts.stale_handshake
        });
        match (current, fresh) {
            (TunnelState::Connected, false) => {
                warn!("handshake is stale: peer unreachable");
                self.set_state(|r| r.state = TunnelState::Reconnecting);
            }
            (TunnelState::Reconnecting, true) => {
                info!("tunnel is back");
                self.inner().restarts = 0;
                if kill_switch {
                    // The restarted adapter may have a new identity.
                    self.guard(GuardMode::Tunnel);
                }
                self.set_state(|r| {
                    r.state = TunnelState::Connected;
                    r.traffic_blocked = kill_switch;
                    r.error = None;
                });
            }
            _ => {}
        }
    }

    async fn recover_crashed_tunnel(&self) {
        let (kill_switch, attempt) = {
            let mut inner = self.inner();
            inner.restarts += 1;
            inner.handshake_baseline = SystemTime::now();
            (inner.kill_switch, inner.restarts)
        };
        if kill_switch {
            self.guard(GuardMode::BlockAll);
        }
        if attempt > self.0.timeouts.restart_attempts {
            warn!("tunnel keeps failing: giving up");
            self.set_state(|r| {
                r.state = TunnelState::Error;
                r.traffic_blocked = kill_switch;
                r.error = Some(IpcError::new(
                    ErrorCode::TunnelFailed,
                    "the tunnel stopped and could not be restarted",
                ));
            });
            return;
        }
        warn!(attempt, "tunnel stopped unexpectedly: restarting");
        self.set_state(|r| {
            r.state = TunnelState::Reconnecting;
            r.traffic_blocked = kill_switch;
        });
        if let Err(e) = self.blocking(TunnelBackend::restart_tunnel).await {
            warn!(error = %e, "tunnel restart failed");
        }
    }

    fn publish_stats(&self, s: RawStats) {
        let _ = self.0.events.send(Event::Stats(TunnelStats {
            rx_bytes: s.rx_bytes,
            tx_bytes: s.tx_bytes,
            last_handshake_unix_ms: s.last_handshake.and_then(to_ms),
            at_unix_ms: now_ms(),
        }));
    }

    /// Runs [`Manager::tick`] forever.
    pub fn spawn_monitor(&self) -> tokio::task::JoinHandle<()> {
        let this = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(this.0.timeouts.tick);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                interval.tick().await;
                this.tick().await;
            }
        })
    }
}

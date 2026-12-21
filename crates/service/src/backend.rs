//! What the manager needs from the operating system, as traits, so that the
//! connection logic is platform independent and testable with fakes.

use std::future::Future;
use std::time::SystemTime;

use app_core::model::Server;
use app_core::{ApiClient, ApiError, Secret};
use app_ipc::{Conflict, ServerInfo};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct BackendError(pub String);

impl BackendError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }
}

/// Firewall rules held by the manager itself (independent of the tunnel
/// process, whose own rules disappear when it stops).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardMode {
    /// No manager rule.
    Off,
    /// Block all traffic except loopback, DHCP/NDP and the service binary
    /// (handshake and API). Used during transitions and after a tunnel crash.
    BlockAll,
    /// [`GuardMode::BlockAll`], plus everything that goes through the tunnel
    /// adapter. Kept while connected with the kill switch, so that a crash of
    /// the tunnel process (whose own rules vanish with it) leaves no gap.
    Tunnel,
    /// Block IPv6 outside loopback. Used while connected without kill switch.
    BlockIpv6,
}

/// Raw counters read from the WireGuard adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawStats {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub last_handshake: Option<SystemTime>,
}

/// Non-secret state kept on disk so that a restarted manager can adopt a
/// running tunnel (after a manager crash or a reboot).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedState {
    pub server: ServerInfo,
    pub kill_switch: bool,
}

pub trait TunnelBackend: Send + Sync + 'static {
    /// Detects a connected official NordVPN app.
    fn conflict(&self) -> Option<Conflict>;
    /// `peer`: endpoint of the WireGuard server, kept reachable on UDP 51820
    /// in [`GuardMode::BlockAll`].
    fn set_guard(
        &self,
        mode: GuardMode,
        peer: Option<std::net::Ipv4Addr>,
    ) -> Result<(), BackendError>;
    /// Writes the protected configuration and starts the tunnel service.
    /// Returns once the service reports running (its firewall rules are in place).
    fn start_tunnel(&self, conf: &Secret<String>) -> Result<(), BackendError>;
    /// Starts the existing tunnel service again (after a crash).
    fn restart_tunnel(&self) -> Result<(), BackendError>;
    /// Stops and deletes the tunnel service and deletes the configuration.
    fn stop_tunnel(&self) -> Result<(), BackendError>;
    fn tunnel_running(&self) -> bool;
    fn stats(&self) -> Option<RawStats>;
    fn load_state(&self) -> Option<PersistedState>;
    fn save_state(&self, state: Option<&PersistedState>);
}

/// Looks servers up in the NordVPN API.
pub trait ServerDirectory: Send + Sync + 'static {
    fn lookup(&self, id: u64) -> impl Future<Output = Result<Option<Server>, ApiError>> + Send;
}

/// Time allowed for one lookup. The general API timeout (30 s) is too long to
/// keep someone waiting on a server switch.
const LOOKUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);

impl ServerDirectory for ApiClient {
    /// One retry after a network failure: during a switch the route to the
    /// API changes with the exit server, and a first attempt may fail.
    async fn lookup(&self, id: u64) -> Result<Option<Server>, ApiError> {
        let attempt =
            async || match tokio::time::timeout(LOOKUP_TIMEOUT, self.server_by_id(id)).await {
                Ok(result) => result,
                Err(_) => Err(ApiError::Http {
                    endpoint: "servers",
                    status: 504,
                }),
            };
        match attempt().await {
            Err(ApiError::Network { .. } | ApiError::Http { status: 504, .. }) => {
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                attempt().await
            }
            other => other,
        }
    }
}

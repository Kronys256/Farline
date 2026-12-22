//! What the manager needs from the operating system, as traits, so that the
//! connection logic is platform independent and testable with fakes.

use std::future::Future;
use std::net::{Ipv4Addr, Ipv6Addr};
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

/// What a guard lets through besides its mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuardExtras {
    /// Endpoint of the WireGuard server, kept reachable on UDP 51820 while
    /// blocking, so that the tunnel can handshake.
    pub peer: Option<std::net::Ipv4Addr>,
    /// Local network reachable outside the tunnel (private, link-local and
    /// multicast ranges), DNS excepted.
    pub lan: bool,
}

/// The local network: private (RFC 1918), link-local, multicast and the
/// limited broadcast address.
pub const LAN_V4: [(Ipv4Addr, u8); 6] = [
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(169, 254, 0, 0), 16),
    (Ipv4Addr::new(224, 0, 0, 0), 4),
    (Ipv4Addr::BROADCAST, 32),
];
/// Link-local, unique local and multicast.
pub const LAN_V6: [(Ipv6Addr, u8); 3] = [
    (Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0), 10),
    (Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0), 7),
    (Ipv6Addr::new(0xff00, 0, 0, 0, 0, 0, 0, 0), 8),
];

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
    #[serde(default)]
    pub allow_lan: bool,
}

pub trait TunnelBackend: Send + Sync + 'static {
    /// Detects a connected official NordVPN app.
    fn conflict(&self) -> Option<Conflict>;
    fn set_guard(&self, mode: GuardMode, extras: GuardExtras) -> Result<(), BackendError>;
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

/// The NordVPN API, through a new client for every lookup.
///
/// The service resolves names itself (see app-core's in-process-dns), and a
/// resolver reads the system's DNS servers once, when first used. Kept for the
/// life of the service, it would still query the DNS servers of the physical
/// adapter once a tunnel is up, which WireGuard's kill switch blocks for this
/// process: lookups then hang as soon as the cached address expires. A new
/// client reads the DNS servers in force at that moment (the tunnel's).
#[derive(Debug, Default)]
pub struct NordDirectory;

/// A client for one lookup.
#[cfg(windows)]
#[allow(clippy::unused_async)]
async fn api_client() -> Result<ApiClient, ApiError> {
    ApiClient::new()
}

/// A client for one lookup. The API's name is resolved here, straight from the
/// upstream DNS servers: the firewall guard lets this process out, but not a
/// local stub such as systemd-resolved, which would answer nothing while
/// everything else is blocked.
#[cfg(target_os = "linux")]
async fn api_client() -> Result<ApiClient, ApiError> {
    let host = app_core::api::DEFAULT_BASE_URL.trim_start_matches("https://");
    match crate::platform::linux::dns::resolve_upstream(host).await {
        Ok(ips) => ApiClient::with_addresses(host, &ips),
        Err(error) => {
            tracing::warn!(%error, "upstream DNS failed: trying the system resolver");
            ApiClient::new()
        }
    }
}

impl ServerDirectory for NordDirectory {
    /// One retry after a network failure: during a switch the route to the
    /// API changes with the exit server, and a first attempt may fail.
    async fn lookup(&self, id: u64) -> Result<Option<Server>, ApiError> {
        #[cfg(windows)]
        diagnose_dns().await;
        let mut attempt = 1;
        loop {
            let started = std::time::Instant::now();
            let result = match api_client().await {
                Ok(api) => match tokio::time::timeout(LOOKUP_TIMEOUT, api.server_by_id(id)).await {
                    Ok(result) => result,
                    Err(_) => Err(ApiError::Http {
                        endpoint: "servers",
                        status: 504,
                    }),
                },
                Err(e) => Err(e),
            };
            let elapsed_ms = started.elapsed().as_millis();
            match &result {
                Ok(found) => tracing::info!(
                    id,
                    attempt,
                    elapsed_ms,
                    found = found.is_some(),
                    "server lookup done"
                ),
                Err(error) => {
                    tracing::warn!(id, attempt, elapsed_ms, %error, "server lookup attempt failed");
                }
            }
            match result {
                Err(ApiError::Network { .. } | ApiError::Http { status: 504, .. })
                    if attempt == 1 =>
                {
                    attempt += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                }
                other => return other,
            }
        }
    }
}

/// Logs which DNS servers a fresh resolver sees and how long resolving the API
/// takes with them: the first thing to read when a lookup fails.
#[cfg(windows)]
async fn diagnose_dns() {
    let started = std::time::Instant::now();
    let resolver = match hickory_resolver::Resolver::builder_tokio()
        .and_then(hickory_resolver::ResolverBuilder::build)
    {
        Ok(r) => r,
        Err(error) => {
            tracing::warn!(%error, "dns diagnosis: cannot read the system DNS configuration");
            return;
        }
    };
    let servers: Vec<String> = hickory_resolver::system_conf::read_system_conf()
        .map(|(config, _)| {
            config
                .name_servers()
                .iter()
                .map(|ns| ns.ip.to_string())
                .collect()
        })
        .unwrap_or_default();
    let host = app_core::api::DEFAULT_BASE_URL.trim_start_matches("https://");
    match tokio::time::timeout(std::time::Duration::from_secs(5), resolver.lookup_ip(host)).await {
        Ok(Ok(ips)) => tracing::info!(
            ?servers,
            elapsed_ms = started.elapsed().as_millis(),
            addresses = ?ips.iter().collect::<Vec<_>>(),
            "dns diagnosis: api resolved"
        ),
        Ok(Err(error)) => {
            tracing::warn!(?servers, elapsed_ms = started.elapsed().as_millis(), %error, "dns diagnosis: api not resolved");
        }
        Err(_) => tracing::warn!(?servers, "dns diagnosis: no answer within 5 s"),
    }
}

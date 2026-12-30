//! Choosing a server and asking the manager to connect.
//!
//! The private key is fetched with the stored token, then kept in memory for
//! the session: after a failure with the kill switch on, the manager blocks
//! this app's traffic, and a retry must not need the API. If the user chose to
//! stay signed in, it is also in their credential store, so an expired token
//! does not matter. It is wiped on sign out and, in memory, when the app exits.
//!
//! NordVPN may replace the key. A server ignores an unknown key, which looks
//! like a server that is down: after a handshake timeout the key is in doubt
//! and is asked again if the API and the token allow it.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_core::catalog::Catalog;
use app_core::conf::validate_dns;
use app_core::model::Server;
use app_core::{ApiClient, PrivateKey, RecommendFilter};
use app_ipc::{
    ConnectOptions, ConnectRequest, ErrorCode, Request, Response, StatusReport, TunnelState,
};
use serde::Deserialize;
use tauri::AppHandle;
use tokio::sync::Mutex as AsyncMutex;

use crate::error::{AppError, AppResult};
use crate::monitor::manager;
use crate::store::{CATALOG_TTL, Settings, Store};
use crate::token;

/// Mirrors `Target` in `ui/src/backend/types.ts`.
#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Target {
    Quick {
        #[serde(default)]
        p2p: bool,
    },
    Country {
        country_id: u64,
        #[serde(default)]
        p2p: bool,
    },
    City {
        city_id: u64,
        #[serde(default)]
        p2p: bool,
    },
    Server {
        server_id: u64,
    },
}

/// Handshake timeouts in a row after which an expired token is worth telling:
/// one may well be the server.
const TIMEOUTS_BEFORE_STALE: u32 = 2;
/// How long a retry waits for the API when there is a key to try anyway.
const REFRESH_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub struct Vpn {
    pub api: ApiClient,
    store: Store,
    catalog: AsyncMutex<Option<(Instant, Catalog)>>,
    key: Mutex<Option<PrivateKey>>,
    /// Handshake timeouts since the last connection or the last fetched key.
    timeouts: AtomicU32,
}

impl Vpn {
    pub fn new(api: ApiClient, store: Store) -> Self {
        Self {
            api,
            store,
            catalog: AsyncMutex::new(None),
            key: Mutex::new(None),
            timeouts: AtomicU32::new(0),
        }
    }

    /// The catalog from memory, the disk cache or the API, in that order. A
    /// stale copy is better than nothing when the API cannot be reached.
    pub async fn catalog(&self) -> AppResult<Catalog> {
        let mut slot = self.catalog.lock().await;
        if let Some((at, c)) = slot.as_ref()
            && at.elapsed() < CATALOG_TTL
        {
            return Ok(c.clone());
        }
        let cached = self.store.load_catalog();
        if let Some((c, age)) = &cached
            && *age < CATALOG_TTL
        {
            *slot = Some((
                Instant::now()
                    .checked_sub(*age)
                    .unwrap_or_else(Instant::now),
                c.clone(),
            ));
            return Ok(c.clone());
        }
        let fetched = async {
            let (countries, servers) =
                tokio::try_join!(self.api.countries(), self.api.wireguard_servers())?;
            Ok::<_, app_core::ApiError>(Catalog::build(countries, servers.servers))
        }
        .await;
        match fetched {
            Ok(c) => {
                if let Err(e) = self.store.save_catalog(&c) {
                    tracing::warn!("could not cache the catalog: {e}");
                }
                *slot = Some((Instant::now(), c.clone()));
                Ok(c)
            }
            Err(e) => match cached {
                Some((c, _)) => {
                    tracing::warn!("using a stale catalog: {e}");
                    Ok(c)
                }
                None => Err(e.into()),
            },
        }
    }

    /// The catalog without any network call, however old.
    pub fn known_catalog(&self) -> Option<Catalog> {
        if let Ok(slot) = self.catalog.try_lock()
            && let Some((_, c)) = slot.as_ref()
        {
            return Some(c.clone());
        }
        self.store.load_catalog().map(|(c, _)| c)
    }

    /// Keeps a key just fetched, in memory.
    pub fn remember_key(&self, key: PrivateKey) {
        self.timeouts.store(0, Ordering::Relaxed);
        if let Ok(mut slot) = self.key.lock() {
            *slot = Some(key);
        }
    }

    pub fn forget(&self) {
        if let Ok(mut k) = self.key.lock() {
            *k = None;
        }
        self.store.clear();
    }

    /// Follows the tunnel to know whether the key may have been replaced.
    pub fn on_state(&self, before: Option<&StatusReport>, after: &StatusReport) {
        if after.state == TunnelState::Connected {
            self.timeouts.store(0, Ordering::Relaxed);
        } else if after.state == TunnelState::Error
            && before.is_some_and(|b| b.state != TunnelState::Error)
            && after
                .error
                .as_ref()
                .is_some_and(|e| e.code == ErrorCode::HandshakeTimeout)
        {
            self.timeouts.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Also keeps the key in the credential store, or stops doing so.
    pub async fn keep_key(&self, keep: bool) -> AppResult<()> {
        if keep {
            token::store_key(&self.private_key().await?)?;
        } else {
            token::delete_key()?;
        }
        Ok(())
    }

    /// The key at hand: in memory, or in the credential store.
    fn known_key(&self) -> Option<PrivateKey> {
        if let Some(k) = self.key.lock().ok().and_then(|k| k.clone()) {
            return Some(k);
        }
        // An unusable entry is not fatal: the token gives the key again.
        let key = token::load_key().unwrap_or_else(|e| {
            tracing::warn!("stored key not read: {e}");
            None
        })?;
        if let Ok(mut slot) = self.key.lock() {
            *slot = Some(key.clone());
        }
        Some(key)
    }

    async fn fetch_key(&self) -> AppResult<PrivateKey> {
        let token =
            token::load()?.ok_or_else(|| AppError::new("tokenMissing", "no token stored"))?;
        let key = self.api.credentials(&token).await?;
        drop(token);
        if token::key_exists() {
            token::store_key(&key)?;
        }
        self.remember_key(key.clone());
        Ok(key)
    }

    async fn private_key(&self) -> AppResult<PrivateKey> {
        let Some(known) = self.known_key() else {
            return self.fetch_key().await;
        };
        let timeouts = self.timeouts.load(Ordering::Relaxed);
        if timeouts == 0 {
            return Ok(known);
        }
        match tokio::time::timeout(REFRESH_TIMEOUT, self.fetch_key()).await {
            Ok(Ok(key)) => Ok(key),
            Ok(Err(e)) if e.code == "tokenRejected" && timeouts >= TIMEOUTS_BEFORE_STALE => {
                // Told once; the next try uses the key at hand again.
                self.timeouts.store(0, Ordering::Relaxed);
                Err(AppError::new(
                    "keyStale",
                    "no server answers and the token has expired: the key may be out of date",
                ))
            }
            _ => Ok(known),
        }
    }

    async fn resolve(&self, target: &Target, avoid: Option<u64>) -> AppResult<Server> {
        if let Target::Server { server_id } = *target {
            let catalog = self.catalog().await?;
            if let Some(s) = catalog.servers.iter().find(|s| s.id == server_id) {
                return Ok(s.clone());
            }
            return self
                .api
                .server_by_id(server_id)
                .await?
                .ok_or_else(|| AppError::new("serverUnknown", format!("no server {server_id}")));
        }

        let (country_id, city_id, p2p) = match *target {
            Target::Quick { p2p } => (None, None, p2p),
            Target::Country { country_id, p2p } => (Some(country_id), None, p2p),
            Target::City { city_id, p2p } => (None, Some(city_id), p2p),
            Target::Server { .. } => unreachable!("handled above"),
        };
        // A server picked by name is taken as is; places skip virtual
        // locations when the user asked for it.
        let physical_only = self.store.load_settings().hide_virtual;
        let usable = |s: &Server| (!physical_only || !s.virtual_location) && Some(s.id) != avoid;
        let filter = RecommendFilter {
            country_id,
            city_id,
            p2p,
            limit: if physical_only || avoid.is_some() {
                10
            } else {
                1
            },
        };
        match self.api.recommendations(&filter).await {
            Ok(list) if list.iter().any(usable) => {
                return Ok(list.into_iter().find(usable).expect("checked above"));
            }
            Ok(_) => tracing::info!("no recommendation, falling back to the least loaded server"),
            Err(e) => tracing::warn!(
                "recommendations failed ({e}), falling back to the least loaded server"
            ),
        }
        let catalog = self.catalog().await?;
        let code = match (country_id, city_id) {
            (Some(id), _) => catalog
                .countries
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.code.clone()),
            (None, Some(id)) => catalog
                .countries
                .iter()
                .find(|c| c.cities.iter().any(|x| x.id == id))
                .map(|c| c.code.clone()),
            (None, None) => None,
        };
        catalog
            .least_loaded(code.as_deref(), city_id, p2p, usize::MAX)
            .into_iter()
            .find(|s| usable(s))
            .cloned()
            .ok_or_else(|| AppError::new("noServer", "no server matches the target"))
    }

    pub async fn connect(&self, target: &Target, options: ConnectOptions) -> AppResult<()> {
        self.connect_avoiding(target, None, options).await
    }

    /// Quick connect outside the window: the preferred place, or the fastest
    /// server if that place has none any more.
    pub async fn quick(&self, settings: &Settings) -> AppResult<()> {
        let options = settings.connect_options();
        match self
            .connect(&settings.quick_target(), options.clone())
            .await
        {
            Err(e) if settings.preferred.is_some() && e.code == "noServer" => {
                self.connect(&Target::Quick { p2p: false }, options).await
            }
            result => result,
        }
    }

    /// Another server of the country of `server_id`.
    pub async fn change_server(&self, server_id: u64, options: ConnectOptions) -> AppResult<()> {
        let catalog = self.catalog().await?;
        let country_id = catalog
            .servers
            .iter()
            .find(|s| s.id == server_id)
            .and_then(|s| s.country_code.as_deref())
            .and_then(|code| catalog.countries.iter().find(|c| c.code == code))
            .map(|c| c.id)
            .ok_or_else(|| AppError::new("serverUnknown", format!("no server {server_id}")))?;
        let target = Target::Country {
            country_id,
            p2p: false,
        };
        self.connect_avoiding(&target, Some(server_id), options)
            .await
    }

    async fn connect_avoiding(
        &self,
        target: &Target,
        avoid: Option<u64>,
        options: ConnectOptions,
    ) -> AppResult<()> {
        validate_dns(&options.dns).map_err(|e| AppError::new("invalidDns", e.to_string()))?;
        // Fail early, before any network call, if the service is not there.
        let mut client = manager().await?;
        let server = self.resolve(target, avoid).await?;
        tracing::info!(server = %server.hostname, load = server.load, "connecting");
        let private_key = self.private_key().await?;
        let request = ConnectRequest {
            server_id: server.id,
            endpoint: server.station,
            peer_public_key: server.public_key,
            private_key,
            options,
        };
        client.request(Request::Connect(request)).await?;
        Ok(())
    }

    pub async fn disconnect(&self) -> AppResult<()> {
        let mut client = manager().await?;
        client.request(Request::Disconnect).await?;
        Ok(())
    }
}

impl Target {
    /// The target of a saved place (`country:74`, `city:2`, `server:958391`).
    pub fn from_place_key(key: &str) -> Option<Self> {
        let (kind, id) = key.split_once(':')?;
        let id: u64 = id.parse().ok()?;
        Some(match kind {
            "country" => Self::Country {
                country_id: id,
                p2p: false,
            },
            "city" => Self::City {
                city_id: id,
                p2p: false,
            },
            "server" => Self::Server { server_id: id },
            _ => return None,
        })
    }
}

/// The connection made when the app starts.
#[derive(Debug, Clone)]
pub enum Launch {
    Quick,
    Place(Target),
}

/// Where to connect when the app starts, if the user asked for it.
pub fn launch_target(settings: &Settings) -> Option<Launch> {
    match settings.connect_on_launch.as_str() {
        "quick" => Some(Launch::Quick),
        "last" => Some(
            settings
                .recents
                .first()
                .and_then(|k| Target::from_place_key(k))
                .map_or(Launch::Quick, Launch::Place),
        ),
        _ => None,
    }
}

impl Vpn {
    /// Connects once the service answers, unless a tunnel is already up or
    /// being set up (the tunnel belongs to the service and outlives the app).
    pub async fn connect_on_launch(
        self: Arc<Self>,
        app: AppHandle,
        target: Launch,
        settings: Settings,
    ) {
        if !token::exists() {
            return;
        }
        let mut failure = AppError::new("serviceNotRunning", "the service did not answer");
        // Started with the session, neither the service nor the network may
        // be there yet.
        for _ in 0..30 {
            let state = match manager().await {
                Ok(mut client) => match client.request(Request::Status).await {
                    Ok(Response::Status(s)) => Some(s.state),
                    _ => None,
                },
                Err(_) => None,
            };
            match state {
                Some(TunnelState::Disconnected) => {
                    tracing::info!("connecting on launch");
                    let result = match &target {
                        Launch::Place(t) => self.connect(t, settings.connect_options()).await,
                        Launch::Quick => self.quick(&settings).await,
                    };
                    match result {
                        Ok(()) => return,
                        Err(e) => {
                            tracing::warn!("connection on launch failed: {e}");
                            let retry = e.code == "apiUnreachable";
                            failure = e;
                            if !retry {
                                break;
                            }
                        }
                    }
                }
                Some(_) => return,
                None => {}
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        tracing::warn!("no connection on launch: {failure}");
        crate::notify::failed(&app, &failure);
    }
}

/// How long the web view may wait for a command before we give up on the pipe.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_targets() {
        let mut settings = crate::store::Settings::default();
        assert!(launch_target(&settings).is_none());
        settings.connect_on_launch = "last".into();
        assert!(matches!(launch_target(&settings), Some(Launch::Quick)));
        settings.recents = vec!["city:2".into(), "country:74".into()];
        assert!(matches!(
            launch_target(&settings),
            Some(Launch::Place(Target::City { city_id: 2, .. }))
        ));
        assert!(Target::from_place_key("file:1").is_none());
        assert!(Target::from_place_key("server:x").is_none());
    }

    #[test]
    fn a_handshake_timeout_puts_the_key_in_doubt() {
        let dir = tempfile::tempdir().unwrap();
        let vpn = Vpn::new(
            ApiClient::with_base_url("http://127.0.0.1:9").unwrap(),
            Store::new(dir.path(), dir.path()),
        );
        let connecting = StatusReport {
            state: TunnelState::Connecting,
            ..StatusReport::disconnected(0)
        };
        let timed_out = StatusReport {
            state: TunnelState::Error,
            error: Some(app_ipc::IpcError::new(ErrorCode::HandshakeTimeout, "x")),
            ..StatusReport::disconnected(0)
        };
        let count = || vpn.timeouts.load(Ordering::Relaxed);
        vpn.on_state(Some(&connecting), &timed_out);
        vpn.on_state(Some(&timed_out), &timed_out);
        assert_eq!(count(), 1);
        let connected = StatusReport {
            state: TunnelState::Connected,
            ..StatusReport::disconnected(0)
        };
        vpn.on_state(Some(&connecting), &connected);
        assert_eq!(count(), 0);
    }

    #[test]
    fn targets_in_the_ui_shape() {
        let t: Target = serde_json::from_str(r#"{"kind":"city","cityId":2,"p2p":true}"#).unwrap();
        assert!(matches!(
            t,
            Target::City {
                city_id: 2,
                p2p: true
            }
        ));
        let t: Target = serde_json::from_str(r#"{"kind":"quick"}"#).unwrap();
        assert!(matches!(t, Target::Quick { p2p: false }));
        let t: Target = serde_json::from_str(r#"{"kind":"server","serverId":958391}"#).unwrap();
        assert!(matches!(t, Target::Server { server_id: 958_391 }));
        assert!(
            serde_json::from_str::<Target>(r#"{"kind":"server","serverId":1,"conf":"x"}"#).is_err()
        );
    }

    #[test]
    fn connect_options_in_the_ui_shape() {
        let o: ConnectOptions =
            serde_json::from_str(r#"{"killSwitch":true,"dns":{"kind":"custom","servers":["9.9.9.9","149.112.112.112"]}}"#)
                .unwrap();
        assert!(o.kill_switch);
    }
}

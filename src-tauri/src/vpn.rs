//! Choosing a server and asking the manager to connect.
//!
//! The private key is fetched with the stored token, then kept in memory for
//! the session: after a failure with the kill switch on, the manager blocks
//! this app's traffic, and a retry must not need the API. It is wiped on sign
//! out and when the app exits.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_core::catalog::Catalog;
use app_core::conf::validate_dns;
use app_core::model::Server;
use app_core::{ApiClient, PrivateKey, RecommendFilter};
use app_ipc::{ConnectOptions, ConnectRequest, Request, Response, TunnelState};
use serde::Deserialize;
use tokio::sync::Mutex as AsyncMutex;

use crate::error::{AppError, AppResult};
use crate::monitor::manager;
use crate::store::{CATALOG_TTL, Store};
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

#[derive(Debug)]
pub struct Vpn {
    pub api: ApiClient,
    store: Store,
    catalog: AsyncMutex<Option<(Instant, Catalog)>>,
    key: Mutex<Option<PrivateKey>>,
}

impl Vpn {
    pub fn new(api: ApiClient, store: Store) -> Self {
        Self {
            api,
            store,
            catalog: AsyncMutex::new(None),
            key: Mutex::new(None),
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

    /// Keeps the key fetched while checking a new token.
    pub fn remember_key(&self, key: PrivateKey) {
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

    async fn private_key(&self) -> AppResult<PrivateKey> {
        if let Some(k) = self.key.lock().ok().and_then(|k| k.clone()) {
            return Ok(k);
        }
        let token =
            token::load()?.ok_or_else(|| AppError::new("tokenMissing", "no token stored"))?;
        let key = self.api.credentials(&token).await?;
        drop(token);
        if let Ok(mut slot) = self.key.lock() {
            *slot = Some(key.clone());
        }
        Ok(key)
    }

    async fn resolve(&self, target: &Target) -> AppResult<Server> {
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
        let usable = |s: &Server| !physical_only || !s.virtual_location;
        let filter = RecommendFilter {
            country_id,
            city_id,
            p2p,
            limit: if physical_only { 10 } else { 1 },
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
        validate_dns(&options.dns).map_err(|e| AppError::new("invalidDns", e.to_string()))?;
        // Fail early, before any network call, if the service is not there.
        let mut client = manager().await?;
        let server = self.resolve(target).await?;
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

/// Where to connect when the app starts, if the user asked for it.
pub fn launch_target(settings: &crate::store::Settings) -> Option<Target> {
    let quick = Target::Quick { p2p: false };
    match settings.connect_on_launch.as_str() {
        "quick" => Some(quick),
        "last" => Some(
            settings
                .recents
                .first()
                .and_then(|k| Target::from_place_key(k))
                .unwrap_or(quick),
        ),
        _ => None,
    }
}

impl Vpn {
    /// Connects once the service answers, unless a tunnel is already up or
    /// being set up (the tunnel belongs to the service and outlives the app).
    pub async fn connect_on_launch(self: Arc<Self>, target: Target, options: ConnectOptions) {
        if !token::exists() {
            return;
        }
        // Started with Windows, the service may not be running yet.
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
                    if let Err(e) = self.connect(&target, options).await {
                        tracing::warn!("connection on launch failed: {e}");
                    }
                    return;
                }
                Some(_) => return,
                None => tokio::time::sleep(Duration::from_secs(2)).await,
            }
        }
        tracing::warn!("no connection on launch: the service did not answer");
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
        assert!(matches!(
            launch_target(&settings),
            Some(Target::Quick { p2p: false })
        ));
        settings.recents = vec!["city:2".into(), "country:74".into()];
        assert!(matches!(
            launch_target(&settings),
            Some(Target::City { city_id: 2, .. })
        ));
        assert!(Target::from_place_key("file:1").is_none());
        assert!(Target::from_place_key("server:x").is_none());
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

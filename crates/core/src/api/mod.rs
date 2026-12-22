//! The single place that talks to the NordVPN API.
//!
//! The endpoints are undocumented: every response goes through tolerant raw
//! types (`raw`) and an explicit conversion, and any unexpected shape becomes an
//! [`ApiError::Format`] naming the endpoint instead of a panic.

pub mod raw;

use std::fmt::Write as _;
use std::time::Duration;

use std::net::{IpAddr, SocketAddr};

use reqwest::StatusCode;
use serde::de::DeserializeOwned;
use zeroize::Zeroize;

use crate::key::{PrivateKey, WgKey};
use crate::model::{Country, IpInsights, Server, ServerList};
use crate::secret::Secret;

pub const DEFAULT_BASE_URL: &str = "https://api.nordvpn.com";
fn user_agent() -> String {
    format!("{}/{}", app_brand::NAME, env!("CARGO_PKG_VERSION"))
}

/// Fields requested from `/v1/servers`: cuts the response from ~25 MB to ~8 MB.
const SERVER_FIELDS: &[&str] = &[
    "servers.id",
    "servers.name",
    "servers.hostname",
    "servers.station",
    "servers.load",
    "servers.status",
    "servers.locations.country.code",
    "servers.locations.country.city.id",
    "servers.locations.country.city.name",
    "servers.groups.identifier",
    "servers.technologies.identifier",
    "servers.technologies.metadata",
    "servers.technologies.pivot.status",
    "servers.specifications.identifier",
    "servers.specifications.values.value",
];

/// Path and query of the WireGuard server list, restricted to [`SERVER_FIELDS`].
pub fn wireguard_servers_path() -> String {
    let mut path =
        String::from("/v1/servers?limit=0&filters[servers_technologies][identifier]=wireguard_udp");
    for f in SERVER_FIELDS {
        let _ = write!(path, "&fields[{f}]");
    }
    path
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("could not reach the NordVPN API ({endpoint})")]
    Network {
        endpoint: &'static str,
        #[source]
        source: reqwest::Error,
    },
    #[error("the access token was rejected by NordVPN (expired or revoked)")]
    Unauthorized,
    #[error("the NordVPN API is rate limiting requests, try again later")]
    RateLimited,
    #[error("the NordVPN API returned HTTP {status} for {endpoint}")]
    Http { endpoint: &'static str, status: u16 },
    #[error("unexpected response format from {endpoint}: {detail}")]
    Format {
        endpoint: &'static str,
        detail: String,
    },
}

/// A NordVPN access token (Nord Account, "Access token" page).
#[derive(Debug, Clone)]
pub struct AccessToken(Secret<String>);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TokenFormatError {
    #[error("the token is empty")]
    Empty,
    #[error("the token contains characters that are not allowed")]
    InvalidCharacters,
    #[error("the token length is not plausible")]
    BadLength,
}

impl AccessToken {
    /// Validates the shape of a pasted token (not its validity: see
    /// [`ApiClient::credentials`]). Surrounding whitespace is removed.
    pub fn parse(input: &str) -> Result<Self, TokenFormatError> {
        let t = input.trim();
        if t.is_empty() {
            return Err(TokenFormatError::Empty);
        }
        if !t.bytes().all(|b| b.is_ascii_graphic()) || t.contains(':') {
            return Err(TokenFormatError::InvalidCharacters);
        }
        if !(16..=512).contains(&t.len()) {
            return Err(TokenFormatError::BadLength);
        }
        Ok(Self(Secret::new(t.to_owned())))
    }

    pub fn expose(&self) -> &str {
        self.0.expose()
    }
}

/// Filters for `/v1/servers/recommendations`.
#[derive(Debug, Clone, Default)]
pub struct RecommendFilter {
    pub country_id: Option<u64>,
    pub city_id: Option<u64>,
    pub p2p: bool,
    pub limit: u32,
}

#[derive(Debug, Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    base_url: String,
}

impl ApiClient {
    pub fn new() -> Result<Self, ApiError> {
        Self::with_base_url(DEFAULT_BASE_URL)
    }

    /// Uses another base URL (tests point it at a local mock server).
    pub fn with_base_url(base_url: impl Into<String>) -> Result<Self, ApiError> {
        Self::build(base_url, None)
    }

    /// Connects to these addresses for `host` instead of resolving it. The
    /// certificate is still checked against `host`.
    pub fn with_addresses(host: &str, ips: &[IpAddr]) -> Result<Self, ApiError> {
        // Port 0: reqwest keeps the one of the URL.
        let addresses: Vec<SocketAddr> = ips.iter().map(|ip| SocketAddr::new(*ip, 0)).collect();
        Self::build(DEFAULT_BASE_URL, Some((host, &addresses)))
    }

    fn build(
        base_url: impl Into<String>,
        resolved: Option<(&str, &[SocketAddr])>,
    ) -> Result<Self, ApiError> {
        let builder = reqwest::Client::builder()
            .user_agent(user_agent())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            // No connection reuse: one opened before the tunnel came up (or
            // went down) is stuck on the old route, and the next call would
            // hang on it until the timeout. Calls are rare, the cost is small.
            .pool_max_idle_per_host(0)
            .https_only(true);
        #[cfg(feature = "in-process-dns")]
        let builder = builder.hickory_dns(true);
        let builder = match resolved {
            Some((host, addresses)) => builder.resolve_to_addrs(host, addresses),
            None => builder,
        };
        let http = builder.build().map_err(|source| ApiError::Network {
            endpoint: "client",
            source,
        })?;
        Ok(Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
        })
    }

    /// Builds a client for a local mock server over plain HTTP. Only for tests.
    #[doc(hidden)]
    pub fn for_tests(base_url: impl Into<String>) -> Self {
        Self {
            http: reqwest::Client::builder()
                .user_agent(user_agent())
                .build()
                .expect("test client"),
            base_url: base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    async fn get_bytes(
        &self,
        endpoint: &'static str,
        path_and_query: &str,
        token: Option<&AccessToken>,
    ) -> Result<Vec<u8>, ApiError> {
        let url = format!("{}{}", self.base_url, path_and_query);
        let mut req = self.http.get(&url).header("Accept", "application/json");
        if let Some(t) = token {
            // Marked as sensitive by reqwest: never shown in Debug output.
            req = req.basic_auth("token", Some(t.expose()));
        }
        let network = |source: reqwest::Error| ApiError::Network {
            endpoint,
            source: source.without_url(),
        };
        let resp = req.send().await.map_err(network)?;
        match resp.status() {
            s if s.is_success() => {}
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(ApiError::Unauthorized),
            StatusCode::TOO_MANY_REQUESTS => return Err(ApiError::RateLimited),
            s => {
                return Err(ApiError::Http {
                    endpoint,
                    status: s.as_u16(),
                });
            }
        }
        Ok(resp.bytes().await.map_err(network)?.to_vec())
    }

    async fn get_json<T: DeserializeOwned>(
        &self,
        endpoint: &'static str,
        path_and_query: &str,
    ) -> Result<T, ApiError> {
        let body = self.get_bytes(endpoint, path_and_query, None).await?;
        serde_json::from_slice(&body).map_err(|e| ApiError::Format {
            endpoint,
            detail: e.to_string(),
        })
    }

    /// `GET /v1/servers/countries`: countries and cities with coordinates.
    pub async fn countries(&self) -> Result<Vec<Country>, ApiError> {
        let raw: Vec<raw::RawCountry> = self
            .get_json("servers/countries", "/v1/servers/countries")
            .await?;
        let countries: Vec<Country> = raw.into_iter().filter_map(Country::from_raw).collect();
        if countries.is_empty() {
            return Err(ApiError::Format {
                endpoint: "servers/countries",
                detail: "no usable country in the response".into(),
            });
        }
        Ok(countries)
    }

    /// `GET /v1/servers/recommendations` for WireGuard, sorted by NordVPN for the
    /// client's location. Specialty servers (Double VPN, ...) are filtered out.
    pub async fn recommendations(&self, filter: &RecommendFilter) -> Result<Vec<Server>, ApiError> {
        let mut q = format!(
            "/v1/servers/recommendations?filters[servers_technologies][identifier]=wireguard_udp&limit={}",
            filter.limit.clamp(1, 50)
        );
        if let Some(id) = filter.city_id {
            let _ = write!(q, "&filters[country_city_id]={id}");
        } else if let Some(id) = filter.country_id {
            let _ = write!(q, "&filters[country_id]={id}");
        }
        if filter.p2p {
            q.push_str("&filters[servers_groups][identifier]=legacy_p2p");
        }
        let raw: Vec<raw::RawServer> = self.get_json("servers/recommendations", &q).await?;
        let list = ServerList::from_raw(&raw);
        Ok(list.servers.into_iter().filter(|s| s.online).collect())
    }

    /// `GET /v1/servers` restricted to WireGuard servers and to the fields we use.
    /// Used for the full catalog and as a fallback when recommendations fail.
    pub async fn wireguard_servers(&self) -> Result<ServerList, ApiError> {
        let raw: Vec<raw::RawServer> = self.get_json("servers", &wireguard_servers_path()).await?;
        let list = ServerList::from_raw(&raw);
        if list.servers.is_empty() {
            return Err(ApiError::Format {
                endpoint: "servers",
                detail: format!("no usable WireGuard server among {} entries", raw.len()),
            });
        }
        Ok(list)
    }

    /// Looks one server up by id. Returns `Ok(None)` when it does not exist or is
    /// not a usable WireGuard server. The service uses it to check that an
    /// endpoint and public key really belong to a NordVPN server.
    pub async fn server_by_id(&self, id: u64) -> Result<Option<Server>, ApiError> {
        let q = format!("/v1/servers?limit=1&filters[servers.id]={id}");
        let raw: Vec<raw::RawServer> = self.get_json("servers", &q).await?;
        Ok(raw
            .iter()
            .find(|r| r.id == id)
            .and_then(|r| Server::from_raw(r).ok()))
    }

    /// `GET /v1/users/services/credentials`: returns the account's NordLynx
    /// private key. Also used to validate a token right after it is pasted.
    pub async fn credentials(&self, token: &AccessToken) -> Result<PrivateKey, ApiError> {
        const ENDPOINT: &str = "users/services/credentials";
        let mut body = self
            .get_bytes(ENDPOINT, "/v1/users/services/credentials", Some(token))
            .await?;
        // The serde error message could quote part of the body: never forward it.
        let parsed = serde_json::from_slice::<raw::RawCredentials>(&body);
        body.zeroize();
        let mut raw = parsed.map_err(|_| ApiError::Format {
            endpoint: ENDPOINT,
            detail: "the response is not the expected JSON object".into(),
        })?;
        let mut key_b64 = raw.nordlynx_private_key.take().ok_or(ApiError::Format {
            endpoint: ENDPOINT,
            detail: "the response has no nordlynx_private_key".into(),
        })?;
        let key = WgKey::from_base64(&key_b64);
        key_b64.zeroize();
        key.map(Secret::new).map_err(|e| ApiError::Format {
            endpoint: ENDPOINT,
            detail: format!("nordlynx_private_key is invalid: {e}"),
        })
    }

    /// `GET /v1/helpers/ips/insights`: public IP as seen by NordVPN and whether
    /// it belongs to a NordVPN server.
    pub async fn ip_insights(&self) -> Result<IpInsights, ApiError> {
        let raw: raw::RawInsights = self
            .get_json("helpers/ips/insights", "/v1/helpers/ips/insights")
            .await?;
        IpInsights::from_raw(raw).ok_or(ApiError::Format {
            endpoint: "helpers/ips/insights",
            detail: "the response has no ip".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_shape() {
        assert!(AccessToken::parse("  0123456789abcdef0123456789abcdef  ").is_ok());
        assert_eq!(
            AccessToken::parse("   ").unwrap_err(),
            TokenFormatError::Empty
        );
        assert_eq!(
            AccessToken::parse("abc").unwrap_err(),
            TokenFormatError::BadLength
        );
        assert_eq!(
            AccessToken::parse("0123456789abcdef 0123").unwrap_err(),
            TokenFormatError::InvalidCharacters
        );
        assert_eq!(
            AccessToken::parse("token:0123456789abcdef").unwrap_err(),
            TokenFormatError::InvalidCharacters
        );
    }

    #[test]
    fn token_debug_is_redacted() {
        let t = AccessToken::parse("0123456789abcdef0123456789abcdef").unwrap();
        assert!(!format!("{t:?}").contains("0123456789"));
    }
}

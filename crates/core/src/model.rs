//! Domain types, built from the raw API shapes with explicit validation.

use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};

use crate::api::raw::{RawCountry, RawInsights, RawServer};
use crate::key::WgKey;

pub const TECH_WIREGUARD: &str = "wireguard_udp";
pub const GROUP_STANDARD: &str = "legacy_standard";
pub const GROUP_P2P: &str = "legacy_p2p";
/// Specialty groups that are out of scope for v1 (they need other protocols or
/// a different connection flow).
pub const EXCLUDED_GROUPS: &[&str] = &[
    "legacy_double_vpn",
    "legacy_onion_over_vpn",
    "legacy_obfuscated_servers",
    "legacy_dedicated_ip",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Country {
    pub id: u64,
    /// ISO 3166-1 alpha-2, upper case.
    pub code: String,
    pub name: String,
    pub cities: Vec<City>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct City {
    pub id: u64,
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
    pub server_count: u32,
}

impl Country {
    /// Converts a raw country. Cities without coordinates are dropped; a country
    /// with an invalid code is rejected.
    pub fn from_raw(raw: RawCountry) -> Option<Self> {
        let code = raw.code.trim().to_ascii_uppercase();
        if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
            return None;
        }
        let cities = raw
            .cities
            .into_iter()
            .filter_map(|c| {
                Some(City {
                    id: c.id,
                    name: c.name,
                    latitude: valid_lat(c.latitude?)?,
                    longitude: valid_lon(c.longitude?)?,
                    server_count: c.server_count.unwrap_or(0),
                })
            })
            .collect();
        Some(Self {
            id: raw.id,
            code,
            name: raw.name,
            cities,
        })
    }
}

/// A server usable with WireGuard (NordLynx).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub id: u64,
    /// For example `fr1282.nordvpn.com`.
    pub hostname: String,
    /// Display name from the API, for example `France #1282`.
    pub name: String,
    /// The WireGuard endpoint address.
    pub station: Ipv4Addr,
    /// Load in percent (0-100).
    pub load: u8,
    pub online: bool,
    pub country_code: Option<String>,
    pub city_id: Option<u64>,
    pub city_name: Option<String>,
    pub public_key: WgKey,
    pub p2p: bool,
    pub virtual_location: bool,
    /// Server software version (`specifications[version]`); `2.1.0` may be what
    /// Nord Account shows as "Verified" (unconfirmed).
    pub version: Option<String>,
}

/// Why a raw server could not be turned into a usable [`Server`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    NoWireguard,
    MissingPublicKey,
    InvalidPublicKey,
    InvalidStation,
    ExcludedGroup,
}

impl Server {
    pub fn from_raw(raw: &RawServer) -> Result<Self, SkipReason> {
        let groups: Vec<&str> = raw.groups.iter().map(|g| g.identifier.as_str()).collect();
        if groups.iter().any(|g| EXCLUDED_GROUPS.contains(g)) {
            return Err(SkipReason::ExcludedGroup);
        }
        let wg = raw
            .technologies
            .iter()
            .find(|t| t.identifier == TECH_WIREGUARD)
            .ok_or(SkipReason::NoWireguard)?;
        let key_value = wg
            .metadata
            .iter()
            .find(|m| m.name == "public_key")
            .and_then(|m| m.value.as_str())
            .ok_or(SkipReason::MissingPublicKey)?;
        let public_key = WgKey::from_base64(key_value).map_err(|_| SkipReason::InvalidPublicKey)?;
        let station: Ipv4Addr = raw
            .station
            .as_deref()
            .and_then(|s| s.trim().parse().ok())
            .ok_or(SkipReason::InvalidStation)?;

        let server_online = raw.status.as_deref().is_none_or(|s| s == "online");
        let wg_online = wg
            .pivot
            .as_ref()
            .and_then(|p| p.status.as_deref())
            .is_none_or(|s| s == "online");

        let location = raw.locations.first().and_then(|l| l.country.as_ref());
        let country_code = location
            .and_then(|c| c.code.as_deref())
            .map(|c| c.trim().to_ascii_uppercase())
            .filter(|c| c.len() == 2);
        let city = location.and_then(|c| c.city.as_ref());

        let spec = |id: &str| {
            raw.specifications
                .iter()
                .find(|s| s.identifier == id)
                .and_then(|s| s.values.first())
                .map(|v| match &v.value {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
        };

        Ok(Self {
            id: raw.id,
            hostname: raw.hostname.trim().to_ascii_lowercase(),
            name: raw.name.clone().unwrap_or_else(|| raw.hostname.clone()),
            station,
            load: u8::try_from(raw.load.unwrap_or(0).min(100)).unwrap_or(100),
            online: server_online && wg_online,
            country_code,
            city_id: city.and_then(|c| c.id),
            city_name: city.and_then(|c| c.name.clone()),
            public_key,
            p2p: groups.contains(&GROUP_P2P),
            virtual_location: spec("virtual_location").is_some_and(|v| v == "true"),
            version: spec("version"),
        })
    }

    /// The short label users type in search, for example `fr1282`.
    pub fn short_name(&self) -> &str {
        self.hostname.split('.').next().unwrap_or(&self.hostname)
    }
}

/// Converts a list of raw servers, keeping count of what was skipped and why.
#[derive(Debug, Clone, Default)]
pub struct ServerList {
    pub servers: Vec<Server>,
    pub skipped: Vec<(u64, SkipReason)>,
}

impl ServerList {
    pub fn from_raw(raw: &[RawServer]) -> Self {
        let mut list = Self::default();
        for r in raw {
            match Server::from_raw(r) {
                Ok(s) => list.servers.push(s),
                Err(reason) => list.skipped.push((r.id, reason)),
            }
        }
        list
    }
}

/// What the NordVPN API sees of the current connection.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IpInsights {
    pub ip: String,
    pub country: Option<String>,
    pub country_code: Option<String>,
    pub city: Option<String>,
    pub isp: Option<String>,
    /// `true` when the API recognizes the address as a NordVPN server.
    pub protected: bool,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

impl IpInsights {
    pub fn from_raw(raw: RawInsights) -> Option<Self> {
        Some(Self {
            ip: raw.ip?,
            country: raw.country,
            country_code: raw.country_code.map(|c| c.to_ascii_uppercase()),
            city: raw.city,
            isp: raw.isp,
            protected: raw.protected.unwrap_or(false),
            latitude: raw.latitude.and_then(valid_lat),
            longitude: raw.longitude.and_then(valid_lon),
        })
    }
}

fn valid_lat(v: f64) -> Option<f64> {
    (v.is_finite() && (-90.0..=90.0).contains(&v)).then_some(v)
}

fn valid_lon(v: f64) -> Option<f64> {
    (v.is_finite() && (-180.0..=180.0).contains(&v)).then_some(v)
}

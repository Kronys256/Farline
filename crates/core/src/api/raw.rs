//! Raw response shapes of the (undocumented) NordVPN API.
//!
//! Every field that is not strictly needed to identify an object is optional or
//! defaulted, so that a new or missing field never breaks deserialization. The
//! conversion into domain types (see `crate::model`) decides what is mandatory.

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Deserialize)]
pub struct RawCountry {
    pub id: u64,
    pub name: String,
    pub code: String,
    #[serde(default, rename = "serverCount")]
    pub server_count: Option<u32>,
    #[serde(default)]
    pub cities: Vec<RawCity>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawCity {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub identifier: Option<String>,
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
    #[serde(default, rename = "serverCount")]
    pub server_count: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawServer {
    pub id: u64,
    #[serde(default)]
    pub name: Option<String>,
    pub hostname: String,
    #[serde(default)]
    pub station: Option<String>,
    #[serde(default)]
    pub load: Option<u32>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub locations: Vec<RawLocation>,
    #[serde(default)]
    pub technologies: Vec<RawTechnology>,
    #[serde(default)]
    pub groups: Vec<RawGroup>,
    #[serde(default)]
    pub specifications: Vec<RawSpecification>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawLocation {
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
    #[serde(default)]
    pub country: Option<RawLocationCountry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawLocationCountry {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub city: Option<RawLocationCity>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawLocationCity {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawTechnology {
    pub identifier: String,
    #[serde(default)]
    pub metadata: Vec<RawMetadata>,
    #[serde(default)]
    pub pivot: Option<RawPivot>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawMetadata {
    pub name: String,
    #[serde(default)]
    pub value: Value,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawPivot {
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawGroup {
    pub identifier: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawSpecification {
    pub identifier: String,
    #[serde(default)]
    pub values: Vec<RawSpecificationValue>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawSpecificationValue {
    #[serde(default)]
    pub value: Value,
}

/// `GET /v1/users/services/credentials`. Only the NordLynx key is kept; the
/// OpenVPN username and password are never deserialized.
#[derive(Deserialize)]
pub struct RawCredentials {
    #[serde(default)]
    pub nordlynx_private_key: Option<String>,
}

impl std::fmt::Debug for RawCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RawCredentials([redacted])")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawInsights {
    #[serde(default)]
    pub ip: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub country_code: Option<String>,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub isp: Option<String>,
    #[serde(default)]
    pub protected: Option<bool>,
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
}

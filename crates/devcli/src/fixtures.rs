//! Captures API fixtures for the test suite, already sanitized.
//!
//! Nothing secret or personal is ever written:
//! - countries, servers and recommendations are public data (server public keys
//!   are public by design);
//! - IP insights are rewritten with documentation values (RFC 5737 address);
//! - credentials are synthesized from the known response shape, with fake values,
//!   without calling the API at all.

use std::collections::HashMap;
use std::path::Path;

use app_core::api::{DEFAULT_BASE_URL, wireguard_servers_path};
use app_core::model::EXCLUDED_GROUPS;
use serde_json::{Value, json};

use crate::BoxError;

/// Countries kept in the servers fixture, and how many servers per country.
const FIXTURE_COUNTRIES: &[(&str, usize)] = &[("FR", 12), ("CH", 6), ("US", 10), ("JP", 6)];
const FAKE_PRIVATE_KEY: &str = "UFJJVkFURS1LRVktRk9SLVRFU1RTLU9OTFktMDAwMDA=";

async fn get(http: &reqwest::Client, path: &str) -> Result<Value, BoxError> {
    let resp = http
        .get(format!("{DEFAULT_BASE_URL}{path}"))
        .header("Accept", "application/json")
        .send()
        .await?
        .error_for_status()?;
    Ok(resp.json().await?)
}

pub async fn capture(out: &Path) -> Result<(), BoxError> {
    std::fs::create_dir_all(out)?;
    let http = reqwest::Client::builder()
        .user_agent(format!("{}-devcli", app_brand::NAME))
        .https_only(true)
        .build()?;

    let countries = get(&http, "/v1/servers/countries").await?;
    write(out, "countries.json", &countries)?;

    let servers = get(&http, &wireguard_servers_path()).await?;
    let subset = server_subset(&servers)?;
    eprintln!("servers fixture: {} entries", subset.len());
    write(out, "servers_wireguard.json", &Value::Array(subset))?;

    let reco = get(
        &http,
        "/v1/servers/recommendations?filters[servers_technologies][identifier]=wireguard_udp&filters[country_id]=74&limit=3",
    )
    .await?;
    write(out, "recommendations_fr.json", &reco)?;

    let insights = get(&http, "/v1/helpers/ips/insights").await?;
    write(out, "insights.json", &sanitize_insights(&insights))?;

    write(out, "credentials.json", &fake_credentials())?;
    eprintln!("fixtures written to {}", out.display());
    Ok(())
}

fn country_of(server: &Value) -> Option<&str> {
    server.pointer("/locations/0/country/code")?.as_str()
}

fn has_group(server: &Value, group: &str) -> bool {
    server["groups"]
        .as_array()
        .is_some_and(|g| g.iter().any(|x| x["identifier"] == group))
}

fn is_virtual(server: &Value) -> bool {
    server["specifications"]
        .as_array()
        .is_some_and(|specs| specs.iter().any(|s| s["identifier"] == "virtual_location"))
}

fn server_subset(all: &Value) -> Result<Vec<Value>, BoxError> {
    let all = all.as_array().ok_or("servers response is not an array")?;
    let mut taken: HashMap<&str, usize> = HashMap::new();
    let mut out = Vec::new();
    for s in all {
        let Some(cc) = country_of(s) else { continue };
        let Some((_, max)) = FIXTURE_COUNTRIES.iter().find(|(c, _)| *c == cc) else {
            continue;
        };
        if !has_group(s, "legacy_standard") || EXCLUDED_GROUPS.iter().any(|g| has_group(s, g)) {
            continue;
        }
        let n = taken.entry(cc).or_default();
        if *n < *max {
            *n += 1;
            out.push(s.clone());
        }
    }
    // A few edge cases the tests rely on: virtual locations, and specialty
    // servers that the client must skip.
    out.extend(
        all.iter()
            .filter(|s| is_virtual(s) && has_group(s, "legacy_standard"))
            .take(2)
            .cloned(),
    );
    for group in EXCLUDED_GROUPS {
        out.extend(all.iter().filter(|s| has_group(s, group)).take(1).cloned());
    }
    Ok(out)
}

fn sanitize_insights(raw: &Value) -> Value {
    let fake = json!({
        "ip": "203.0.113.7",
        "country": "France",
        "country_code": "FR",
        "city": "Lyon",
        "isp": "Example ISP",
        "isp_asn": 64500,
        "protected": false,
        "longitude": 4.85,
        "latitude": 45.75,
        "state_code": "ARA",
        "zip_code": "69001",
    });
    let mut out = serde_json::Map::new();
    if let Some(obj) = raw.as_object() {
        // Keep the real set of keys (to notice format changes), never real values.
        for key in obj.keys() {
            out.insert(key.clone(), fake.get(key).cloned().unwrap_or(Value::Null));
        }
    }
    Value::Object(out)
}

fn fake_credentials() -> Value {
    json!({
        "id": 1,
        "created_at": "2026-01-01 00:00:00",
        "updated_at": "2026-01-01 00:00:00",
        "username": "FAKEUSERNAMEFAKEUSERNAME",
        "password": "FAKEPASSWORDFAKEPASSWORD",
        "nordlynx_private_key": FAKE_PRIVATE_KEY,
    })
}

fn write(dir: &Path, name: &str, value: &Value) -> Result<(), BoxError> {
    let path = dir.join(name);
    std::fs::write(&path, serde_json::to_string_pretty(value)? + "\n")?;
    Ok(())
}

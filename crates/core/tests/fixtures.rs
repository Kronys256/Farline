//! Parsing of real (sanitized) API responses captured with `devcli capture-fixtures`.

use std::path::PathBuf;

use farline_core::api::raw::{RawCountry, RawInsights, RawServer};
use farline_core::catalog::Catalog;
use farline_core::model::{Country, IpInsights, Server, ServerList, SkipReason};

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/api")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn countries() -> Vec<Country> {
    let raw: Vec<RawCountry> = serde_json::from_str(&fixture("countries.json")).unwrap();
    raw.into_iter().filter_map(Country::from_raw).collect()
}

fn servers() -> ServerList {
    let raw: Vec<RawServer> = serde_json::from_str(&fixture("servers_wireguard.json")).unwrap();
    ServerList::from_raw(&raw)
}

#[test]
fn countries_have_cities_with_coordinates() {
    let list = countries();
    assert!(list.len() > 100, "only {} countries", list.len());
    let fr = list.iter().find(|c| c.code == "FR").expect("France");
    assert!(fr.cities.iter().any(|c| c.name == "Paris"));
    for c in &list {
        for city in &c.cities {
            assert!((-90.0..=90.0).contains(&city.latitude));
            assert!((-180.0..=180.0).contains(&city.longitude));
        }
    }
}

#[test]
fn servers_are_converted_and_specialty_servers_skipped() {
    let list = servers();
    assert!(
        list.servers.len() >= 30,
        "{} usable, skipped: {:?}",
        list.servers.len(),
        list.skipped
    );
    assert!(
        list.skipped
            .iter()
            .any(|(_, r)| *r == SkipReason::ExcludedGroup),
        "the fixture contains Double VPN servers that must be skipped"
    );
    assert!(list.servers.iter().any(|s| s.virtual_location));
    assert!(list.servers.iter().any(|s| s.p2p));
    for s in &list.servers {
        assert!(s.hostname.ends_with(".nordvpn.com"), "{}", s.hostname);
        assert!(s.load <= 100);
        assert!(s.country_code.is_some());
        assert!(s.city_id.is_some());
    }
}

#[test]
fn recommendations_are_parsed() {
    let raw: Vec<RawServer> = serde_json::from_str(&fixture("recommendations_fr.json")).unwrap();
    let list = ServerList::from_raw(&raw);
    assert_ne!(list.servers, [] as [farline_core::model::Server; 0]);
    for s in &list.servers {
        assert_eq!(s.country_code.as_deref(), Some("FR"));
        assert!(s.city_name.is_some());
        assert!(s.version.is_some());
    }
}

#[test]
fn insights_are_parsed() {
    let raw: RawInsights = serde_json::from_str(&fixture("insights.json")).unwrap();
    let i = IpInsights::from_raw(raw).unwrap();
    assert_eq!(i.ip, "203.0.113.7");
    assert_eq!(i.country_code.as_deref(), Some("FR"));
    assert!(!i.protected);
}

#[test]
fn catalog_joins_and_looks_up() {
    let list = servers();
    let catalog = Catalog::build(countries(), list.servers);
    // Only countries with servers in the fixture remain.
    let codes: Vec<&str> = catalog.countries.iter().map(|c| c.code.as_str()).collect();
    for cc in ["FR", "CH", "US", "JP"] {
        assert!(codes.contains(&cc), "{cc} missing from {codes:?}");
    }
    let fr = catalog.find_country("france").unwrap();
    assert_eq!(fr.code, "FR");
    assert_eq!(catalog.find_country("fr").unwrap().id, fr.id);
    // The centroid of France lies in mainland France.
    assert!((41.0..52.0).contains(&fr.latitude) && (-5.0..10.0).contains(&fr.longitude));
    let total: u32 = fr.cities.iter().map(|c| c.server_count).sum();
    assert_eq!(total, fr.server_count);

    let first = &catalog.servers[0];
    let found = catalog.find_server(first.short_name()).unwrap();
    assert_eq!(found.id, first.id);
    assert_eq!(
        catalog
            .find_server(&first.hostname.to_uppercase())
            .unwrap()
            .id,
        first.id
    );

    let best = catalog.least_loaded(Some("FR"), None, false, 5);
    assert_ne!(best, [] as [&farline_core::model::Server; 0]);
    assert!(best.windows(2).all(|w| w[0].load <= w[1].load));
    assert!(best.iter().all(|s| s.country_code.as_deref() == Some("FR")));
}

#[test]
fn tolerates_missing_optional_fields() {
    let json = r#"[{
        "id": 42,
        "hostname": "xx1.nordvpn.com",
        "station": "185.1.2.3",
        "technologies": [{"identifier": "wireguard_udp",
            "metadata": [{"name": "public_key", "value": "fBDBNyQwzgoMplxv42RcI9apIEhUNpFEZ13JPDL4WQQ="}]}],
        "some_future_field": {"nested": true}
    }]"#;
    let raw: Vec<RawServer> = serde_json::from_str(json).unwrap();
    let s = Server::from_raw(&raw[0]).unwrap();
    assert_eq!(s.load, 0);
    assert!(s.online);
    assert_eq!(s.country_code, None);
    assert_eq!(s.name, "xx1.nordvpn.com");
    assert_eq!(s.short_name(), "xx1");
}

#[test]
fn rejects_servers_without_usable_wireguard_data() {
    let base = |tech: &str, station: &str| {
        format!(
            r#"{{"id": 1, "hostname": "a.nordvpn.com", "station": "{station}", "technologies": [{tech}]}}"#
        )
    };
    let cases = [
        (
            base(r#"{"identifier":"openvpn_udp"}"#, "185.1.2.3"),
            SkipReason::NoWireguard,
        ),
        (
            base(r#"{"identifier":"wireguard_udp"}"#, "185.1.2.3"),
            SkipReason::MissingPublicKey,
        ),
        (
            base(
                r#"{"identifier":"wireguard_udp","metadata":[{"name":"public_key","value":"short"}]}"#,
                "185.1.2.3",
            ),
            SkipReason::InvalidPublicKey,
        ),
        (
            base(
                r#"{"identifier":"wireguard_udp","metadata":[{"name":"public_key","value":"fBDBNyQwzgoMplxv42RcI9apIEhUNpFEZ13JPDL4WQQ="}]}"#,
                "not-an-ip",
            ),
            SkipReason::InvalidStation,
        ),
    ];
    for (json, expected) in cases {
        let raw: RawServer = serde_json::from_str(&json).unwrap();
        assert_eq!(Server::from_raw(&raw).unwrap_err(), expected, "{json}");
    }
}

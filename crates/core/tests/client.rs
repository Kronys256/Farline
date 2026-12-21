//! HTTP behaviour of the API client against a local mock server.

use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use farline_core::{AccessToken, ApiClient, ApiError, RecommendFilter};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const FAKE_TOKEN: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const FAKE_PRIVATE_KEY: &str = "UFJJVkFURS1LRVktRk9SLVRFU1RTLU9OTFktMDAwMDA=";

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/api")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

fn json(body: String) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "application/json")
}

async fn setup() -> (MockServer, ApiClient) {
    let server = MockServer::start().await;
    let client = ApiClient::for_tests(server.uri());
    (server, client)
}

#[tokio::test]
async fn credentials_use_basic_auth_and_return_the_key() {
    let (server, client) = setup().await;
    let basic = format!("Basic {}", STANDARD.encode(format!("token:{FAKE_TOKEN}")));
    Mock::given(method("GET"))
        .and(path("/v1/users/services/credentials"))
        .and(header("authorization", basic.as_str()))
        .respond_with(json(fixture("credentials.json")))
        .expect(1)
        .mount(&server)
        .await;

    let token = AccessToken::parse(FAKE_TOKEN).unwrap();
    let key = client.credentials(&token).await.unwrap();
    assert_eq!(key.expose().to_base64(), FAKE_PRIVATE_KEY);
}

#[tokio::test]
async fn rejected_token_is_reported_as_unauthorized() {
    let (server, client) = setup().await;
    Mock::given(path("/v1/users/services/credentials"))
        .respond_with(ResponseTemplate::new(401).set_body_string(r#"{"errors":{"code":100}}"#))
        .mount(&server)
        .await;
    let token = AccessToken::parse(FAKE_TOKEN).unwrap();
    assert!(matches!(
        client.credentials(&token).await,
        Err(ApiError::Unauthorized)
    ));
}

#[tokio::test]
async fn credentials_format_errors_never_quote_the_body() {
    let (server, client) = setup().await;
    // A changed format where the key is no longer a string.
    let body = r#"{"nordlynx_private_key": {"value": "SECRET-SHOULD-NOT-LEAK"}}"#;
    Mock::given(path("/v1/users/services/credentials"))
        .respond_with(json(body.into()))
        .mount(&server)
        .await;
    let token = AccessToken::parse(FAKE_TOKEN).unwrap();
    let err = client.credentials(&token).await.unwrap_err();
    assert!(matches!(err, ApiError::Format { .. }));
    let text = format!("{err} {err:?}");
    assert!(!text.contains("SECRET"), "{text}");
}

#[tokio::test]
async fn missing_private_key_is_a_format_error() {
    let (server, client) = setup().await;
    Mock::given(path("/v1/users/services/credentials"))
        .respond_with(json(r#"{"id": 1, "username": "x"}"#.into()))
        .mount(&server)
        .await;
    let token = AccessToken::parse(FAKE_TOKEN).unwrap();
    let err = client.credentials(&token).await.unwrap_err();
    assert!(err.to_string().contains("nordlynx_private_key"), "{err}");
}

#[tokio::test]
async fn rate_limit_and_server_errors() {
    let (server, client) = setup().await;
    Mock::given(path("/v1/servers/countries"))
        .respond_with(ResponseTemplate::new(429))
        .mount(&server)
        .await;
    Mock::given(path("/v1/helpers/ips/insights"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    assert!(matches!(
        client.countries().await,
        Err(ApiError::RateLimited)
    ));
    assert!(matches!(
        client.ip_insights().await,
        Err(ApiError::Http { status: 503, .. })
    ));
}

#[tokio::test]
async fn changed_format_names_the_endpoint() {
    let (server, client) = setup().await;
    Mock::given(path("/v1/servers/countries"))
        .respond_with(json(r#"{"data": []}"#.into()))
        .mount(&server)
        .await;
    let err = client.countries().await.unwrap_err();
    assert!(
        matches!(
            err,
            ApiError::Format {
                endpoint: "servers/countries",
                ..
            }
        ),
        "{err:?}"
    );
}

#[tokio::test]
async fn recommendations_send_filters_and_parse_servers() {
    let (server, client) = setup().await;
    Mock::given(path("/v1/servers/recommendations"))
        .and(query_param(
            "filters[servers_technologies][identifier]",
            "wireguard_udp",
        ))
        .and(query_param("filters[country_id]", "74"))
        .and(query_param(
            "filters[servers_groups][identifier]",
            "legacy_p2p",
        ))
        .and(query_param("limit", "3"))
        .respond_with(json(fixture("recommendations_fr.json")))
        .expect(1)
        .mount(&server)
        .await;
    let servers = client
        .recommendations(&RecommendFilter {
            country_id: Some(74),
            city_id: None,
            p2p: true,
            limit: 3,
        })
        .await
        .unwrap();
    assert_ne!(servers, [] as [farline_core::model::Server; 0]);
    assert!(
        servers
            .iter()
            .all(|s| s.country_code.as_deref() == Some("FR"))
    );
}

#[tokio::test]
async fn server_by_id_returns_none_for_unknown_or_unusable() {
    let (server, client) = setup().await;
    Mock::given(path("/v1/servers"))
        .and(query_param("filters[servers.id]", "1"))
        .respond_with(json("[]".into()))
        .mount(&server)
        .await;
    Mock::given(path("/v1/servers"))
        .and(query_param("filters[servers.id]", "2"))
        .respond_with(json(
            r#"[{"id": 2, "hostname": "x.nordvpn.com", "station": "185.1.2.3", "technologies": []}]"#.into(),
        ))
        .mount(&server)
        .await;
    assert!(client.server_by_id(1).await.unwrap().is_none());
    assert!(client.server_by_id(2).await.unwrap().is_none());
}

#[tokio::test]
async fn full_list_and_insights_from_fixtures() {
    let (server, client) = setup().await;
    Mock::given(path("/v1/servers"))
        .and(query_param("limit", "0"))
        .respond_with(json(fixture("servers_wireguard.json")))
        .mount(&server)
        .await;
    Mock::given(path("/v1/helpers/ips/insights"))
        .respond_with(json(fixture("insights.json")))
        .mount(&server)
        .await;
    let list = client.wireguard_servers().await.unwrap();
    assert!(list.servers.len() >= 30);
    let insights = client.ip_insights().await.unwrap();
    assert_eq!(insights.ip, "203.0.113.7");
}

//! Dynamic client registration (RFC 7591) at `POST /oauth/register`.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::net::{Ipv4Addr, SocketAddr};

use axum::body::Body;
use http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use stube_identity::authn::ip::ClientIpConfig;
use stube_identity::authn::throttle::Throttle;
use stube_identity::oauth::clients::{ClientKind, Clients};
use stube_identity::oauth::register;
use tower::ServiceExt;

use common::Fixture;

fn router(fx: &Fixture) -> axum::Router {
    register::router(
        Clients::new(fx.db().clone(), fx.clock.clone()),
        Throttle::new(fx.db().clone()),
        fx.clock.clone(),
        ClientIpConfig::default(),
    )
}

async fn post(
    router: &axum::Router,
    ip: [u8; 4],
    body: &Value,
) -> (StatusCode, http::HeaderMap, Value) {
    let request = Request::builder()
        .method(Method::POST)
        .uri("/oauth/register")
        .header(header::CONTENT_TYPE, "application/json")
        .extension(axum::extract::ConnectInfo(SocketAddr::from((
            Ipv4Addr::from(ip),
            40000,
        ))))
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn mcp_client() -> Value {
    json!({
        "client_name": "Assistant",
        "redirect_uris": ["http://127.0.0.1:33418/cb"],
        "token_endpoint_auth_method": "none",
    })
}

#[tokio::test]
async fn mcp_client_registers() {
    let fx = Fixture::new().await;
    let router = router(&fx);
    let (status, headers, doc) = post(&router, [192, 0, 2, 1], &mcp_client()).await;
    assert_eq!(status, StatusCode::CREATED, "{doc}");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    let id = doc["client_id"].as_str().unwrap();
    assert!(id.len() >= 22, "{id}");
    assert!(doc.get("client_secret").is_none(), "{doc}");
    assert_eq!(doc["token_endpoint_auth_method"], "none");
    assert_eq!(doc["grant_types"], json!(["authorization_code"]));
    assert_eq!(doc["response_types"], json!(["code"]));
    assert_eq!(doc["redirect_uris"], json!(["http://127.0.0.1:33418/cb"]));

    let client = Clients::new(fx.db().clone(), fx.clock.clone())
        .get(id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(client.kind, ClientKind::Dynamic);
    assert_eq!(client.name, "Assistant");
    assert!(client.redirect_matches("http://127.0.0.1:5000/cb"));
}

#[tokio::test]
async fn confidential_client_gets_a_secret_once() {
    let fx = Fixture::new().await;
    let router = router(&fx);
    let (status, _, doc) = post(
        &router,
        [192, 0, 2, 1],
        &json!({
            "redirect_uris": ["https://app.example/cb"],
            "grant_types": ["authorization_code", "refresh_token"],
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{doc}");
    // RFC 7591 §2: the default method is client_secret_basic.
    assert_eq!(doc["token_endpoint_auth_method"], "client_secret_basic");
    assert!(
        doc["client_secret"]
            .as_str()
            .unwrap()
            .starts_with("stube_cs_")
    );
    assert_eq!(doc["client_secret_expires_at"], 0);

    let id = doc["client_id"].as_str().unwrap();
    let secret = doc["client_secret"].as_str().unwrap();
    let mut tx = fx.db().instance_tx().await.unwrap();
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT secret_hash FROM core.oauth_clients WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(stored.len(), 32);
    assert_ne!(stored, secret.as_bytes());
}

#[tokio::test]
async fn client_credentials_registration_rejected() {
    let fx = Fixture::new().await;
    let router = router(&fx);
    let redirect = json!(["https://app.example/cb"]);
    for (body, error, n) in [
        (
            json!({"redirect_uris": redirect, "grant_types": ["client_credentials"]}),
            "invalid_client_metadata",
        ),
        (
            json!({"redirect_uris": redirect, "grant_types": ["authorization_code", "urn:ietf:params:oauth:grant-type:token-exchange"]}),
            "invalid_client_metadata",
        ),
        (
            json!({"redirect_uris": redirect, "grant_types": ["implicit"]}),
            "invalid_client_metadata",
        ),
        (
            json!({"redirect_uris": redirect, "jwks_uri": "https://app.example/jwks"}),
            "invalid_client_metadata",
        ),
        (
            json!({"redirect_uris": redirect, "jwks": {"keys": []}}),
            "invalid_client_metadata",
        ),
        (
            json!({"redirect_uris": redirect, "token_endpoint_auth_method": "private_key_jwt"}),
            "invalid_client_metadata",
        ),
        (
            json!({"redirect_uris": redirect, "response_types": ["token"]}),
            "invalid_client_metadata",
        ),
        (
            json!({"redirect_uris": redirect, "id_token_signed_response_alg": "none"}),
            "invalid_client_metadata",
        ),
        (json!({"client_name": "No redirects"}), "invalid_redirect_uri"),
        (json!({"redirect_uris": ["http://app.example/cb"]}), "invalid_redirect_uri"),
        (json!({"redirect_uris": ["https://app.example/cb#x"]}), "invalid_redirect_uri"),
        (json!({"redirect_uris": "https://app.example/cb"}), "invalid_client_metadata"),
        (
            json!({"redirect_uris": redirect, "response_types": []}),
            "invalid_client_metadata",
        ),
        (
            json!({"redirect_uris": redirect, "client_name": "Stube\u{202E}ppa"}),
            "invalid_client_metadata",
        ),
        (
            json!({"redirect_uris": redirect, "client_name": "a\u{200B}b"}),
            "invalid_client_metadata",
        ),
    ]
    .into_iter()
    .zip(1u8..)
    .map(|((body, error), n)| (body, error, n))
    {
        // Every attempt counts towards the per-IP limit, so spread them.
        let (status, headers, doc) = post(&router, [192, 0, 2, n], &body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}: {doc}");
        assert_eq!(doc["error"], error, "{body}: {doc}");
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    }
    let mut tx = fx.db().instance_tx().await.unwrap();
    let dynamic: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.oauth_clients WHERE kind = 'dynamic'")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(dynamic, 0);
}

/// Anybody can register under any name, so a stranger could ask for a sign-in
/// as "Stube TV".
#[tokio::test]
async fn device_grant_is_not_for_registered_clients() {
    let fx = Fixture::new().await;
    for grants in [
        json!([
            "urn:ietf:params:oauth:grant-type:device_code",
            "refresh_token"
        ]),
        json!([
            "authorization_code",
            "urn:ietf:params:oauth:grant-type:device_code"
        ]),
    ] {
        let (status, _, doc) = post(
            &router(&fx),
            [192, 0, 2, 1],
            &json!({
                "client_name": "Stube TV",
                "grant_types": grants,
                "redirect_uris": ["https://tool.example/cb"],
                "token_endpoint_auth_method": "none",
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{doc}");
        assert_eq!(doc["error"], "invalid_client_metadata");
    }
}

#[tokio::test]
async fn eleventh_registration_rate_limited() {
    let fx = Fixture::new().await;
    let router = router(&fx);
    for n in 0..10 {
        let (status, _, doc) = post(&router, [198, 51, 100, 9], &mcp_client()).await;
        assert_eq!(status, StatusCode::CREATED, "registration {n}: {doc}");
    }
    let (status, headers, doc) = post(&router, [198, 51, 100, 9], &mcp_client()).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{doc}");
    assert_eq!(doc["type"], "urn:stube:problem:rate-limited");
    assert!(headers.contains_key(header::RETRY_AFTER));

    // Another address is unaffected, and the window ends after an hour.
    let (status, _, _) = post(&router, [198, 51, 100, 10], &mcp_client()).await;
    assert_eq!(status, StatusCode::CREATED);
    fx.clock.advance_secs(3600);
    let (status, _, _) = post(&router, [198, 51, 100, 9], &mcp_client()).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn unused_dynamic_clients_are_swept() {
    let fx = Fixture::new().await;
    let clients = Clients::new(fx.db().clone(), fx.clock.clone());
    clients
        .seed_first_party(&common::oauth::ISSUER.parse().unwrap())
        .await
        .unwrap();
    let router = router(&fx);
    let (_, _, unused) = post(&router, [192, 0, 2, 1], &mcp_client()).await;
    let (_, _, used) = post(&router, [192, 0, 2, 1], &mcp_client()).await;
    let (_, _, granted) = post(&router, [192, 0, 2, 1], &mcp_client()).await;
    let used = used["client_id"].as_str().unwrap();
    let unused = unused["client_id"].as_str().unwrap();
    let granted = granted["client_id"].as_str().unwrap();
    let account = fx.account("alice").await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.oauth_clients SET last_used_at = created_at WHERE id = $1")
        .bind(used)
        .execute(tx.conn())
        .await
        .unwrap();
    // A token family keeps a client even while `last_used_at` is unset.
    sqlx::query(
        "INSERT INTO core.refresh_families (id, client_id, account_id, resource, scopes, \
         auth_time, created_at, absolute_expires_at) \
         VALUES (gen_random_uuid(), $1, $2, 'https://home.example/api', '{}', now(), now(), \
         now() + interval '90 days')",
    )
    .bind(granted)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    fx.clock.advance_secs(29 * 86_400);
    assert_eq!(clients.sweep_unused().await.unwrap(), 0);
    fx.clock.advance_secs(2 * 86_400);
    assert_eq!(clients.sweep_unused().await.unwrap(), 1);
    assert!(clients.get(unused).await.unwrap().is_none());
    assert!(clients.get(used).await.unwrap().is_some());
    assert!(clients.get(granted).await.unwrap().is_some());
    assert!(clients.get("stube-app").await.unwrap().is_some());
}

#[tokio::test]
async fn transport_errors_keep_their_status() {
    let fx = Fixture::new().await;
    let router = router(&fx);
    let big =
        json!({"redirect_uris": ["https://app.example/cb"], "client_name": "x".repeat(20_000)});
    let (status, _, _) = post(&router, [192, 0, 2, 1], &big).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    let request = Request::builder()
        .method(Method::POST)
        .uri("/oauth/register")
        .extension(axum::extract::ConnectInfo(SocketAddr::from((
            Ipv4Addr::new(192, 0, 2, 1),
            40000,
        ))))
        .body(Body::from(mcp_client().to_string()))
        .unwrap();
    let response = router.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

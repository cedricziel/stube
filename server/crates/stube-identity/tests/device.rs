//! The device authorization grant (RFC 8628): asking for a code.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::Fixture;
use common::device::{Tv, start};
use common::oauth::oauth_post;
use http::{Method, StatusCode, header};
use stube_identity::oauth::clients::TV_CLIENT_ID as TV;
use stube_identity::oauth::token::device::UserCode;
use time::Duration;

const SCOPES: &str = "photos:read music:read";

async fn rows(fx: &Fixture) -> i64 {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query_scalar("SELECT count(*) FROM core.device_authorizations")
        .fetch_one(tx.conn())
        .await
        .unwrap()
}

#[tokio::test]
async fn request_answers_with_both_codes_and_stores_neither() {
    let tv = Tv::new().await;
    let answer = start(&tv.router, TV, SCOPES).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    let (device, user) = (answer.str("device_code"), answer.str("user_code"));
    assert_eq!(answer.body["expires_in"], 600);
    assert_eq!(answer.body["interval"], 5);
    assert_eq!(
        answer.body["verification_uri"],
        "https://home.example/device"
    );
    assert_eq!(
        answer.body["verification_uri_complete"],
        format!("https://home.example/device?user_code={user}")
    );

    let mut tx = tv.fx.db().instance_tx().await.unwrap();
    let stored: String =
        sqlx::query_scalar("SELECT row_to_json(d)::text FROM core.device_authorizations d")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    for secret in [&device, &user, &user.replace('-', "")] {
        assert!(!stored.contains(secret.as_str()), "{stored}");
    }
}

#[tokio::test]
async fn scopes_stay_within_what_a_device_may_have() {
    let tv = Tv::new().await;
    for scope in [
        "",
        "core:read",
        "photos:write",
        "photos:read core:admin",
        "photos:read instance:admin",
        "nonsense",
    ] {
        let answer = start(&tv.router, TV, scope).await;
        assert_eq!(answer.error(), Some("invalid_scope"), "{scope}");
    }
    let mcp = oauth_post(
        &tv.router,
        "/oauth/device_authorization",
        &[
            ("client_id", TV),
            ("scope", "photos:read"),
            ("resource", "https://home.example/mcp"),
        ],
        None,
    )
    .await;
    assert_eq!(mcp.error(), Some("invalid_target"));
    assert_eq!(rows(&tv.fx).await, 0);
}

#[tokio::test]
async fn only_first_party_clients_of_the_grant_may_ask() {
    let tv = Tv::new().await;
    // Registered while anybody could register the grant, under the TV's name.
    tv.device_client("stranger", "dynamic").await;
    for client in ["stube-app", "stranger"] {
        let answer = start(&tv.router, client, "photos:read").await;
        assert_eq!(answer.error(), Some("unauthorized_client"), "{client}");
    }
    assert_eq!(rows(&tv.fx).await, 0);
    let unknown = start(&tv.router, "nobody", "photos:read").await;
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.error(), Some("invalid_client"));
}

#[tokio::test]
async fn one_address_cannot_fill_the_table() {
    let tv = Tv::new().await;
    for _ in 0..20 {
        assert_eq!(start(&tv.router, TV, SCOPES).await.status, StatusCode::OK);
    }
    let refused = start(&tv.router, TV, SCOPES).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.body["type"], "urn:stube:problem:rate-limited");
    assert!(refused.headers.contains_key(header::RETRY_AFTER));
    assert_eq!(rows(&tv.fx).await, 20);

    tv.fx.clock.advance(Duration::minutes(21));
    assert_eq!(tv.devices.sweep().await.unwrap(), 20);
    assert_eq!(rows(&tv.fx).await, 0);
}

#[tokio::test]
async fn request_is_a_form_post() {
    let tv = Tv::new().await;
    let request = http::Request::builder()
        .method(Method::POST)
        .uri("/oauth/device_authorization")
        .extension(common::device::peer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(axum::body::Body::from("{}"))
        .unwrap();
    let response = tower::ServiceExt::oneshot(tv.router.clone(), request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[test]
fn a_typed_code_is_read_loosely() {
    for typed in ["WDJB-MJHT", "wdjbmjht", " wdjb mjht "] {
        assert_eq!(UserCode::parse(typed).unwrap().display(), "WDJB-MJHT");
    }
    for wrong in ["", "WDJB-MJH", "WDJB-MJHTX", "AEIO-UAEI", "WDJB-MJH1"] {
        assert!(UserCode::parse(wrong).is_none(), "{wrong}");
    }
    let code = UserCode::parse("WDJB-MJHT").unwrap();
    assert!(!format!("{code:?}").contains("WDJB"));
}

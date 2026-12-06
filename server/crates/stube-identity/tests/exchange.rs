//! RFC 8693 token exchange at `/oauth/token`: household switching and
//! narrowing of access and refresh tokens.

pub mod common;

use common::Fixture;
use common::oauth::{
    Browser, ISSUER, TOOL, TOOL_REDIRECT, TokenAnswer, claims, code_for, dynamic_client, exchange,
    oauth_post, refresh, token_request, web_client,
};
use http::StatusCode;
use stube_identity::oauth::clients::{APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT};
use stube_sdk::HouseholdId;

const GRANT: &str = "urn:ietf:params:oauth:grant-type:token-exchange";
const ACCESS: &str = "urn:ietf:params:oauth:token-type:access_token";
const REFRESH: &str = "urn:ietf:params:oauth:token-type:refresh_token";

/// Alice, a member of "Home" (A) and "Cabin" (B), signed in.
struct Setup {
    fx: Fixture,
    router: axum::Router,
    browser: Browser,
    a: HouseholdId,
    b: HouseholdId,
}

async fn setup() -> Setup {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    web_client(&fx).await;
    let a = fx.household("Home").await;
    let b = fx.household("Cabin").await;
    let account = fx.account("alice").await;
    fx.member(a, account, "member").await;
    fx.member(b, account, "member").await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;
    let router = fx.token_endpoint().await;
    Setup {
        fx,
        router,
        browser,
        a,
        b,
    }
}

impl Setup {
    /// The token response of `client` for `scope` in `household`.
    async fn tokens(&self, client: &str, scope: &str, household: HouseholdId) -> TokenAnswer {
        let redirect = if client == APP_CLIENT_ID {
            APP_PRIVATE_USE_REDIRECT
        } else {
            TOOL_REDIRECT
        };
        let code = code_for(&self.browser, client, redirect, scope, household, &[]).await;
        let answer = exchange(&self.router, client, redirect, &code).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
        answer
    }

    async fn claims(&self, token: &str) -> serde_json::Value {
        claims(token, &self.fx.jwks().await).0
    }
}

/// Exchanges `subject` of `subject_type` as the public client `client`
/// with the `extra` parameters.
async fn exchange_token(
    router: &axum::Router,
    client: &str,
    subject: &str,
    subject_type: &str,
    extra: &[(&str, &str)],
) -> TokenAnswer {
    let mut form = vec![
        ("grant_type", GRANT),
        ("client_id", client),
        ("subject_token", subject),
        ("subject_token_type", subject_type),
    ];
    form.extend_from_slice(extra);
    token_request(router, &form, None).await
}

#[track_caller]
fn assert_error(answer: &TokenAnswer, error: &str) {
    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{:?}", answer.body);
    assert_eq!(answer.error(), Some(error), "{:?}", answer.body);
}

#[tokio::test]
async fn other_client_cannot_exchange() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read", s.a).await;
    for (subject, kind) in [
        (app.str("access_token"), ACCESS),
        (app.str("refresh_token"), REFRESH),
    ] {
        let answer = exchange_token(&s.router, TOOL, &subject, kind, &[]).await;
        assert_error(&answer, "invalid_grant");
    }
    // The owner's refresh token was not touched.
    let own = refresh(&s.router, APP_CLIENT_ID, &app.str("refresh_token")).await;
    assert_eq!(own.status, StatusCode::OK, "{:?}", own.body);
}

#[tokio::test]
async fn exchanged_token_does_not_outlive_subject() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read files:read", s.a).await;
    let subject = s.claims(&app.str("access_token")).await;
    s.fx.clock.advance(time::Duration::minutes(6));
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("access_token"),
        ACCESS,
        &[("scope", "core:read")],
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_eq!(answer.str("issued_token_type"), ACCESS);
    assert_eq!(answer.str("scope"), "core:read");
    assert!(answer.body.get("refresh_token").is_none());
    let issued = s.claims(&answer.str("access_token")).await;
    assert!(issued["exp"].as_i64() <= subject["exp"].as_i64());
    assert!(answer.body["expires_in"].as_i64() <= Some(4 * 60));
    assert_eq!(issued["sid"], subject["sid"]);
    assert_eq!(issued["auth_time"], subject["auth_time"]);
    assert_eq!(issued["hh"], subject["hh"]);
    assert_ne!(issued["jti"], subject["jti"]);
}

#[tokio::test]
async fn refresh_exchange_rotates_and_rebinds() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read", s.a).await;
    let subject = s.claims(&app.str("access_token")).await;
    let b = s.b.to_string();
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("refresh_token"),
        REFRESH,
        &[("household", &b)],
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    let issued = s.claims(&answer.str("access_token")).await;
    assert_eq!(issued["hh"], b.as_str());
    assert_eq!(issued["sid"], subject["sid"]);
    assert_eq!(issued["auth_time"], subject["auth_time"]);
    assert_eq!(issued["aud"], format!("{ISSUER}/api"));
    let rotated = answer.str("refresh_token");
    assert_ne!(rotated, app.str("refresh_token"));
    // The family is bound to B from now on.
    let next = refresh(&s.router, APP_CLIENT_ID, &rotated).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
    assert_eq!(s.claims(&next.str("access_token")).await["hh"], b.as_str());
    // The presented token was rotated: presenting it again is reuse.
    let reuse = refresh(&s.router, APP_CLIENT_ID, &app.str("refresh_token")).await;
    assert_error(&reuse, "invalid_grant");
    let after = refresh(&s.router, APP_CLIENT_ID, &next.str("refresh_token")).await;
    assert_error(&after, "invalid_grant");
}

#[tokio::test]
async fn revoked_sid_cannot_exchange() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read", s.a).await;
    let revoked = oauth_post(
        &s.router,
        "/oauth/revoke",
        &[
            ("client_id", APP_CLIENT_ID),
            ("token", &app.str("refresh_token")),
        ],
        None,
    )
    .await;
    assert_eq!(revoked.status, StatusCode::OK, "{:?}", revoked.body);
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("access_token"),
        ACCESS,
        &[],
    )
    .await;
    assert_error(&answer, "invalid_grant");
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("refresh_token"),
        REFRESH,
        &[],
    )
    .await;
    assert_error(&answer, "invalid_grant");
}

#[tokio::test]
async fn unsupported_subject_token_type_is_invalid_request() {
    let s = setup().await;
    let app = s.tokens(APP_CLIENT_ID, "core:read", s.a).await;
    let answer = exchange_token(
        &s.router,
        APP_CLIENT_ID,
        &app.str("access_token"),
        "urn:ietf:params:oauth:token-type:id_token",
        &[],
    )
    .await;
    assert_error(&answer, "invalid_request");
}

//! `POST /oauth/introspect` (RFC 7662): a client learns about its own
//! tokens only.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use common::oauth::{
    Browser, TOOL, TOOL_REDIRECT, TokenAnswer, VERIFIER, code_for, confidential_client,
    dynamic_client, exchange, oauth_post, token_request,
};
use http::StatusCode;
use serde_json::json;
use stube_identity::crypto::{OpaqueKind, OpaqueToken};

const SERVER: &str = "server-app";

/// A confidential client's and `TOOL`'s tokens for one member.
struct Setup {
    fx: Fixture,
    router: axum::Router,
    household: stube_sdk::HouseholdId,
    account: stube_sdk::AccountId,
    secret: OpaqueToken,
    own: TokenAnswer,
    foreign: TokenAnswer,
}

async fn setup() -> Setup {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    let secret = OpaqueToken::generate(OpaqueKind::ClientSecret).unwrap();
    confidential_client(&fx, SERVER, secret.expose()).await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;
    let router = fx.token_endpoint().await;
    let scope = "core:read offline_access";
    let code = code_for(&browser, SERVER, TOOL_REDIRECT, scope, household, &[]).await;
    let own = token_request(
        &router,
        &[
            ("grant_type", "authorization_code"),
            ("redirect_uri", TOOL_REDIRECT),
            ("code", code.as_str()),
            ("code_verifier", VERIFIER),
        ],
        Some((SERVER, secret.expose())),
    )
    .await;
    assert_eq!(own.status, StatusCode::OK, "{:?}", own.body);
    let code = code_for(&browser, TOOL, TOOL_REDIRECT, scope, household, &[]).await;
    let foreign = exchange(&router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(foreign.status, StatusCode::OK, "{:?}", foreign.body);
    Setup {
        fx,
        router,
        household,
        account,
        secret,
        own,
        foreign,
    }
}

impl Setup {
    async fn introspect(&self, token: &str) -> TokenAnswer {
        oauth_post(
            &self.router,
            "/oauth/introspect",
            &[("token", token)],
            Some((SERVER, self.secret.expose())),
        )
        .await
    }
}

#[tokio::test]
async fn own_tokens_are_active() {
    let s = setup().await;
    for name in ["refresh_token", "access_token"] {
        let answer = s.introspect(&s.own.str(name)).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
        let body = &answer.body;
        assert_eq!(body["active"], true, "{name}: {body:?}");
        assert_eq!(body["hh"], s.household.to_string());
        assert_eq!(body["sub"], s.account.to_string());
        assert_eq!(body["client_id"], SERVER);
        assert_eq!(body["scope"], "core:read offline_access");
        assert_eq!(body["aud"], "https://home.example/api");
        assert_eq!(body["kind"], "user");
        assert!(body["exp"].is_i64());
        // Nothing beyond what the spec lists.
        let mut keys: Vec<&str> = body
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "active",
                "aud",
                "client_id",
                "exp",
                "hh",
                "kind",
                "scope",
                "sub"
            ]
        );
    }
}

#[tokio::test]
async fn foreign_token_is_inactive() {
    let s = setup().await;
    for name in ["refresh_token", "access_token"] {
        let answer = s.introspect(&s.foreign.str(name)).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
        assert_eq!(answer.body, json!({ "active": false }));
    }
    for token in ["garbage", "stube_pat_0123456789abcdef"] {
        assert_eq!(s.introspect(token).await.body, json!({ "active": false }));
    }
}

#[tokio::test]
async fn revoked_and_expired_tokens_are_inactive() {
    let s = setup().await;
    let revoked = oauth_post(
        &s.router,
        "/oauth/revoke",
        &[("token", &s.own.str("refresh_token"))],
        Some((SERVER, s.secret.expose())),
    )
    .await;
    assert_eq!(revoked.status, StatusCode::OK, "{:?}", revoked.body);
    for name in ["refresh_token", "access_token"] {
        let answer = s.introspect(&s.own.str(name)).await;
        assert_eq!(answer.body, json!({ "active": false }), "{name}");
    }
    s.fx.clock.advance(time::Duration::days(31));
    let foreign = oauth_post(
        &s.router,
        "/oauth/introspect",
        &[
            ("client_id", TOOL),
            ("token", &s.foreign.str("refresh_token")),
        ],
        None,
    )
    .await;
    assert_eq!(foreign.body, json!({ "active": false }));
}

#[tokio::test]
async fn unauthenticated_introspection_is_invalid_client() {
    let s = setup().await;
    let token = s.own.str("refresh_token");
    let answer = oauth_post(&s.router, "/oauth/introspect", &[("token", &token)], None).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.error(), Some("invalid_client"));
    // A confidential client must send its secret.
    let answer = oauth_post(
        &s.router,
        "/oauth/introspect",
        &[("client_id", SERVER), ("token", &token)],
        None,
    )
    .await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.error(), Some("invalid_client"));
}

#[tokio::test]
async fn access_token_is_inactive_once_expired() {
    let s = setup().await;
    // Within the verifiers' skew, but past `exp`.
    s.fx.clock.advance(time::Duration::seconds(610));
    let answer = s.introspect(&s.own.str("access_token")).await;
    assert_eq!(answer.body, json!({ "active": false }));
}

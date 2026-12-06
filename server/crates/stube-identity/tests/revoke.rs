//! `POST /oauth/revoke` (RFC 7009): a client ends its own grants; anything
//! else is a no-op that still answers 200.

pub mod common;

use common::Fixture;
use common::oauth::{
    Browser, TOOL, TOOL_REDIRECT, TokenAnswer, code_for, dynamic_client, exchange, oauth_post,
    refresh, web_client,
};
use http::StatusCode;
use stube_identity::oauth::clients::APP_CLIENT_ID;
use stube_identity::tokens::verify::Resource;

/// A member's refresh and access tokens from `TOOL`, and the endpoints.
struct Setup {
    fx: Fixture,
    router: axum::Router,
    refresh_token: String,
    access_token: String,
}

async fn setup() -> Setup {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    web_client(&fx).await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;
    let router = fx.token_endpoint().await;
    let code = code_for(
        &browser,
        TOOL,
        TOOL_REDIRECT,
        "core:read offline_access",
        household,
        &[],
    )
    .await;
    let answer = exchange(&router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    Setup {
        refresh_token: answer.str("refresh_token"),
        access_token: answer.str("access_token"),
        fx,
        router,
    }
}

async fn revoke(router: &axum::Router, client: &str, token: &str) -> TokenAnswer {
    oauth_post(
        router,
        "/oauth/revoke",
        &[("client_id", client), ("token", token)],
        None,
    )
    .await
}

async fn accepted(fx: &Fixture, token: &str) -> bool {
    fx.token_verifier(Resource::Api).verify(token).await.is_ok()
}

#[tokio::test]
async fn logout_reaches_access_tokens() {
    let s = setup().await;
    assert!(accepted(&s.fx, &s.access_token).await);
    let answer = revoke(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    // The family's access token and refresh token both stop working.
    assert!(!accepted(&s.fx, &s.access_token).await);
    let after = refresh(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(after.error(), Some("invalid_grant"));
    // Revoking it again is still a 200.
    let again = revoke(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(again.status, StatusCode::OK);
}

#[tokio::test]
async fn access_token_revocation_denies_only_its_jti() {
    let s = setup().await;
    let next = refresh(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
    let answer = oauth_post(
        &s.router,
        "/oauth/revoke",
        &[
            ("client_id", TOOL),
            ("token", &s.access_token),
            ("token_type_hint", "access_token"),
        ],
        None,
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert!(!accepted(&s.fx, &s.access_token).await);
    // The family lives on: its other access token and its refresh token.
    assert!(accepted(&s.fx, &next.str("access_token")).await);
    let rotated = refresh(&s.router, TOOL, &next.str("refresh_token")).await;
    assert_eq!(rotated.status, StatusCode::OK, "{:?}", rotated.body);
}

#[tokio::test]
async fn foreign_client_revocation_is_noop() {
    let s = setup().await;
    for token in [&s.refresh_token, &s.access_token] {
        let answer = revoke(&s.router, APP_CLIENT_ID, token).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    }
    // Unknown tokens and PATs, too, are a 200 without effect.
    for token in ["garbage", "stube_pat_0123456789abcdef"] {
        let answer = revoke(&s.router, TOOL, token).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    }
    assert!(accepted(&s.fx, &s.access_token).await);
    let own = refresh(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(own.status, StatusCode::OK, "{:?}", own.body);
}

#[tokio::test]
async fn revocation_needs_client_authentication() {
    let s = setup().await;
    let answer = oauth_post(
        &s.router,
        "/oauth/revoke",
        &[("token", &s.refresh_token)],
        None,
    )
    .await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.error(), Some("invalid_client"));
    let missing = oauth_post(&s.router, "/oauth/revoke", &[("client_id", TOOL)], None).await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing.error(), Some("invalid_request"));
    let own = refresh(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(own.status, StatusCode::OK, "{:?}", own.body);
}

#[tokio::test]
async fn expired_revocations_are_swept() {
    let s = setup().await;
    for token in [&s.access_token, &s.refresh_token] {
        let answer = revoke(&s.router, TOOL, token).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    }
    let verifiers = stube_identity::tokens::verify::TokenVerifiers::new(
        s.fx.db().clone(),
        s.fx.signing_keys(),
        &common::oauth::ISSUER.parse().unwrap(),
        s.fx.clock.clone(),
    );
    // Kept while an access token could still name them.
    assert_eq!(verifiers.sweep().await.unwrap(), 0);
    assert!(!accepted(&s.fx, &s.access_token).await);
    s.fx.clock.advance(time::Duration::minutes(12));
    assert_eq!(verifiers.sweep().await.unwrap(), 1, "the jti");
    s.fx.clock.advance(time::Duration::minutes(11));
    assert_eq!(verifiers.sweep().await.unwrap(), 1, "the sid");
}

#[tokio::test]
async fn sid_listed_until_its_last_token_expires() {
    use stube_identity::clock::Clock;
    let s = setup().await;
    // Some writers (session revocation through `/api/v1/me`) list a sid
    // only until the moment it was revoked.
    let (claims, _) = common::oauth::claims(&s.access_token, &s.fx.jwks().await);
    let sid: uuid::Uuid = claims["sid"].as_str().unwrap().parse().unwrap();
    let mut tx = s.fx.db().instance_tx().await.unwrap();
    sqlx::query("INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) VALUES ($1, $2, $2)")
        .bind(sid)
        .bind(s.fx.clock.now())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let verifiers = stube_identity::tokens::verify::TokenVerifiers::new(
        s.fx.db().clone(),
        s.fx.signing_keys(),
        &common::oauth::ISSUER.parse().unwrap(),
        s.fx.clock.clone(),
    );
    s.fx.clock.advance(time::Duration::minutes(10));
    assert_eq!(verifiers.sweep().await.unwrap(), 0);
    assert!(!accepted(&s.fx, &s.access_token).await);
}

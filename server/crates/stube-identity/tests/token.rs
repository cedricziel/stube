//! `POST /oauth/token`: the authorization code grant, client
//! authentication and access tokens.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::Fixture;
use common::oauth::{
    Browser, TOOL, TOOL_REDIRECT, VERIFIER, app_client, claims, code_for, dynamic_client, exchange,
    token_request,
};
use http::{StatusCode, header};
use stube_identity::oauth::clients::APP_CLIENT_ID;

/// A signed-in member of a household, a client and the token endpoint.
struct Setup {
    fx: Fixture,
    browser: Browser,
    household: stube_sdk::HouseholdId,
    account: stube_sdk::AccountId,
    router: axum::Router,
}

async fn setup() -> Setup {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;
    let router = fx.token_endpoint().await;
    Setup {
        fx,
        browser,
        household,
        account,
        router,
    }
}

async fn client_last_used(fx: &Fixture, id: &str) -> Option<time::OffsetDateTime> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let at = sqlx::query_scalar("SELECT last_used_at FROM core.oauth_clients WHERE id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    at
}

#[tokio::test]
async fn code_exchange_issues_household_bound_tokens() {
    let s = setup().await;
    assert_eq!(client_last_used(&s.fx, TOOL).await, None);
    let code = code_for(
        &s.browser,
        TOOL,
        TOOL_REDIRECT,
        "core:read offline_access",
        s.household,
        &[],
    )
    .await;
    let answer = exchange(&s.router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_eq!(
        answer.headers.get(header::CACHE_CONTROL).unwrap(),
        "no-store"
    );
    assert_eq!(answer.body["token_type"], "Bearer");
    assert_eq!(answer.body["expires_in"], 600);
    assert_eq!(answer.body["scope"], "core:read offline_access");
    assert!(answer.str("refresh_token").starts_with("stube_rt_"));
    assert!(
        answer.body.get("id_token").is_none(),
        "no openid, no ID token"
    );

    let (claims, alg) = claims(&answer.str("access_token"), &s.fx.jwks().await);
    assert_eq!(alg, "EdDSA");
    assert_eq!(claims["sub"], s.account.to_string());
    assert_eq!(claims["hh"], s.household.to_string());
    assert_eq!(claims["aud"], "https://home.example/api");
    assert_eq!(claims["kind"], "user");
    assert_eq!(claims["client_id"], TOOL);
    assert_eq!(
        claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap(),
        600
    );
    // The client is recorded as having obtained a token.
    assert_eq!(
        client_last_used(&s.fx, TOOL).await,
        Some(stube_identity::clock::Clock::now(&*s.fx.clock))
    );
}

#[tokio::test]
async fn link_kind_request_is_invalid_request() {
    let s = setup().await;
    let code = code_for(
        &s.browser,
        TOOL,
        TOOL_REDIRECT,
        "core:read",
        s.household,
        &[],
    )
    .await;
    let answer = token_request(
        &s.router,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", TOOL),
            ("redirect_uri", TOOL_REDIRECT),
            ("code", &code),
            ("code_verifier", VERIFIER),
            ("kind", "link"),
        ],
        None,
    )
    .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.error(), Some("invalid_request"));
    // Nothing was issued: the code is still good.
    let answer = exchange(&s.router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
}

#[tokio::test]
async fn wrong_verifier_is_invalid_grant() {
    let s = setup().await;
    let code = code_for(
        &s.browser,
        TOOL,
        TOOL_REDIRECT,
        "core:read",
        s.household,
        &[],
    )
    .await;
    let answer = token_request(
        &s.router,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", TOOL),
            ("redirect_uri", TOOL_REDIRECT),
            ("code", &code),
            (
                "code_verifier",
                "wrong-verifier-wrong-verifier-wrong-verifier-0",
            ),
        ],
        None,
    )
    .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.error(), Some("invalid_grant"));
    assert!(answer.body.get("access_token").is_none());
}

#[tokio::test]
async fn code_replay_revokes_family_sid() {
    let s = setup().await;
    app_client(&s.fx).await;
    let code = code_for(
        &s.browser,
        TOOL,
        TOOL_REDIRECT,
        "core:read offline_access",
        s.household,
        &[],
    )
    .await;
    let first = exchange(&s.router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(first.status, StatusCode::OK);
    let (claims, _) = claims(&first.str("access_token"), &s.fx.jwks().await);
    let sid: uuid::Uuid = claims["sid"].as_str().unwrap().parse().unwrap();

    // Presented again, even by another client, it revokes the family.
    let replay = exchange(&s.router, APP_CLIENT_ID, TOOL_REDIRECT, &code).await;
    assert_eq!(replay.status, StatusCode::BAD_REQUEST);
    assert_eq!(replay.error(), Some("invalid_grant"));

    // The family is revoked and its sid listed, so its tokens stop working.
    let mut tx = s.fx.db().instance_tx().await.unwrap();
    let (family_revoked, sid_listed): (bool, bool) = sqlx::query_as(
        "SELECT f.revoked_at IS NOT NULL, \
           EXISTS (SELECT 1 FROM core.revoked_sids WHERE sid = f.id) \
         FROM core.refresh_families f WHERE f.id = $1",
    )
    .bind(sid)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(family_revoked);
    assert!(sid_listed);
}

#[tokio::test]
async fn core_admin_follows_the_role_at_exchange() {
    let s = setup().await;
    let mut tx = s.fx.db().instance_tx().await.unwrap();
    let set_role =
        "UPDATE core.memberships SET role = $3 WHERE household_id = $1 AND account_id = $2";
    sqlx::query(set_role)
        .bind(s.household)
        .bind(s.account)
        .bind("admin")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let code = code_for(
        &s.browser,
        TOOL,
        TOOL_REDIRECT,
        "core:read core:admin",
        s.household,
        &[],
    )
    .await;
    // Demoted between consent and exchange.
    let mut tx = s.fx.db().instance_tx().await.unwrap();
    sqlx::query(set_role)
        .bind(s.household)
        .bind(s.account)
        .bind("member")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let answer = exchange(&s.router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_eq!(answer.body["scope"], "core:read");
}

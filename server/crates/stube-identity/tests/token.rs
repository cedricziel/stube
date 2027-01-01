//! `POST /oauth/token`: the authorization code grant, client
//! authentication, access and ID tokens, and `/oauth/userinfo`.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use axum::body::Body;
use common::Fixture;
use common::oauth::{
    Browser, TOOL, TOOL_REDIRECT, VERIFIER, claims, code_for, confidential_client, dynamic_client,
    exchange, refresh, token_request, web_client,
};
use http::{Request, StatusCode, header};
use stube_identity::oauth::clients::{
    APP_CLIENT_ID as APP, APP_PRIVATE_USE_REDIRECT as APP_REDIRECT,
};
use tower::ServiceExt;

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
    web_client(&fx).await;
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
    let replay = exchange(&s.router, APP, TOOL_REDIRECT, &code).await;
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
    let answer = refresh(&s.router, TOOL, &first.str("refresh_token")).await;
    assert_eq!(answer.error(), Some("invalid_grant"));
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

#[tokio::test]
async fn id_token_is_rs256_by_default() {
    let s = setup().await;
    let code = code_for(
        &s.browser,
        APP,
        APP_REDIRECT,
        "openid profile",
        s.household,
        &[],
    )
    .await;
    let answer = exchange(&s.router, APP, APP_REDIRECT, &code).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    let jwks = s.fx.jwks().await;
    let (id, alg) = claims(&answer.str("id_token"), &jwks);
    let (access, _) = claims(&answer.str("access_token"), &jwks);
    assert_eq!(alg, "RS256");
    assert_eq!(id["iss"], "https://home.example");
    assert_eq!(id["aud"], APP);
    assert_eq!(id["sub"], s.account.to_string());
    assert_eq!(id["sid"], access["sid"]);
    assert_eq!(id["amr"], serde_json::json!(["hwk"]));
    assert_eq!(id["preferred_username"], "alice");
    assert!(id["auth_time"].is_i64());
    assert_eq!(
        id["exp"].as_i64().unwrap() - id["iat"].as_i64().unwrap(),
        600
    );
    assert!(id.get("email").is_none(), "email only with the email scope");
}

#[tokio::test]
async fn id_token_echoes_nonce() {
    let s = setup().await;
    let code = code_for(
        &s.browser,
        APP,
        APP_REDIRECT,
        "openid",
        s.household,
        &[("nonce", "abc")],
    )
    .await;
    let answer = exchange(&s.router, APP, APP_REDIRECT, &code).await;
    let (id, _) = claims(&answer.str("id_token"), &s.fx.jwks().await);
    assert_eq!(id["nonce"], "abc");
}

#[tokio::test]
async fn confidential_client_without_secret_is_invalid_client() {
    const ID: &str = "server-app";
    let secret = stube_identity::crypto::OpaqueToken::generate(
        stube_identity::crypto::OpaqueKind::ClientSecret,
    )
    .unwrap();
    let s = setup().await;
    confidential_client(&s.fx, ID, secret.expose()).await;
    let code = code_for(&s.browser, ID, TOOL_REDIRECT, "core:read", s.household, &[]).await;
    let form = [
        ("grant_type", "authorization_code"),
        ("redirect_uri", TOOL_REDIRECT),
        ("code", code.as_str()),
        ("code_verifier", VERIFIER),
    ];
    let mut with_id = form.to_vec();
    with_id.push(("client_id", ID));

    let answer = token_request(&s.router, &with_id, None).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.error(), Some("invalid_client"));

    // Ten wrong secrets within a minute block the client for that minute;
    // requests without a secret do not count.
    let wrong = stube_identity::crypto::OpaqueToken::generate(
        stube_identity::crypto::OpaqueKind::ClientSecret,
    )
    .unwrap();
    for _ in 0..10 {
        let answer = token_request(&s.router, &form, Some((ID, wrong.expose()))).await;
        assert_eq!(answer.error(), Some("invalid_client"));
        assert!(answer.headers.contains_key(header::WWW_AUTHENTICATE));
    }
    let answer = token_request(&s.router, &form, Some((ID, secret.expose()))).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(answer.headers.contains_key(header::RETRY_AFTER));

    s.fx.clock.advance(time::Duration::seconds(61));
    let code = code_for(&s.browser, ID, TOOL_REDIRECT, "core:read", s.household, &[]).await;
    let mut form = form.to_vec();
    form[2] = ("code", &code);
    let answer = token_request(&s.router, &form, Some((ID, secret.expose()))).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
}

#[tokio::test]
async fn userinfo_requires_a_valid_token() {
    let s = setup().await;
    let code = code_for(
        &s.browser,
        APP,
        APP_REDIRECT,
        "openid profile",
        s.household,
        &[],
    )
    .await;
    let answer = exchange(&s.router, APP, APP_REDIRECT, &code).await;
    let access = answer.str("access_token");

    let call = |authorization: Option<String>| {
        let router = s.router.clone();
        async move {
            let mut request = Request::builder().uri("/oauth/userinfo");
            if let Some(value) = authorization {
                request = request.header(header::AUTHORIZATION, value);
            }
            router
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap()
        }
    };
    let response = call(None).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.headers().get(header::WWW_AUTHENTICATE).unwrap(),
        "Bearer error=\"invalid_token\""
    );
    let response = call(Some("Bearer not-a-token".into())).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = call(Some(format!("Bearer {access}"))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = http_body_util::BodyExt::collect(response.into_body())
        .await
        .unwrap()
        .to_bytes();
    let info: serde_json::Value = serde_json::from_slice(&body).unwrap();
    // Only a device is told; an app never asked the person for it.
    assert!(info.get("household_name").is_none(), "{info}");
    assert_eq!(info["sub"], s.account.to_string());
    assert_eq!(info["preferred_username"], "alice");
}

#[tokio::test]
async fn code_grant_needs_one_database_connection() {
    let mut s = setup().await;
    let code = code_for(
        &s.browser,
        TOOL,
        TOOL_REDIRECT,
        "openid core:read offline_access",
        s.household,
        &[],
    )
    .await;
    s.fx.narrow();
    let router = s.fx.token_endpoint().await;
    let answer = exchange(&router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert!(answer.body["id_token"].is_string(), "{:?}", answer.body);
}

//! `POST /bff/handoff` (design D28): the General app turns its bearer token
//! into a single-use code, stored only as a hash, for its webview to redeem.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;

use axum::body::Body;
use common::{Browser, Harness};
use http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt as _;
use sha2::{Digest as _, Sha256};
use stube_identity::clock::Clock as _;
use stube_identity::tokens::verify::Resource;
use stube_sdk::principal::{Jti, Principal};
use stube_sdk::{AccountId, BoxFuture, GlobalId, HouseholdId, Problem, TokenVerifier};
use time::Duration;
use tower::ServiceExt as _;
use uuid::Uuid;

const VERIFIER: &str = "dBjftJeZ4CVP-mJ92ZrkzKC8TRQZbm6jM0jrlZdaGT8";
const CHALLENGE: &str = "DzmZcb-I32eGqv06eqerygHF82lRjY3K_gBxYjLiEBs";
const APP_REDIRECT: &str = "dev.stube.app:/oauth/callback";

/// An access token of `client` for `account`, and its `sid`.
struct Token {
    access: String,
    refresh: String,
    sid: Uuid,
}

/// The General app's sign-in: an authorization-code grant of `stube-app` for
/// `scope`, redeemed at `/oauth/token`.
async fn app_token(h: &Harness, account: AccountId, scope: &str) -> Token {
    let mut browser = h.signed_in(account).await;
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("response_type", "code")
        .append_pair("client_id", "stube-app")
        .append_pair("redirect_uri", APP_REDIRECT)
        .append_pair("code_challenge", CHALLENGE)
        .append_pair("code_challenge_method", "S256")
        .append_pair("scope", scope)
        .append_pair("state", "xyz")
        .finish();
    let page = h
        .get(&mut browser, &format!("/oauth/authorize?{query}"))
        .await;
    let redirect = if page.status == StatusCode::SEE_OTHER {
        page
    } else {
        assert_eq!(page.status, StatusCode::OK, "{}", page.body);
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("csrf", &page.field("csrf"))
            .append_pair("request", &page.field("request"))
            .append_pair("decision", "allow")
            .finish();
        h.send(&mut browser, Method::POST, "/oauth/authorize", Some(form))
            .await
    };
    let location = redirect.location().unwrap();
    let code = url::Url::parse(location)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "code")
        .unwrap()
        .1
        .into_owned();
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "authorization_code")
        .append_pair("client_id", "stube-app")
        .append_pair("redirect_uri", APP_REDIRECT)
        .append_pair("code", &code)
        .append_pair("code_verifier", VERIFIER)
        .finish();
    let answer = h
        .send(&mut browser, Method::POST, "/oauth/token", Some(form))
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    let access = answer.json()["access_token"].as_str().unwrap().to_owned();
    let claims = access.split('.').nth(1).unwrap();
    let claims =
        base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, claims).unwrap();
    let claims: serde_json::Value = serde_json::from_slice(&claims).unwrap();
    Token {
        sid: claims["sid"].as_str().unwrap().parse().unwrap(),
        refresh: answer.json()["refresh_token"].as_str().unwrap().to_owned(),
        access,
    }
}

/// A member of "Home" with an app token for `scope`.
async fn member(h: &Harness, scope: &str) -> (HouseholdId, AccountId, Token) {
    let household = h.household("Home").await;
    let account = h.account("alice").await;
    h.member(household, account, "member").await;
    let token = app_token(h, account, scope).await;
    (household, account, token)
}

const APP_SCOPE: &str = "openid offline_access core:read";

/// `POST /bff/handoff` on `router` with `bearer`, and `extra` headers.
async fn post(
    router: &axum::Router,
    bearer: Option<&str>,
    extra: &[(&str, &str)],
) -> (StatusCode, http::HeaderMap, serde_json::Value) {
    let mut request = Request::builder()
        .method(Method::POST)
        .uri("/bff/handoff")
        .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [192, 0, 2, 10],
            40000,
        ))));
    if let Some(bearer) = bearer {
        request = request.header(header::AUTHORIZATION, format!("Bearer {bearer}"));
    }
    for (name, value) in extra {
        request = request.header(*name, *value);
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (parts.status, parts.headers, json)
}

/// The stored handoff rows: `(code_hash, account, household, parent_sid,
/// scopes, expires_at)`.
type Row = (
    Vec<u8>,
    AccountId,
    HouseholdId,
    Uuid,
    Vec<String>,
    time::OffsetDateTime,
);

async fn rows(h: &Harness) -> Vec<Row> {
    let mut tx = h.db().instance_tx().await.unwrap();
    let rows = sqlx::query_as(
        "SELECT code_hash, account_id, household_id, parent_sid, scopes, expires_at \
         FROM core.web_handoffs ORDER BY expires_at, code_hash",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

fn assert_problem(
    (status, headers, body): &(StatusCode, http::HeaderMap, serde_json::Value),
    expected: StatusCode,
    problem_type: &str,
) {
    assert_eq!(*status, expected, "{body}");
    assert_eq!(headers[header::CONTENT_TYPE], "application/problem+json");
    assert_eq!(body["type"], problem_type);
}

#[tokio::test]
async fn app_token_gets_code_stored_hashed() {
    let h = Harness::new().await;
    let (household, account, token) = member(&h, APP_SCOPE).await;

    let (status, headers, body) = post(&h.router, Some(&token.access), &[]).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(body["expires_in"], 60);
    let code = body["code"].as_str().unwrap();
    // 32 random bytes, base64url.
    assert_eq!(code.len(), 43, "{code}");

    // Only the hash is stored, with who may redeem it and for what.
    let stored = rows(&h).await;
    assert_eq!(stored.len(), 1);
    let (hash, stored_account, stored_household, sid, scopes, expires_at) = &stored[0];
    assert_eq!(hash.as_slice(), Sha256::digest(code.as_bytes()).as_slice());
    assert_eq!(*stored_account, account);
    assert_eq!(*stored_household, household);
    assert_eq!(*sid, token.sid);
    assert!(scopes.contains(&"core:read".to_owned()), "{scopes:?}");
    assert!(!scopes.iter().any(|s| s == "instance:admin"));
    assert_eq!(*expires_at, h.clock.now() + Duration::seconds(60));
    // The code itself is nowhere in the table.
    let mut tx = h.db().instance_tx().await.unwrap();
    let plain: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.web_handoffs WHERE code_hash = convert_to($1, 'UTF8')",
    )
    .bind(code)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(plain, 0);
}

#[tokio::test]
async fn web_client_token_is_403_forbidden() {
    let h = Harness::new().await;
    let (household, account, app) = member(&h, APP_SCOPE).await;
    // A `stube-web` access token, which the webview's own session holds.
    let web = h
        .identity
        .web_token_service()
        .exchange_handoff(app.sid, account, household, &["core:read".to_owned()])
        .await
        .unwrap();

    let answer = post(&h.router, Some(web.access_token.expose()), &[]).await;
    assert_problem(
        &answer,
        StatusCode::FORBIDDEN,
        "urn:stube:problem:forbidden",
    );
    assert_eq!(rows(&h).await.len(), 0);
}

#[tokio::test]
async fn token_without_core_read_is_403_forbidden() {
    let h = Harness::new().await;
    let (_, _, token) = member(&h, "openid offline_access").await;
    // The token is good: only its scopes are short.
    let verified = h
        .identity
        .token_verifier(Resource::Api)
        .verify(&token.access)
        .await
        .unwrap();
    assert!(!verified.scopes().has("core:read"));

    let answer = post(&h.router, Some(&token.access), &[]).await;
    assert_problem(
        &answer,
        StatusCode::FORBIDDEN,
        "urn:stube:problem:forbidden",
    );
    assert_eq!(rows(&h).await.len(), 0);
}

/// Answers every token with the same principal.
struct Fixed(Principal);

impl TokenVerifier for Fixed {
    fn verify<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

#[tokio::test]
async fn link_principal_is_403_forbidden() {
    let h = Harness::new().await;
    let household = h.household("Home").await;
    let link: GlobalId = "stube:core:link:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10"
        .parse()
        .unwrap();
    let principal = Principal::mint_link(
        link,
        household,
        Jti::new("link"),
        ["core:read"].into_iter().collect(),
    );
    let bff = h.bff_with(Arc::new(Fixed(principal)));

    let answer = post(&stube_web::bff_router(bff), Some("link-token"), &[]).await;
    assert_problem(
        &answer,
        StatusCode::FORBIDDEN,
        "urn:stube:problem:forbidden",
    );
    assert_eq!(rows(&h).await.len(), 0);
}

#[tokio::test]
async fn no_bearer_is_401_unauthenticated() {
    let h = Harness::new().await;
    let (browser, _, account) = h.web_member().await;
    let token = app_token(&h, account, APP_SCOPE).await;

    let unauthenticated = |answer: &(StatusCode, http::HeaderMap, serde_json::Value)| {
        assert_problem(
            answer,
            StatusCode::UNAUTHORIZED,
            "urn:stube:problem:unauthenticated",
        );
    };
    unauthenticated(&post(&h.router, None, &[]).await);
    unauthenticated(&post(&h.router, Some("not-a-token"), &[]).await);
    // A web session cookie is no substitute for the bearer token.
    let cookie = format!("__Host-stube_web={}", browser.jar["__Host-stube_web"]);
    unauthenticated(&post(&h.router, None, &[("cookie", &cookie)]).await);

    // A revoked app session no longer authenticates.
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", "stube-app")
        .append_pair("token", &token.refresh)
        .finish();
    let revoke = h
        .send(
            &mut Browser::default(),
            Method::POST,
            "/oauth/revoke",
            Some(form),
        )
        .await;
    assert_eq!(revoke.status, StatusCode::OK, "{}", revoke.body);
    unauthenticated(&post(&h.router, Some(&token.access), &[]).await);
    assert_eq!(rows(&h).await.len(), 0);
}

#[tokio::test]
async fn eleventh_code_in_a_minute_is_429_rate_limited() {
    let h = Harness::new().await;
    let (household, account, token) = member(&h, APP_SCOPE).await;
    for n in 1..=10 {
        let (status, _, body) = post(&h.router, Some(&token.access), &[]).await;
        assert_eq!(status, StatusCode::CREATED, "code {n}: {body}");
    }
    let limited = post(&h.router, Some(&token.access), &[]).await;
    assert_problem(
        &limited,
        StatusCode::TOO_MANY_REQUESTS,
        "urn:stube:problem:rate-limited",
    );
    assert!(limited.1.contains_key(header::RETRY_AFTER));
    assert_eq!(rows(&h).await.len(), 10);

    // Another account is counted on its own.
    let bob = h.account("bob").await;
    h.member(household, bob, "member").await;
    let other = app_token(&h, bob, APP_SCOPE).await;
    let (status, _, body) = post(&h.router, Some(&other.access), &[]).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // The minute passes, and the first account may ask again.
    h.clock.advance(Duration::seconds(61));
    let token = app_token(&h, account, APP_SCOPE).await;
    let (status, _, body) = post(&h.router, Some(&token.access), &[]).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[tokio::test]
async fn retry_with_same_idempotency_key_mints_new_code() {
    let h = Harness::new().await;
    let (_, _, token) = member(&h, APP_SCOPE).await;
    let key = [("idempotency-key", "retry-1")];

    let first = post(&h.router, Some(&token.access), &key).await;
    let second = post(&h.router, Some(&token.access), &key).await;
    assert_eq!(first.0, StatusCode::CREATED);
    assert_eq!(second.0, StatusCode::CREATED);
    // The key is ignored: a retry is another code, and the first is unused.
    assert_ne!(first.2["code"], second.2["code"]);
    assert_eq!(rows(&h).await.len(), 2);
}

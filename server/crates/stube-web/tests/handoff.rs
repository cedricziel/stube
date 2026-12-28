//! `/bff/handoff` (design D28): the General app turns its bearer token into a
//! single-use code, stored only as a hash, and its webview redeems it with the
//! code in a request header a link cannot carry.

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
        .exchange_handoff(
            app.sid,
            account,
            household,
            &["core:read".to_owned()],
            stube_identity::clock::Clock::now(&*h.clock),
        )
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

/// A code for the app session of `token`.
async fn code(h: &Harness, token: &Token) -> String {
    let (status, _, body) = post(&h.router, Some(&token.access), &[]).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["code"].as_str().unwrap().to_owned()
}

/// The header that carries the code: what a link cannot add.
const CODE_HEADER: &str = "stube-handoff-code";

/// The webview's top-level load of `/bff/handoff`, as the app makes it: the
/// code in [`CODE_HEADER`], none in the URL, and no site initiated it.
async fn load(
    h: &Harness,
    webview: &mut Browser,
    code: &str,
    return_to: &str,
    site: &str,
) -> common::Answer {
    load_with(
        h,
        webview,
        return_to,
        &[(CODE_HEADER, code), ("sec-fetch-site", site)],
    )
    .await
}

/// `GET /bff/handoff?return_to=…` with exactly `headers`.
async fn load_with(
    h: &Harness,
    webview: &mut Browser,
    return_to: &str,
    headers: &[(&str, &str)],
) -> common::Answer {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("return_to", return_to)
        .finish();
    h.get_with(webview, &format!("/bff/handoff?{query}"), headers)
        .await
}

fn assert_expired_page(answer: &common::Answer) {
    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{}", answer.body);
    assert!(
        answer.body.contains("Sign-in link expired"),
        "{}",
        answer.body
    );
    assert!(
        answer.set_cookies().is_empty(),
        "{:?}",
        answer.set_cookies()
    );
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    assert!(
        !answer.body.contains("<script"),
        "the page carries no script"
    );
}

#[tokio::test]
async fn code_sets_cookie_and_redirects() {
    let h = Harness::new().await;
    let api = common::api::api(&h);
    let (household, account, token) = member(&h, APP_SCOPE).await;
    let code = code(&h, &token).await;
    let mut webview = Browser::default();

    let answer = load(&h, &mut webview, &code, "/bff/handoff/done", "none").await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    assert_eq!(answer.location(), Some("/bff/handoff/done"));
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    let cookies = answer.set_cookies();
    assert_eq!(cookies.len(), 1, "{cookies:?}");
    for attribute in [
        "__Host-stube_web=",
        "Path=/",
        "HttpOnly",
        "Secure",
        "SameSite=Strict",
    ] {
        assert!(cookies[0].contains(attribute), "{}", cookies[0]);
    }
    // The code is spent.
    assert_eq!(rows(&h).await.len(), 0);

    // The webview is signed in as the app's account and household, on a
    // family of its own linked to the app's.
    let session = h.get(&mut webview, "/bff/session").await;
    assert_eq!(session.status, StatusCode::OK, "{}", session.body);
    assert_eq!(session.json()["account_id"], account.to_string());
    assert_eq!(session.json()["household_id"], household.to_string());
    let mut tx = h.db().instance_tx().await.unwrap();
    let (sid, client, parent): (Uuid, String, Option<Uuid>) = sqlx::query_as(
        "SELECT f.id, f.client_id, f.parent_sid FROM core.web_sessions s \
         JOIN core.refresh_families f ON f.id = s.sid",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((client.as_str(), parent), ("stube-web", Some(token.sid)));
    assert_ne!(sid, token.sid);
    // Its same-origin API calls carry the cookie.
    let (status, body) = common::api::call(&api, &webview, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, format!("stube-web|{sid}|{account}|{household}"));

    // The done page is static, with no script, for the app to watch for.
    let done = h.get(&mut webview, "/bff/handoff/done").await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.body);
    assert!(!done.body.contains("<script"), "{}", done.body);
    assert_eq!(done.set_cookies().len(), 0);
    assert!(
        done.headers[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("default-src 'none'")
    );
}

#[tokio::test]
async fn second_use_renders_expired_page() {
    let h = Harness::new().await;
    let (_, _, token) = member(&h, APP_SCOPE).await;
    let code = code(&h, &token).await;

    let first = load(&h, &mut Browser::default(), &code, "/", "none").await;
    assert_eq!(first.status, StatusCode::SEE_OTHER, "{}", first.body);
    let second = load(&h, &mut Browser::default(), &code, "/", "none").await;
    assert_expired_page(&second);
    // Unknown and missing codes look the same.
    assert_expired_page(&load(&h, &mut Browser::default(), "nope", "/", "none").await);
    let missing = h
        .get_with(&mut Browser::default(), "/bff/handoff", &[])
        .await;
    assert_expired_page(&missing);
    let empty = load_with(&h, &mut Browser::default(), "/", &[(CODE_HEADER, "")]).await;
    assert_expired_page(&empty);
    assert_eq!(h.web_sessions().await, 1);
}

#[tokio::test]
async fn code_after_60_s_is_refused() {
    let h = Harness::new().await;
    let (_, _, token) = member(&h, APP_SCOPE).await;
    let last_second = code(&h, &token).await;
    let stale = code(&h, &token).await;

    // Still good one second before it expires ...
    h.clock.advance(Duration::seconds(59));
    let ok = load(&h, &mut Browser::default(), &last_second, "/", "none").await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER, "{}", ok.body);
    // ... and refused from the sixtieth second on, with nothing set.
    h.clock.advance(Duration::seconds(1));
    let mut webview = Browser::default();
    assert_expired_page(&load(&h, &mut webview, &stale, "/", "none").await);
    assert!(webview.jar.is_empty());
    assert_eq!(h.web_sessions().await, 1);
}

#[tokio::test]
async fn cross_site_load_sets_nothing() {
    let h = Harness::new().await;
    let (_, _, token) = member(&h, APP_SCOPE).await;
    let code = code(&h, &token).await;

    for site in ["cross-site", "same-site", "same-origin"] {
        let mut victim = Browser::default();
        let answer = load(&h, &mut victim, &code, "/", site).await;
        assert_expired_page(&answer);
        assert!(victim.jar.is_empty(), "{site}");
    }
    assert_eq!(h.web_sessions().await, 0);
    assert_eq!(rows(&h).await.len(), 1, "refused before it was spent");
    // The app's own load works, with `none` or with no `Sec-Fetch-Site`
    // (a webview that does not send one).
    let ok = load(&h, &mut Browser::default(), &code, "/", "none").await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER, "{}", ok.body);
    let code = self::code(&h, &token).await;
    let absent = load_with(&h, &mut Browser::default(), "/", &[(CODE_HEADER, &code)]).await;
    assert_eq!(absent.status, StatusCode::SEE_OTHER, "{}", absent.body);
}

/// The review of PR #993: a link a victim opens by hand reaches the server
/// with `Sec-Fetch-Site: none` or none at all, so those prove nothing. Only
/// the header the app adds does.
#[tokio::test]
async fn link_without_the_header_sets_nothing() {
    let h = Harness::new().await;
    let (household, _, token) = member(&h, APP_SCOPE).await;
    let code = code(&h, &token).await;
    let link = format!("/bff/handoff?code={code}&return_to=/app");

    // The victim already has a web session of their own.
    let bob = h.account("bob").await;
    h.member(household, bob, "member").await;
    let mut victim = h.signed_in(bob).await;
    let callback = h.sign_in_until_callback(&mut victim, "").await;
    let done = h.get(&mut victim, callback.location().unwrap()).await;
    assert_eq!(done.status, StatusCode::SEE_OTHER, "{}", done.body);
    let own = victim.jar.clone();
    assert_eq!(h.web_sessions().await, 1);
    for headers in [
        &[("sec-fetch-site", "none")][..],
        &[],
        &[("sec-fetch-site", "none"), ("sec-fetch-mode", "navigate")],
    ] {
        let answer = h.get_with(&mut victim, &link, headers).await;
        assert_expired_page(&answer);
        // Without return_to the same.
        let bare = h
            .get_with(&mut victim, &format!("/bff/handoff?code={code}"), headers)
            .await;
        assert_expired_page(&bare);
    }
    assert_eq!(victim.jar, own, "the victim's cookie is untouched");
    assert_eq!(h.web_sessions().await, 1, "the victim's session survives");
    assert_eq!(rows(&h).await.len(), 1, "the code is not spent");
    let session = h.get(&mut victim, "/bff/session").await;
    assert_eq!(session.status, StatusCode::OK, "{}", session.body);

    // The app's own request still redeems it.
    let ok = load(&h, &mut Browser::default(), &code, "/", "none").await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER, "{}", ok.body);
}

#[tokio::test]
async fn query_code_is_no_proof() {
    let h = Harness::new().await;
    let (_, _, token) = member(&h, APP_SCOPE).await;
    let code = code(&h, &token).await;
    let other = self::code(&h, &token).await;

    // A valid header cannot be combined with a code in the URL, whether it
    // is the same code or another one.
    for query in [code.as_str(), other.as_str(), "", "x"] {
        let answer = h
            .get_with(
                &mut Browser::default(),
                &format!("/bff/handoff?code={query}&return_to=/"),
                &[(CODE_HEADER, &code), ("sec-fetch-site", "none")],
            )
            .await;
        assert_expired_page(&answer);
    }
    assert_eq!(rows(&h).await.len(), 2, "no code was spent");
    assert_eq!(h.web_sessions().await, 0);
    // The header alone does it.
    let ok = load(&h, &mut Browser::default(), &code, "/", "none").await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER, "{}", ok.body);
}

#[tokio::test]
async fn malformed_or_repeated_proof_spends_nothing() {
    let h = Harness::new().await;
    let (_, _, token) = member(&h, APP_SCOPE).await;
    let code = code(&h, &token).await;
    let too_long = "A".repeat(129);
    let two_values = format!("{code}, {code}");
    let padded = format!(" {code}");

    let cases: Vec<(&str, Vec<(&str, &str)>)> = vec![
        (
            "header twice",
            vec![(CODE_HEADER, &code), (CODE_HEADER, &code)],
        ),
        (
            "valid code and an unknown one",
            vec![(CODE_HEADER, &code), (CODE_HEADER, "nope")],
        ),
        ("empty", vec![(CODE_HEADER, "")]),
        ("too long", vec![(CODE_HEADER, &too_long)]),
        ("a space", vec![(CODE_HEADER, "abc def")]),
        ("two values in one header", vec![(CODE_HEADER, &two_values)]),
        ("padded with a space", vec![(CODE_HEADER, &padded)]),
        (
            "Sec-Fetch-Site twice",
            vec![
                (CODE_HEADER, &code),
                ("sec-fetch-site", "none"),
                ("sec-fetch-site", "none"),
            ],
        ),
        (
            "Sec-Fetch-Site none and cross-site",
            vec![
                (CODE_HEADER, &code),
                ("sec-fetch-site", "none"),
                ("sec-fetch-site", "cross-site"),
            ],
        ),
        (
            "Sec-Fetch-Site cross-site and none",
            vec![
                (CODE_HEADER, &code),
                ("sec-fetch-site", "cross-site"),
                ("sec-fetch-site", "none"),
            ],
        ),
    ];
    for (name, headers) in cases {
        let mut webview = Browser::default();
        let answer = load_with(&h, &mut webview, "/", &headers).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{name}");
        assert_expired_page(&answer);
        assert!(webview.jar.is_empty(), "{name}");
    }
    assert_eq!(rows(&h).await.len(), 1, "no code was spent");
    assert_eq!(h.web_sessions().await, 0);
    // None of it used up the code.
    let ok = load(&h, &mut Browser::default(), &code, "/", "none").await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER, "{}", ok.body);
}

#[tokio::test]
async fn refusal_keeps_the_current_session() {
    let h = Harness::new().await;
    let api = common::api::api(&h);
    let (_, account, token) = member(&h, APP_SCOPE).await;
    let mut webview = Browser::default();
    let first = code(&h, &token).await;
    let answer = load(&h, &mut webview, &first, "/", "none").await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    let signed_in = webview.jar.clone();
    assert_eq!(h.web_sessions().await, 1);

    let next = code(&h, &token).await;
    // Every way to be refused: no proof, cross-site, an unknown code, a
    // spent one and an expired one.
    let refusals = [
        h.get_with(&mut webview, &format!("/bff/handoff?code={next}"), &[])
            .await,
        load(&h, &mut webview, &next, "/", "cross-site").await,
        load(&h, &mut webview, "unknown", "/", "none").await,
        load(&h, &mut webview, &first, "/", "none").await,
    ];
    for answer in &refusals {
        assert_expired_page(answer);
    }
    h.clock.advance(Duration::seconds(60));
    assert_expired_page(&load(&h, &mut webview, &next, "/", "none").await);
    assert_eq!(webview.jar, signed_in, "the cookie is the same");
    assert_eq!(h.web_sessions().await, 1);
    let (status, body) = common::api::call(&api, &webview, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // A load that redeems a code replaces the session, and only then.
    let fresh = code(&h, &token).await;
    let before = webview.jar["__Host-stube_web"].clone();
    let answer = load(&h, &mut webview, &fresh, "/", "none").await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    assert_ne!(webview.jar["__Host-stube_web"], before);
    assert_eq!(h.web_sessions().await, 1, "replaced, not added to");
    let session = h.get(&mut webview, "/bff/session").await;
    assert_eq!(session.json()["account_id"], account.to_string());
}

#[tokio::test]
async fn preflight_gets_no_cors_headers() {
    let h = Harness::new().await;
    // Another origin cannot send the header from a script: the browser asks
    // first, and the answer allows nothing.
    let request = Request::builder()
        .method(Method::OPTIONS)
        .uri("/bff/handoff?return_to=/")
        .header(header::ORIGIN, "https://evil.example")
        .header("access-control-request-method", "GET")
        .header("access-control-request-headers", CODE_HEADER)
        .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [192, 0, 2, 10],
            40000,
        ))))
        .body(Body::empty())
        .unwrap();
    let response = h.router.clone().oneshot(request).await.unwrap();
    assert!(!response.status().is_success(), "{}", response.status());
    let allowed: Vec<_> = response
        .headers()
        .keys()
        .filter(|name| name.as_str().starts_with("access-control-allow"))
        .collect();
    assert!(allowed.is_empty(), "{allowed:?}");
}

#[tokio::test]
async fn foreign_return_to_falls_back_to_root() {
    let h = Harness::new().await;
    let (_, _, token) = member(&h, APP_SCOPE).await;
    for target in [
        "//evil.example/app",
        "https://evil.example/app",
        "/\\evil.example",
        "/bff/logout",
        "/bff/handoff/done/",
        "/bff/handoff",
    ] {
        let code = code(&h, &token).await;
        let answer = load(&h, &mut Browser::default(), &code, target, "none").await;
        assert_eq!(answer.status, StatusCode::SEE_OTHER, "{target}");
        assert_eq!(answer.location(), Some("/"), "{target}");
    }
    // A path into the shell is kept as it is; no `return_to` means `/`.
    let code = code(&h, &token).await;
    let deep = "/app/files/folder/stube:files:folder:01J?sort=name";
    let answer = load(&h, &mut Browser::default(), &code, deep, "none").await;
    assert_eq!(answer.location(), Some(deep));
    let code = self::code(&h, &token).await;
    let none = h
        .get_with(
            &mut Browser::default(),
            "/bff/handoff",
            &[(CODE_HEADER, &code)],
        )
        .await;
    assert_eq!(none.location(), Some("/"));
}

#[tokio::test]
async fn dot_segment_return_to_falls_back_to_root() {
    let h = Harness::new().await;
    let (_, _, token) = member(&h, APP_SCOPE).await;
    for target in [
        "/app/../oauth/authorize",
        "/app/%2e%2e/oauth/authorize",
        "/bff/handoff/done/../../logout",
        "/bff/handoff/../logout",
        "/app/./files",
    ] {
        let code = code(&h, &token).await;
        let answer = load(&h, &mut Browser::default(), &code, target, "none").await;
        assert_eq!(answer.status, StatusCode::SEE_OTHER, "{target}");
        assert_eq!(answer.location(), Some("/"), "{target}");
    }
}

#[tokio::test]
async fn app_sign_out_ends_web_session() {
    let h = Harness::new().await;
    let api = common::api::api(&h);
    let (_, _, token) = member(&h, APP_SCOPE).await;
    let code = code(&h, &token).await;
    let mut webview = Browser::default();
    let answer = load(&h, &mut webview, &code, "/", "none").await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    let (status, body) = common::api::call(&api, &webview, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The app signs out.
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

    // The web session's access token stops within 30 s, and its next
    // refresh ends the session.
    h.clock.advance(Duration::seconds(30));
    let (status, body) = common::api::call(&api, &webview, "/api/v1/household").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    h.clock.advance(Duration::minutes(10));
    let (status, _) = common::api::call(&api, &webview, "/api/v1/household").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.web_sessions().await, 0);
}

#[tokio::test]
async fn code_of_a_signed_out_app_session_is_refused() {
    let h = Harness::new().await;
    let (_, _, token) = member(&h, APP_SCOPE).await;
    let code = code(&h, &token).await;
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", "stube-app")
        .append_pair("token", &token.refresh)
        .finish();
    h.send(
        &mut Browser::default(),
        Method::POST,
        "/oauth/revoke",
        Some(form),
    )
    .await;

    let mut webview = Browser::default();
    assert_expired_page(&load(&h, &mut webview, &code, "/", "none").await);
    assert!(webview.jar.is_empty());
    assert_eq!(h.web_sessions().await, 0);
}

/// Presents the refresh token of `token` at `/oauth/token`: the first time a
/// refresh, then a retry.
async fn refreshed(h: &Harness, token: &Token) -> Token {
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "refresh_token")
        .append_pair("client_id", "stube-app")
        .append_pair("refresh_token", &token.refresh)
        .finish();
    let mut app = Browser::default();
    let answer = h
        .send(&mut app, Method::POST, "/oauth/token", Some(form))
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    let text = |name: &str| answer.json()[name].as_str().unwrap().to_owned();
    Token {
        access: text("access_token"),
        refresh: text("refresh_token"),
        sid: token.sid,
    }
}

async fn assert_code_refused(h: &Harness, code: &str) {
    let mut webview = Browser::default();
    assert_expired_page(&load(h, &mut webview, code, "/", "none").await);
    assert!(webview.jar.is_empty());
    assert_eq!(h.web_sessions().await, 0);
}

#[tokio::test]
async fn a_discarded_reply_of_the_same_second_hands_off_nothing() {
    let h = Harness::new().await;
    let (_, _, token) = member(&h, APP_SCOPE).await;
    let discarded = refreshed(&h, &token).await;
    let early = code(&h, &discarded).await;
    let kept = refreshed(&h, &token).await;
    assert_code_refused(&h, &early).await;

    // Minutes later the discarded token would still be within its lifetime.
    h.clock.advance(Duration::minutes(5));
    let late = post(&h.router, Some(&discarded.access), &[]).await;
    assert_problem(
        &late,
        StatusCode::UNAUTHORIZED,
        "urn:stube:problem:unauthenticated",
    );

    let code = code(&h, &kept).await;
    let mut webview = Browser::default();
    let answer = load(&h, &mut webview, &code, "/", "none").await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
}

#[tokio::test]
async fn a_code_made_while_the_retry_waits_is_refused() {
    let h = Harness::new().await;
    let (_, _, token) = member(&h, APP_SCOPE).await;
    let discarded = refreshed(&h, &token).await;

    // The retry arrives and waits for the family, which this holds.
    let mut held = h.db().instance_tx().await.unwrap();
    sqlx::query("SELECT 1 FROM core.refresh_families WHERE id = $1 FOR UPDATE")
        .bind(token.sid)
        .execute(held.conn())
        .await
        .unwrap();
    let (_, code) = tokio::join!(refreshed(&h, &token), async {
        while !sqlx::query_scalar::<_, bool>(
            // Not `pg_stat_activity`: a transaction keeps seeing its first answer from there.
            "SELECT EXISTS (SELECT 1 FROM pg_locks \
             WHERE NOT granted AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
        )
        .fetch_one(held.conn())
        .await
        .unwrap()
        {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        h.clock.advance(Duration::seconds(2));
        let code = code(&h, &discarded).await;
        held.commit().await.unwrap();
        code
    });
    assert_code_refused(&h, &code).await;
}

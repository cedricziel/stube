//! The web session on the API (design D16, API authentication): the gateway
//! resolves `__Host-stube_web` through the BFF's `WebSessionAuthenticator`
//! into a `stube-web` access token and verifies it like any bearer token.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;

use axum::body::Body;
use axum::routing::get;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::{Browser, Harness, ORIGIN};
use http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use sha2::{Digest as _, Sha256};
use stube_identity::clock::Clock as _;
use stube_identity::tokens::verify::Resource;
use stube_sdk::contributions::{Collected, collect};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::openapi::openapi::path::Operation;
use stube_sdk::{
    BoxFuture, ClientId, Contributions, CoreProblem, HouseholdId, Manifest, Module, ModuleCtx,
    ModuleError, ModulesConfig, Principal, Problem, Registry, RouteMeta, RouteSpec, ScopeLevel,
    Validators,
};
use time::Duration;
use tower::ServiceExt as _;
use uuid::Uuid;

/// What a route answers: the principal's client, family, account and
/// household.
async fn whoami(principal: Principal) -> String {
    format!(
        "{}|{}|{}|{}",
        principal.client_id().map_or("", ClientId::as_str),
        principal
            .session_id()
            .map_or_else(String::new, |s| s.uuid().to_string()),
        principal
            .account_id()
            .map_or_else(String::new, |a| a.to_string()),
        principal
            .household_id()
            .map_or_else(String::new, |h| h.to_string()),
    )
}

/// The core with a household route, an instance-admin route and a
/// bearer-only route.
struct Core;

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(stube_sdk::CORE_ID, "0.1.0").contract("^1")
    }

    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
        c.add(RouteSpec::new(
            1,
            Method::GET,
            "/household",
            get(whoami),
            Operation::new(),
        ))
        .add(
            RouteSpec::new(
                1,
                Method::GET,
                "/admin/accounts",
                get(whoami),
                Operation::new(),
            )
            .with_meta(
                RouteMeta::rest(&Method::GET)
                    .with_scope(ScopeLevel::ExtraOnly)
                    .with_extra_scope("instance:admin"),
            ),
        )
        // Stands for `/mcp`, whose layer (mcp-host 3.2) reads only the
        // `Authorization` header, like a bearer-only route.
        .add(
            RouteSpec::new(1, Method::GET, "/mcp", get(whoami), Operation::new()).with_meta(
                RouteMeta::rest(&Method::GET).with_auth(stube_sdk::AuthMethods::Bearer),
            ),
        );
        Ok(())
    }
}

struct AllModulesOn;

impl HouseholdModules for AllModulesOn {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        _: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async { Ok(true) })
    }

    fn enabled_set(
        &self,
        _: HouseholdId,
    ) -> BoxFuture<'_, Result<std::collections::BTreeSet<String>, Problem>> {
        Box::pin(async { Ok(std::collections::BTreeSet::new()) })
    }
}

/// The gateway over [`Core`], authenticating web sessions with the BFF.
fn api(h: &Harness) -> axum::Router {
    let verifiers = stube_gateway::Verifiers::builder()
        .token(h.identity.token_verifier(Resource::Api))
        .app_password(Arc::new(DenyPasswords))
        .web_session(Arc::new(stube_web::WebSessions::new(h.bff.clone())), ORIGIN)
        .build()
        .unwrap();
    let mut registry = Registry::default();
    registry.register_core(Box::new(Core)).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    let Collected { contributions, .. } = collect(&order, &validators).unwrap();
    let modules: Arc<dyn HouseholdModules> = Arc::new(AllModulesOn);
    let sealer = h.bff.sealer.clone();
    let ctx_modules = modules.clone();
    let ctx = move |id: &'static str| -> ModuleCtx {
        let manifest = Manifest::new(id, "0.1.0").contract("^1");
        ModuleCtxBuilder::new(
            &manifest,
            serde_json::Value::Null,
            ModuleMetrics::new(id, Arc::new(SharedMetrics::default())),
        )
        .sealer(sealer.clone())
        .cursors(Arc::new(stube_gateway::SealedCursors::new(sealer.clone())))
        .household_modules(ctx_modules.clone())
        .build()
        .unwrap()
    };
    let idempotency: Arc<dyn stube_sdk::Idempotency> =
        Arc::new(stube_gateway::PgIdempotency::new(h.db().clone(), h.bff.sealer.clone()).unwrap());
    stube_gateway::with_error_rendering(
        stube_gateway::RouteTable::build(&contributions)
            .unwrap()
            .router(
                &ctx,
                &verifiers,
                &stube_gateway::HouseholdBinding::new(h.db().clone(), modules),
                &stube_gateway::RateLimits::new(
                    &stube_gateway::RateLimitConfig::default(),
                    Arc::new(|_, _| Some(std::net::Ipv4Addr::LOCALHOST.into())),
                ),
                &idempotency,
            ),
    )
}

struct DenyPasswords;

impl stube_sdk::AppPasswordVerifier for DenyPasswords {
    fn verify<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Unauthenticated)) })
    }
}

/// `GET path` on `api` from the shell: same-origin, with `browser`'s cookies.
async fn call(api: &axum::Router, browser: &Browser, path: &str) -> (StatusCode, String) {
    let cookies: Vec<String> = browser
        .jar
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    let request = Request::get(path)
        .header("cookie", cookies.join("; "))
        .header("sec-fetch-site", "same-origin")
        .body(Body::empty())
        .unwrap();
    let response = api.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// A member of "Home" signed in to the web desktop.
async fn signed_in(h: &Harness) -> (Browser, HouseholdId, stube_sdk::AccountId) {
    let household = h.household("Home").await;
    let account = h.account("alice").await;
    h.member(household, account, "member").await;
    let mut browser = h.signed_in(account).await;
    let callback = h.sign_in_until_callback(&mut browser, "").await;
    let done = h.get(&mut browser, callback.location().unwrap()).await;
    assert_eq!(done.status, StatusCode::SEE_OTHER, "{}", done.body);
    (browser, household, account)
}

/// The stored session's `(sid, admin_sid, refresh_sealed, last_seen_at)`.
async fn row(h: &Harness) -> (Uuid, Option<Uuid>, Vec<u8>, time::OffsetDateTime) {
    let mut tx = h.db().instance_tx().await.unwrap();
    let row = sqlx::query_as(
        "SELECT sid, admin_sid, refresh_sealed, last_seen_at FROM core.web_sessions",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    row
}

#[tokio::test]
async fn cookie_request_has_stube_web_principal() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, household, account) = signed_in(&h).await;
    let (sid, _, sealed, seen) = row(&h).await;

    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, format!("stube-web|{sid}|{account}|{household}"));

    // The access token from the sign-in is cached: nothing is refreshed, and
    // use within 5 minutes of the last recorded one is not written.
    h.clock.advance(Duration::minutes(4));
    let (status, _) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(row(&h).await, (sid, None, sealed.clone(), seen));

    // 60 s before it expires, the token is refreshed in the same family and
    // the rotated refresh token stored; the use is recorded.
    h.clock.advance(Duration::minutes(5));
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, format!("stube-web|{sid}|{account}|{household}"));
    let (same_sid, _, rotated, last_seen) = row(&h).await;
    assert_eq!(same_sid, sid);
    assert_ne!(rotated, sealed);
    assert_eq!(last_seen, h.clock.now());

    // The refreshed token is cached in turn.
    let (status, _) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(row(&h).await.2, rotated);
}

#[tokio::test]
async fn admin_path_uses_admin_family() {
    let h = Harness::new().await;
    let api = api(&h);
    let (mut browser, household, account) = signed_in(&h).await;
    let (sid, _, _, _) = row(&h).await;
    let mut tx = h.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET instance_admin = true WHERE id = $1")
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Without an admin family, an admin path gets the household family,
    // which lacks `instance:admin`.
    let (status, body) = call(&api, &browser, "/api/v1/admin/accounts").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // An admin sign-in, stored beside the household family as the admin
    // callback (group 15) will.
    let verifier = "admin-verifier-0123456789-0123456789-0123456789";
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let authorize = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("response_type", "code")
        .append_pair("client_id", "stube-web")
        .append_pair("redirect_uri", &format!("{ORIGIN}/bff/callback"))
        .append_pair("scope", "openid instance:admin")
        .append_pair("state", "admin-state")
        .append_pair("nonce", "admin-nonce")
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("resource", &format!("{ORIGIN}/api"))
        .finish();
    let callback = h
        .authorize_until_callback(&mut browser, &format!("/oauth/authorize?{authorize}"))
        .await;
    let location = url::Url::parse(callback.location().unwrap()).unwrap();
    let code = location
        .query_pairs()
        .find(|(k, _)| k == "code")
        .unwrap()
        .1
        .into_owned();
    let grant = h.bff.tokens.exchange_code(&code, verifier).await.unwrap();
    assert_eq!(grant.household, None);
    let admin_sid = grant.sid;
    let mut tx = h.db().instance_tx().await.unwrap();
    let id: Uuid = sqlx::query_scalar("SELECT id FROM core.web_sessions")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    let sealed = h
        .bff
        .sealer
        .seal(
            "stube/web-session/admin/v1",
            id.as_bytes(),
            grant.refresh_token.unwrap().expose().as_bytes(),
        )
        .unwrap();
    sqlx::query(
        "UPDATE core.web_sessions SET admin_refresh_sealed = $2, admin_sid = $3, \
           admin_auth_time = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(sealed)
    .bind(admin_sid)
    .bind(grant.auth_time)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let (status, body) = call(&api, &browser, "/api/v1/admin/accounts").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, format!("stube-web|{admin_sid}|{account}|"));
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, format!("stube-web|{sid}|{account}|{household}"));
}

#[tokio::test]
async fn expired_session_is_401_and_row_deleted() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = signed_in(&h).await;
    assert_eq!(h.web_sessions().await, 1);

    h.clock.advance(Duration::days(14));
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(body.contains("urn:stube:problem:unauthenticated"), "{body}");
    assert_eq!(h.web_sessions().await, 0);
}

#[tokio::test]
async fn mcp_ignores_cookie() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = signed_in(&h).await;
    let (_, _, _, seen) = row(&h).await;
    h.clock.advance(Duration::minutes(10));

    let (status, body) = call(&api, &browser, "/api/v1/mcp").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    // The session was never consulted: its use is not recorded.
    assert_eq!(row(&h).await.3, seen);
}

#[tokio::test]
async fn refresh_token_that_does_not_open_signs_out() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = signed_in(&h).await;
    let mut tx = h.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.web_sessions SET refresh_sealed = '\\x00'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Once the cached token is stale, the refresh fails for good: the
    // session ends rather than answering 503 until it expires.
    h.clock.advance(Duration::minutes(10));
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(h.web_sessions().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_requests_after_expiry_share_one_refresh() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = signed_in(&h).await;
    let (sid, _, sealed, _) = row(&h).await;

    h.clock.advance(Duration::minutes(10));
    let path = "/api/v1/household";
    let answers = tokio::join!(
        call(&api, &browser, path),
        call(&api, &browser, path),
        call(&api, &browser, path),
        call(&api, &browser, path),
        call(&api, &browser, path),
    );
    for (status, body) in [answers.0, answers.1, answers.2, answers.3, answers.4] {
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    // No refresh token was presented twice: the family is intact and its
    // token was rotated once, so the next refresh works too.
    let (same_sid, _, rotated, _) = row(&h).await;
    assert_eq!(same_sid, sid);
    assert_ne!(rotated, sealed);
    h.clock.advance(Duration::minutes(10));
    let (status, body) = call(&api, &browser, path).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Identity's refresh tokens: one per sign-in, one more per rotation.
async fn refresh_tokens(h: &Harness) -> i64 {
    let mut tx = h.db().instance_tx().await.unwrap();
    let count = sqlx::query_scalar("SELECT count(*) FROM core.refresh_tokens")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    count
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn burst_of_20_refreshes_once() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = signed_in(&h).await;
    assert_eq!(refresh_tokens(&h).await, 1);

    h.clock.advance(Duration::minutes(10));
    let mut calls = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let (api, browser) = (api.clone(), browser.clone());
        calls.spawn(async move { call(&api, &browser, "/api/v1/household").await });
    }
    for (status, body) in calls.join_all().await {
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    // One rotation for the whole burst, and the family is still live.
    assert_eq!(refresh_tokens(&h).await, 2);
    let mut tx = h.db().instance_tx().await.unwrap();
    let revoked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.refresh_families WHERE revoked_at IS NOT NULL",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(revoked, 0);
}

#[tokio::test]
async fn invalid_grant_deletes_session() {
    let h = Harness::new().await;
    let api = api(&h);
    let (browser, _, _) = signed_in(&h).await;
    // Identity ends the family, as a sign-out elsewhere or a reuse would.
    let mut tx = h.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.refresh_families SET revoked_at = now()")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    h.clock.advance(Duration::minutes(10));
    let (status, body) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert!(body.contains("urn:stube:problem:unauthenticated"), "{body}");
    assert_eq!(h.web_sessions().await, 0);
    // The next request does not try again.
    let (status, _) = call(&api, &browser, "/api/v1/household").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

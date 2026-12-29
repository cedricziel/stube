//! `GET` and `PUT /api/v1/ui/desktop` (design D8) behind the gateway, with
//! its scope, household binding and idempotency layers; tokens are fakes the
//! gateway verifies by name.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use http::{HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_sdk::contributions::{Collected, collect};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::surface::{AppEntry, ClientSurface};
use stube_sdk::{
    AccountId, AppPasswordVerifier, BoxFuture, Contributions, CoreProblem, HouseholdId, Jti,
    Manifest, Module, ModuleCtx, ModuleError, ModulesConfig, Principal, PrincipalKind, Problem,
    Registry, Role, TokenVerifier, Validators,
};
use stube_testkit::documented::{Documented, Exchange};
use stube_web::Shell;
use stube_web::manifest::{Features, ManifestBuild, ManifestHandle, ManifestModule};
use tower::ServiceExt as _;

const INDEX: &[u8] =
    b"<!doctype html><html><head><script type=\"importmap\">{\"imports\":{}}</script></head></html>";
static SHELL_FILES: [(&str, &[u8]); 2] = [("index.html", INDEX), ("share.html", INDEX)];

/// Files and Music (with nav entries) and Sync (without) are on; Photos is
/// off.
struct Modules;

impl HouseholdModules for Modules {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        module: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        let on = module != "photos";
        Box::pin(async move { Ok(on) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(async { Ok(["files", "music", "sync"].map(str::to_owned).into()) })
    }
}

fn modules() -> Vec<ManifestModule> {
    let nav = |name: &'static str, id: &'static str| ClientSurface::new().nav(name, id);
    vec![
        ManifestModule::new("photos", "0.1.0", nav("Photos", "photos"), None),
        ManifestModule::new("music", "0.1.0", nav("Music", "music"), None),
        ManifestModule::new("sync", "0.1.0", ClientSurface::new(), None),
        ManifestModule::new(
            "files",
            "0.1.0",
            nav("Files", "files").app(AppEntry::new("notebook", "Notebook", "file-text")),
            None,
        ),
    ]
}

/// The core with the web part's routes.
struct Core(ManifestHandle);

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(stube_sdk::CORE_ID, "0.1.0").contract("^1")
    }

    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
        stube_web::manifest::contribute(&self.0)(c)
    }
}

/// Bearer tokens by name.
#[derive(Clone, Default)]
struct Tokens(HashMap<&'static str, Principal>);

impl TokenVerifier for Tokens {
    fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        let found = self.0.get(bearer).cloned();
        Box::pin(async move { found.ok_or_else(|| Problem::core(CoreProblem::Unauthenticated)) })
    }
}

struct NoPasswords;

impl AppPasswordVerifier for NoPasswords {
    fn verify<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Unauthenticated)) })
    }
}

struct Fixture {
    test_db: TestDb,
    db: stube_db::Db,
    a: HouseholdId,
    api: Router,
}

/// Households A and B, with Alice a member of both and Bob of A; tokens:
/// `alice` (A, read and write), `alice-b` (B), `alice-read` (A, read only),
/// `bob` (A), `link` (a share link in A) and `admin` (`instance:admin`,
/// no household).
async fn fixture() -> Fixture {
    let test_db = TestDb::new().await.unwrap();
    let db = test_db.db().clone();
    migrate(
        &db,
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_gateway::migrations(),
            stube_web::migrations(),
        ],
    )
    .await
    .unwrap();
    let households = Households::new(db.clone());
    let a = households.create("A").await.unwrap().id;
    let b = households.create("B").await.unwrap().id;
    let alice = account(&db, "alice").await;
    let bob = account(&db, "bob").await;
    for (household, account) in [(a, alice), (b, alice), (a, bob)] {
        member(&db, household, account).await;
    }
    let tokens = tokens(a, b, alice, bob);

    let handle = ManifestHandle::default();
    let shell = Shell::from_files(&SHELL_FILES).unwrap();
    handle.start(
        db.clone(),
        ManifestBuild::new(&shell, modules(), Features::default()),
    );
    let mut registry = Registry::default();
    registry.register_core(Box::new(Core(handle))).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    let Collected { contributions, .. } = collect(&order, &validators).unwrap();
    let household_modules: Arc<dyn HouseholdModules> = Arc::new(Modules);
    let (keys, _) = KeyRing::generate(1).unwrap();
    let sealer: Arc<dyn stube_sdk::sealer::Sealer> = Arc::new(PgSealer::new(keys));
    let ctx_modules = household_modules.clone();
    let ctx_sealer = sealer.clone();
    let ctx = move |id: &'static str| -> ModuleCtx {
        let manifest = Manifest::new(id, "0.1.0").contract("^1");
        ModuleCtxBuilder::new(
            &manifest,
            serde_json::Value::Null,
            ModuleMetrics::new(id, Arc::new(SharedMetrics::default())),
        )
        .sealer(ctx_sealer.clone())
        .cursors(Arc::new(stube_gateway::SealedCursors::new(
            ctx_sealer.clone(),
        )))
        .household_modules(ctx_modules.clone())
        .build()
        .unwrap()
    };
    let verifiers = stube_gateway::Verifiers::builder()
        .token(Arc::new(tokens))
        .app_password(Arc::new(NoPasswords))
        .build()
        .unwrap();
    let idempotency: Arc<dyn stube_sdk::Idempotency> =
        Arc::new(stube_gateway::PgIdempotency::new(db.clone(), sealer).unwrap());
    let api = stube_gateway::with_error_rendering(
        stube_gateway::RouteTable::build(&contributions)
            .unwrap()
            .router(
                &ctx,
                &verifiers,
                &stube_gateway::HouseholdBinding::new(db.clone(), household_modules),
                &stube_gateway::RateLimits::new(
                    &stube_gateway::RateLimitConfig::default(),
                    Arc::new(|_, _| Some(std::net::Ipv4Addr::LOCALHOST.into())),
                ),
                &idempotency,
            ),
    );
    Fixture {
        test_db,
        db,
        a,
        api,
    }
}

/// The fixture's tokens by name.
fn tokens(a: HouseholdId, b: HouseholdId, alice: AccountId, bob: AccountId) -> Tokens {
    let user = |account: AccountId, household: HouseholdId, scopes: &[&str]| {
        Principal::mint(
            PrincipalKind::User,
            Jti::new(format!("{account}-{household}-{}", scopes.len())),
            scopes.iter().copied().collect(),
        )
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(Role::Member)
    };
    let rw = ["core:read", "core:write"];
    Tokens(HashMap::from([
        ("alice", user(alice, a, &rw)),
        ("alice-b", user(alice, b, &rw)),
        ("alice-read", user(alice, a, &["core:read"])),
        ("bob", user(bob, a, &rw)),
        (
            "link",
            Principal::mint(
                PrincipalKind::Link,
                Jti::new("link"),
                rw.into_iter().collect(),
            )
            .with_household_id(a),
        ),
        (
            "admin",
            Principal::mint(
                PrincipalKind::User,
                Jti::new("admin"),
                ["instance:admin"].into_iter().collect(),
            )
            .with_account_id(alice),
        ),
    ]))
}

async fn account(db: &stube_db::Db, username: &str) -> AccountId {
    let id = AccountId::new();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, $2, now())",
    )
    .bind(id)
    .bind(username)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn member(db: &stube_db::Db, household: HouseholdId, account: AccountId) {
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'member', now())",
    )
    .bind(household)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

impl Answer {
    fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap()
    }

    fn problem(&self) -> String {
        self.json()["type"].as_str().unwrap_or_default().to_owned()
    }
}

async fn send(
    fx: &Fixture,
    method: Method,
    token: &str,
    headers: &[(&str, &str)],
    body: Option<String>,
) -> Answer {
    let sent = body
        .as_deref()
        .and_then(|body| serde_json::from_str(body).ok())
        .unwrap_or_default();
    let mut request = Request::builder()
        .method(method.clone())
        .uri("/api/v1/ui/desktop")
        .header("authorization", format!("Bearer {token}"));
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request
        .body(body.map_or_else(Body::empty, Body::from))
        .unwrap();
    let response = fx.api.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    Documented::new(&stube_web::desktop::routes(&ManifestHandle::default())).check(Exchange {
        method: &method,
        path: "/ui/desktop",
        request: &sent,
        status: parts.status,
        headers: &parts.headers,
        answer: &serde_json::from_slice(&body).unwrap_or_default(),
    });
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

async fn get(fx: &Fixture, token: &str) -> Answer {
    send(fx, Method::GET, token, &[], None).await
}

async fn put(
    fx: &Fixture,
    token: &str,
    headers: &[(&str, &str)],
    state: &serde_json::Value,
) -> Answer {
    send(fx, Method::PUT, token, headers, Some(state.to_string())).await
}

/// A desktop with one Files window at `x`.
fn desktop(x: i64) -> serde_json::Value {
    serde_json::json!({
        "v": 1,
        "windows": [{
            "id": "w_1", "app": "files", "route": "/files/folder/stube:files:folder:01J",
            "x": x, "y": 32, "w": 880, "h": 600, "state": "normal", "snap": null,
        }],
        "order": ["w_1"],
        "focused": "w_1",
        "dock": { "pinned": ["files"], "position": "left" },
        "preferences": { "theme": "dark", "contrast": "system", "motion": "system" },
    })
}

async fn rows(fx: &Fixture) -> i64 {
    let mut tx = fx.db.instance_tx().await.unwrap();
    let rows = sqlx::query_scalar("SELECT count(*) FROM core.web_desktops")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    rows
}

#[tokio::test]
async fn default_state_without_row() {
    let fx = fixture().await;
    let answer = get(&fx, "alice").await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.headers["content-type"], "application/json");
    assert_eq!(answer.headers["cache-control"], "private, no-cache");
    assert!(!answer.headers.contains_key("etag"));
    // Enabled modules with a nav entry, and their apps, in dock order.
    assert_eq!(
        answer.json(),
        serde_json::json!({
            "v": 1, "windows": [], "order": [], "focused": null,
            "dock": { "pinned": ["files", "music", "notebook"], "position": "bottom" },
            "preferences": { "theme": "system", "contrast": "system", "motion": "system" },
        })
    );
    assert_eq!(rows(&fx).await, 0);
}

#[tokio::test]
async fn put_then_get_round_trips_with_etag() {
    let fx = fixture().await;
    let saved = put(&fx, "alice", &[], &desktop(40)).await;
    assert_eq!(saved.status, StatusCode::NO_CONTENT, "{}", saved.body);
    assert_eq!(saved.headers["etag"], "\"1\"");
    let read = get(&fx, "alice").await;
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.headers["etag"], "\"1\"");
    assert_eq!(read.json(), desktop(40));

    let saved = put(&fx, "alice", &[("if-match", "\"1\"")], &desktop(80)).await;
    assert_eq!(saved.status, StatusCode::NO_CONTENT, "{}", saved.body);
    assert_eq!(saved.headers["etag"], "\"2\"");
    assert_eq!(get(&fx, "alice").await.json(), desktop(80));
    // Another member of the household has a desktop of their own.
    assert_eq!(
        get(&fx, "bob").await.json()["windows"],
        serde_json::json!([])
    );
}

#[tokio::test]
async fn stale_if_match_is_412() {
    let fx = fixture().await;
    let answer = put(&fx, "alice", &[("if-match", "\"1\"")], &desktop(40)).await;
    assert_eq!(
        answer.status,
        StatusCode::PRECONDITION_FAILED,
        "{}",
        answer.body
    );
    assert_eq!(rows(&fx).await, 0);
    put(&fx, "alice", &[], &desktop(40)).await;
    put(&fx, "alice", &[], &desktop(60)).await;
    let answer = put(&fx, "alice", &[("if-match", "\"1\"")], &desktop(80)).await;
    assert_eq!(answer.status, StatusCode::PRECONDITION_FAILED);
    assert_eq!(answer.problem(), "urn:stube:problem:precondition-failed");
    let read = get(&fx, "alice").await;
    assert_eq!(read.headers["etag"], "\"2\"");
    assert_eq!(read.json(), desktop(60));
}

#[tokio::test]
async fn oversized_body_is_413() {
    let fx = fixture().await;
    let mut state = desktop(40);
    state["padding"] = "x".repeat(70 * 1024).into();
    let answer = put(&fx, "alice", &[], &state).await;
    assert_eq!(
        answer.status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "{}",
        answer.body
    );
    assert_eq!(answer.problem(), "urn:stube:problem:payload-too-large");
    assert_eq!(rows(&fx).await, 0);
}

#[tokio::test]
async fn invalid_state_is_400_with_pointers() {
    let fx = fixture().await;
    let mut state = desktop(40);
    state["windows"] = (0..25).map(|_| desktop(1)["windows"][0].clone()).collect();
    let answer = put(&fx, "alice", &[], &state).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:validation");
    assert_eq!(answer.json()["errors"][0]["pointer"], "/windows");
    let answer = send(&fx, Method::PUT, "alice", &[], Some("{".into())).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{}", answer.body);
    assert_eq!(rows(&fx).await, 0);
}

#[tokio::test]
async fn retry_with_same_key_replays() {
    let fx = fixture().await;
    let key = [("idempotency-key", "\"save-1\"")];
    let first = put(&fx, "alice", &key, &desktop(40)).await;
    assert_eq!(first.status, StatusCode::NO_CONTENT, "{}", first.body);
    let retry = put(&fx, "alice", &key, &desktop(40)).await;
    assert_eq!(retry.status, StatusCode::NO_CONTENT, "{}", retry.body);
    assert_eq!(retry.headers["idempotency-replayed"], "true");
    assert_eq!(retry.headers["etag"], "\"1\"");
    // The version advanced once.
    assert_eq!(get(&fx, "alice").await.headers["etag"], "\"1\"");
}

#[tokio::test]
async fn reused_key_other_body_is_422() {
    let fx = fixture().await;
    let key = [("idempotency-key", "\"save-1\"")];
    put(&fx, "alice", &key, &desktop(40)).await;
    let answer = put(&fx, "alice", &key, &desktop(80)).await;
    assert_eq!(
        answer.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        answer.body
    );
    assert_eq!(answer.problem(), "urn:stube:problem:idempotency-key-reused");
    assert_eq!(get(&fx, "alice").await.json(), desktop(40));
}

#[tokio::test]
async fn link_principal_is_forbidden() {
    let fx = fixture().await;
    for answer in [
        get(&fx, "link").await,
        put(&fx, "link", &[], &desktop(40)).await,
    ] {
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
        assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    }
    assert_eq!(rows(&fx).await, 0);
}

#[tokio::test]
async fn instance_admin_token_is_household_required() {
    let fx = fixture().await;
    for answer in [
        get(&fx, "admin").await,
        put(&fx, "admin", &[], &desktop(40)).await,
    ] {
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
        assert_eq!(answer.problem(), "urn:stube:problem:household-required");
    }
}

#[tokio::test]
async fn missing_write_scope_is_forbidden() {
    let fx = fixture().await;
    put(&fx, "alice", &[], &desktop(40)).await;
    assert_eq!(get(&fx, "alice-read").await.json(), desktop(40));
    let answer = put(&fx, "alice-read", &[], &desktop(80)).await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    assert!(
        answer.headers["www-authenticate"]
            .to_str()
            .unwrap()
            .contains("scope=\"core:write\"")
    );
    assert_eq!(get(&fx, "alice").await.json(), desktop(40));
}

#[tokio::test]
async fn households_are_isolated() {
    let fx = fixture().await;
    put(&fx, "alice", &[], &desktop(40)).await;
    let other = get(&fx, "alice-b").await;
    assert_eq!(other.status, StatusCode::OK);
    assert_eq!(other.json()["windows"], serde_json::json!([]));
    put(&fx, "alice-b", &[], &desktop(80)).await;
    assert_eq!(get(&fx, "alice").await.json(), desktop(40));
    assert_eq!(get(&fx, "alice-b").await.json(), desktop(80));
    let mut tx = fx.db.instance_tx().await.unwrap();
    let in_a: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.web_desktops WHERE household_id = $1")
            .bind(fx.a)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(in_a, 1);
}

/// The backup may hold the desktop or none yet; either way an old tag stays stale.
#[tokio::test]
async fn a_desktop_tag_from_before_a_restore_is_412_after_it() {
    let current: &[(&str, &str)] = &[("if-match", "\"1\"")];
    for (restored, since) in [
        ("DELETE FROM core.web_desktops", &[][..]),
        ("UPDATE core.web_desktops SET version = 1", current),
    ] {
        let fx = fixture().await;
        put(&fx, "alice", &[], &desktop(40)).await;
        let held = put(&fx, "alice", current, &desktop(60)).await;
        assert_eq!(held.headers["etag"], "\"2\"");

        let admin = sqlx::PgPool::connect(fx.test_db.admin_url()).await.unwrap();
        let mut admin = admin.acquire().await.unwrap();
        sqlx::query(restored).execute(&mut *admin).await.unwrap();
        stube_db::versions::record_floor(&mut admin).await.unwrap();
        stube_db::versions::raise_floor(&fx.db).await.unwrap();

        let saved = put(&fx, "alice", since, &desktop(70)).await;
        assert_eq!(saved.status, StatusCode::NO_CONTENT, "{}", saved.body);
        // As many writes as the old server made.
        let tag = saved.headers["etag"].to_str().unwrap();
        put(&fx, "alice", &[("if-match", tag)], &desktop(75)).await;
        let stale = put(&fx, "alice", &[("if-match", "\"2\"")], &desktop(80)).await;
        assert_eq!(stale.status, StatusCode::PRECONDITION_FAILED, "{restored}");
    }
}

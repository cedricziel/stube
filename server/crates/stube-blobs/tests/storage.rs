//! Storage usage and quota administration (blob-storage tasks 14.1 and 14.2): the usage
//! document, its household figures for managers, account quotas and the instance-admin
//! household quota, through the real gateway so scopes and idempotent replay apply.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::body::Body;
use http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use stube_db::migrate::migrate;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::Blobs as _;
use stube_sdk::authz::Authz;
use stube_sdk::ctx::{ModuleCtx, ModuleCtxBuilder, ModuleMetrics};
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::TxSource;
use stube_sdk::sealer::Sealer;
use stube_sdk::{
    AccountId, BoxFuture, Capability, Contributions, CoreProblem, Cursors, HouseholdId, Manifest,
    Module, ModuleError, Principal, Problem, SharedMetrics,
};
use stube_testkit::documented::{Documented, Exchange};
use time::OffsetDateTime;
use tower::ServiceExt as _;
use uuid::Uuid;

use stube_blobs::api::BlobsApiHandle;
use stube_blobs::backend::Backend;
use stube_blobs::config::BlobsConfig;
use stube_blobs::store::{BlobStore, StoreSettings};

/// The bearer token the harness accepts.
const TOKEN: &str = "test-token";

/// A migrated database with the tables the routes touch.
async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            stube_gateway::migrations(),
            stube_blobs::migrations(),
        ],
    )
    .await
    .unwrap();
    test_db
}

/// The world one test works in.
struct World {
    test_db: TestDb,
    household: HouseholdId,
    owner: AccountId,
    member: AccountId,
    ctx: ModuleCtx,
    handle: BlobsApiHandle,
    _staging: tempfile::TempDir,
}

impl World {
    async fn new() -> Self {
        let test_db = migrated().await;
        let db = test_db.db().clone();
        let household = stube_db::households::Households::new(db.clone())
            .create("Home")
            .await
            .unwrap()
            .id;
        let owner = account(&db, "owner").await;
        let member = account(&db, "member").await;
        member_of(&db, household, owner, "owner").await;
        member_of(&db, household, member, "member").await;
        let staging = tempfile::tempdir().unwrap();
        let store = BlobStore::new(
            db.clone(),
            Backend::in_memory(staging.path().to_path_buf()),
            StoreSettings::from(&BlobsConfig::default()),
        );
        let handle = BlobsApiHandle::default();
        handle.set(store);
        let ctx = context(&db);
        Self {
            test_db,
            household,
            owner,
            member,
            ctx,
            handle,
            _staging: staging,
        }
    }

    /// The gateway app over the storage routes, accepting `principal`.
    fn app(&self, principal: Principal) -> axum::Router {
        let mut registry = stube_sdk::Registry::default();
        for capability in [
            Capability::Db,
            Capability::Authz,
            Capability::Blobs,
            Capability::Events,
        ] {
            registry.provide(capability);
        }
        registry
            .register_core(Box::new(Core(self.handle.clone())))
            .unwrap();
        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();
        let mut validators = stube_sdk::Validators::new();
        stube_gateway::register_validators(&mut validators);
        stube_authz::validator::AuthzTypeValidator::register(&mut validators).unwrap();
        let collected = stube_sdk::contributions::collect(&order, &validators).unwrap();
        let table = stube_gateway::RouteTable::build(&collected.contributions).unwrap();
        let verifiers = stube_gateway::Verifiers::builder()
            .token(Arc::new(FixedToken(principal)))
            .app_password(Arc::new(NoAppPasswords))
            .build()
            .unwrap();
        let binding =
            stube_gateway::HouseholdBinding::new(self.test_db.db().clone(), Arc::new(AllModules));
        let limits = stube_gateway::RateLimits::new(
            &stube_gateway::RateLimitConfig::default(),
            Arc::new(|_, _| Some(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST))),
        );
        let idempotency: Arc<dyn stube_sdk::Idempotency> = Arc::new(
            stube_gateway::PgIdempotency::new(self.test_db.db().clone(), sealer()).unwrap(),
        );
        let ctx = self.ctx.clone();
        table.router(
            &move |_| ctx.clone(),
            &verifiers,
            &binding,
            &limits,
            &idempotency,
        )
    }

    /// A principal of `account` in `household` with `role` and `scopes`.
    fn principal(&self, account: AccountId, role: Role, scopes: &[&str]) -> Principal {
        Principal::mint(
            PrincipalKind::User,
            Jti::new(Uuid::now_v7().to_string()),
            scopes.iter().copied().collect::<Scopes>(),
        )
        .with_account_id(account)
        .with_household_id(self.household)
        .with_membership_role(role)
        .with_auth_time(OffsetDateTime::now_utc())
    }

    /// An instance-admin principal without a household.
    fn instance_admin(&self, scopes: &[&str], auth_time: OffsetDateTime) -> Principal {
        Principal::mint(
            PrincipalKind::User,
            Jti::new(Uuid::now_v7().to_string()),
            scopes.iter().copied().collect::<Scopes>(),
        )
        .with_account_id(self.owner)
        .with_auth_time(auth_time)
    }

    /// A household transaction, for direct row changes.
    async fn tx(&self) -> stube_sdk::HouseholdTx {
        ModuleTxSource::new(self.test_db.db().clone(), "core")
            .unwrap()
            .begin(&stube_sdk::TxScope::for_job(self.household, "core.test"))
            .await
            .unwrap()
    }

    /// Gives `account` usage of `used` held and `reserved` reserved bytes.
    async fn usage(&self, account: AccountId, used: i64, reserved: i64) {
        let mut tx = self.tx().await;
        sqlx::query(
            "INSERT INTO core.storage_usage (household_id, account_id, used_bytes, reserved_bytes) \
             VALUES ($1, $2, $3, $4) ON CONFLICT (household_id, account_id) DO UPDATE SET \
               used_bytes = $3, reserved_bytes = $4",
        )
        .bind(self.household.uuid())
        .bind(account.uuid())
        .bind(used)
        .bind(reserved)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

async fn account(db: &Db, username: &str) -> AccountId {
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

async fn member_of(db: &Db, household: HouseholdId, account: AccountId, role: &str) {
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, $3, now())",
    )
    .bind(household)
    .bind(account)
    .bind(role)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// A context whose transactions and checks run on `db`.
fn context(db: &Db) -> ModuleCtx {
    let manifest = Manifest::new(stube_sdk::CORE_ID, "0.1.0")
        .contract("^1")
        .capabilities(&[Capability::Db, Capability::Authz]);
    let builtins = stube_authz::builtins::builtins();
    let schema = stube_authz::schema::compile(builtins.iter().map(|def| ("core", def))).unwrap();
    let authz: Arc<dyn Authz> = Arc::new(stube_authz::engine::Engine::new(Arc::new(schema)));
    let source: Arc<dyn TxSource> = Arc::new(ModuleTxSource::new(db.clone(), "core").unwrap());
    ModuleCtxBuilder::new(
        &manifest,
        Value::Null,
        ModuleMetrics::new("core", Arc::new(SharedMetrics::default())),
    )
    .sealer(sealer())
    .household_modules(Arc::new(AllModules))
    .cursors(Arc::new(NoCursors))
    .service::<dyn Authz>(Capability::Authz, authz)
    .tx_source(source)
    .build()
    .unwrap()
}

/// A sealer so idempotency records bind and refuse as in the server.
fn sealer() -> Arc<dyn Sealer> {
    let (ring, _) = KeyRing::generate(1).unwrap();
    Arc::new(PgSealer::new(ring))
}

/// The core pseudo-module with the blob routes and their event types.
struct Core(BlobsApiHandle);

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(stube_sdk::CORE_ID, "0.1.0")
            .contract("^1")
            .capabilities(&[
                Capability::Db,
                Capability::Authz,
                Capability::Blobs,
                Capability::Events,
            ])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        for def in stube_authz::builtins::builtins() {
            contributions.add(def);
        }
        stube_blobs::contribute(&self.0, 1 << 30)(contributions)
    }
}

/// Accepts the harness token and answers with the principal the caller chose.
struct FixedToken(Principal);

impl stube_sdk::TokenVerifier for FixedToken {
    fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        let principal = self.0.clone();
        Box::pin(async move {
            if bearer == TOKEN {
                Ok(principal)
            } else {
                Err(Problem::core(CoreProblem::Unauthenticated))
            }
        })
    }
}

/// Rejects every app password.
struct NoAppPasswords;

impl stube_sdk::AppPasswordVerifier for NoAppPasswords {
    fn verify<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Unauthenticated)) })
    }
}

/// Every module is on in every household.
struct AllModules;

impl stube_sdk::household_modules::HouseholdModules for AllModules {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        _: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async { Ok(true) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(async { Ok(BTreeSet::new()) })
    }
}

/// Cursors for routes that never page.
struct NoCursors;

impl Cursors for NoCursors {
    fn seal(&self, _: &Principal, _: &str, _: [u8; 32], _: &Value) -> Result<String, Problem> {
        Err(Problem::core(CoreProblem::Internal))
    }

    fn open(&self, _: &Principal, _: &str, _: [u8; 32], _: &str) -> Result<Value, Problem> {
        Err(Problem::core(CoreProblem::Validation))
    }
}

/// One request through `app`; its status and JSON body.
async fn call(
    app: axum::Router,
    method: Method,
    path: &str,
    key: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let sent = body.clone().unwrap_or_default();
    let mut request = Request::builder()
        .method(method.clone())
        .uri(path)
        .header(http::header::AUTHORIZATION, format!("Bearer {TOKEN}"));
    if let Some(key) = key {
        request = request.header("idempotency-key", key);
    }
    let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
    let request = request
        .header(http::header::CONTENT_TYPE, "application/json")
        .body(body)
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Documented::new(&stube_blobs::storage::routes(&BlobsApiHandle::default())).check(Exchange {
        method: &method,
        path: path.trim_start_matches("/api/v1"),
        request: &sent,
        status,
        headers: &headers,
        answer: &value,
    });
    (status, value)
}

/// The `updated_at` of an account quota row.
async fn updated_at(world: &World, account: AccountId) -> Option<OffsetDateTime> {
    let mut tx = world.tx().await;
    let at = sqlx::query_scalar(
        "SELECT updated_at FROM core.storage_quotas \
         WHERE household_id = $1 AND account_id = $2",
    )
    .bind(world.household.uuid())
    .bind(account.uuid())
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    at
}

#[tokio::test]
async fn usage_reports_household_totals_for_manager() {
    let world = World::new().await;
    world.usage(world.owner, 400, 100).await;
    let mut tx = world.tx().await;
    sqlx::query(
        "INSERT INTO core.storage_usage (household_id, account_id, used_bytes, reserved_bytes) \
         VALUES ($1, NULL, 9000, 500)",
    )
    .bind(world.household.uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let app = world.app(world.principal(world.owner, Role::Owner, &["core:read"]));

    let (status, body) = call(app, Method::GET, "/api/v1/storage/usage", None, None).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["account"],
        json!({ "used_bytes": 400, "reserved_bytes": 100, "limit_bytes": null })
    );
    assert_eq!(
        body["household"],
        json!({ "used_bytes": 9000, "reserved_bytes": 500, "limit_bytes": null })
    );
}

#[tokio::test]
async fn usage_hides_household_totals_without_manage() {
    let world = World::new().await;
    world.usage(world.member, 120, 0).await;
    let app = world.app(world.principal(world.member, Role::Member, &["core:read"]));

    let (status, body) = call(app, Method::GET, "/api/v1/storage/usage", None, None).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["account"],
        json!({ "used_bytes": 120, "reserved_bytes": 0, "limit_bytes": null })
    );
    assert_eq!(body["household"], Value::Null);
}

#[tokio::test]
async fn quotas_list_one_item_per_member_with_usage() {
    let world = World::new().await;
    world.usage(world.member, 2048, 64).await;
    let app = world.app(world.principal(world.owner, Role::Owner, &["core:read", "core:admin"]));

    let (status, body) = call(app, Method::GET, "/api/v1/storage/quotas", None, None).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{body}");
    let member = items
        .iter()
        .find(|item| item["account_id"] == world.member.to_string())
        .unwrap_or_else(|| panic!("the member is listed: {body}"));
    assert_eq!(member["used_bytes"], 2048);
    assert_eq!(member["reserved_bytes"], 64);
    assert_eq!(member["limit_bytes"], Value::Null);
}

#[tokio::test]
async fn member_cannot_set_own_account_quota_403() {
    let world = World::new().await;
    let app = world.app(world.principal(world.member, Role::Member, &["core:write"]));

    let (status, body) = call(
        app,
        Method::PUT,
        &format!("/api/v1/storage/quotas/accounts/{}", world.member),
        None,
        Some(json!({ "limit_bytes": 1024 })),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:forbidden");
    assert!(updated_at(&world, world.member).await.is_none());
}

#[tokio::test]
async fn member_with_admin_scope_but_without_manage_is_403() {
    let world = World::new().await;
    // The scope check passes; the household role still does not allow managing.
    let app = world.app(world.principal(world.member, Role::Member, &["core:write", "core:admin"]));

    let (status, body) = call(
        app,
        Method::PUT,
        &format!("/api/v1/storage/quotas/accounts/{}", world.member),
        None,
        Some(json!({ "limit_bytes": 1024 })),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:forbidden");
    assert!(updated_at(&world, world.member).await.is_none());
}

#[tokio::test]
async fn usage_without_read_scope_is_403() {
    let world = World::new().await;
    let app = world.app(world.principal(world.member, Role::Member, &["files:read"]));

    let (status, body) = call(app, Method::GET, "/api/v1/storage/usage", None, None).await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:forbidden");
}

#[tokio::test]
async fn quota_for_non_member_is_404() {
    let world = World::new().await;
    let stranger = account(world.test_db.db(), "stranger").await;
    let app = world.app(world.principal(world.owner, Role::Owner, &["core:write", "core:admin"]));

    let (status, body) = call(
        app,
        Method::PUT,
        &format!("/api/v1/storage/quotas/accounts/{stranger}"),
        None,
        Some(json!({ "limit_bytes": 1024 })),
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:not-found");
}

#[tokio::test]
async fn account_quota_put_and_delete_retried_with_same_idempotency_key_replay() {
    let world = World::new().await;
    let app = world.app(world.principal(world.owner, Role::Owner, &["core:write", "core:admin"]));
    let path = format!("/api/v1/storage/quotas/accounts/{}", world.member);

    let (status, body) = call(
        app.clone(),
        Method::PUT,
        &path,
        Some("\"quota-1\""),
        Some(json!({ "limit_bytes": 4096 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["limit_bytes"], 4096);
    let first = updated_at(&world, world.member).await.unwrap();

    // The retry replays the stored response instead of running the update again.
    let (status, body) = call(
        app.clone(),
        Method::PUT,
        &path,
        Some("\"quota-1\""),
        Some(json!({ "limit_bytes": 4096 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["limit_bytes"], 4096);
    assert_eq!(updated_at(&world, world.member).await, Some(first));

    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &path,
        Some("\"quota-2\""),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &path,
        Some("\"quota-2\""),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(updated_at(&world, world.member).await.is_none());
}

#[tokio::test]
async fn instance_admin_sets_household_quota() {
    let world = World::new().await;
    let app = world.app(world.instance_admin(&["instance:admin"], OffsetDateTime::now_utc()));
    let path = format!("/api/v1/admin/households/{}/quota", world.household);

    let (status, body) = call(
        app,
        Method::PUT,
        &path,
        None,
        Some(json!({ "limit_bytes": 107_374_182_400i64 })),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["limit_bytes"], 107_374_182_400i64);

    // The household's own manager now sees it on the usage document.
    let app = world.app(world.principal(world.owner, Role::Owner, &["core:read", "core:admin"]));
    let (status, body) = call(app, Method::GET, "/api/v1/storage/usage", None, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["household"]["limit_bytes"], 107_374_182_400i64);
}

#[tokio::test]
async fn household_quota_put_and_delete_retried_with_same_idempotency_key_replay() {
    let world = World::new().await;
    let app = world.app(world.instance_admin(&["instance:admin"], OffsetDateTime::now_utc()));
    let path = format!("/api/v1/admin/households/{}/quota", world.household);

    let (status, body) = call(
        app.clone(),
        Method::PUT,
        &path,
        Some("\"hh-quota-1\""),
        Some(json!({ "limit_bytes": 2048 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut tx = world.tx().await;
    let first: OffsetDateTime = sqlx::query_scalar(
        "SELECT updated_at FROM core.storage_quotas \
         WHERE household_id = $1 AND account_id IS NULL",
    )
    .bind(world.household.uuid())
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();

    let (status, body) = call(
        app.clone(),
        Method::PUT,
        &path,
        Some("\"hh-quota-1\""),
        Some(json!({ "limit_bytes": 2048 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut tx = world.tx().await;
    let again: OffsetDateTime = sqlx::query_scalar(
        "SELECT updated_at FROM core.storage_quotas \
         WHERE household_id = $1 AND account_id IS NULL",
    )
    .bind(world.household.uuid())
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(again, first);

    let (status, _) = call(
        app.clone(),
        Method::DELETE,
        &path,
        Some("\"hh-quota-2\""),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(app, Method::DELETE, &path, Some("\"hh-quota-2\""), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn admin_without_instance_admin_scope_is_403() {
    let world = World::new().await;
    let app = world.app(world.instance_admin(&["openid"], OffsetDateTime::now_utc()));
    let path = format!("/api/v1/admin/households/{}/quota", world.household);

    let (status, body) = call(
        app,
        Method::PUT,
        &path,
        None,
        Some(json!({ "limit_bytes": 1024 })),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:forbidden");
}

#[tokio::test]
async fn stale_instance_admin_is_step_up_required() {
    let world = World::new().await;
    let stale = OffsetDateTime::now_utc() - time::Duration::minutes(30);
    let app = world.app(world.instance_admin(&["instance:admin"], stale));
    let path = format!("/api/v1/admin/households/{}/quota", world.household);

    let (status, body) = call(
        app,
        Method::PUT,
        &path,
        None,
        Some(json!({ "limit_bytes": 1024 })),
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:step-up-required");
}

const GIB: u64 = 1 << 30;

/// The blob store as a module sees it for one household's people, on a disk with
/// `free` bytes.
struct Spaces {
    world: World,
    free: Arc<std::sync::atomic::AtomicU64>,
    blobs: stube_blobs::handle::ModuleBlobs,
    _staging: tempfile::TempDir,
}

impl Spaces {
    async fn new(free: u64) -> Self {
        let world = World::new().await;
        let staging = tempfile::tempdir().unwrap();
        let free = Arc::new(std::sync::atomic::AtomicU64::new(free));
        let store = BlobStore::new(
            world.test_db.db().clone(),
            Backend::in_memory(staging.path().to_path_buf()).with_free_space(Arc::clone(&free)),
            StoreSettings::from(&BlobsConfig::default()),
        );
        let builtins = stube_authz::builtins::builtins();
        let schema =
            stube_authz::schema::compile(builtins.iter().map(|def| ("core", def))).unwrap();
        let authz: Arc<dyn Authz> = Arc::new(stube_authz::engine::Engine::new(Arc::new(schema)));
        let blobs = store.for_module("files", authz);
        Self {
            world,
            free,
            blobs,
            _staging: staging,
        }
    }

    fn scope(&self, account: AccountId, role: Role) -> stube_sdk::TxScope {
        let principal = self.world.principal(account, role, &["core:write"]);
        stube_sdk::TxScope::from_principal(&principal).unwrap()
    }

    /// Used and available as `account` is told them.
    async fn told(&self, account: AccountId, role: Role) -> (u64, u64) {
        let scope = self.scope(account, role);
        let space = self.blobs.space(&scope).await.unwrap().unwrap();
        (space.used, space.available)
    }

    async fn put(&self, account: AccountId, role: Role, content: &'static [u8]) {
        let scope = self.scope(account, role);
        let body: stube_sdk::ByteStream = Box::pin(futures_util::stream::once(async move {
            Ok(bytes::Bytes::from_static(content))
        }));
        self.blobs.put(&scope, body, None, None).await.unwrap();
    }

    async fn quota(&self, account: Option<AccountId>, limit: i64) {
        let mut tx = self.world.tx().await;
        sqlx::query(
            "INSERT INTO core.storage_quotas (household_id, account_id, limit_bytes, updated_by) \
             VALUES ($1, $2, $3, gen_random_uuid())",
        )
        .bind(self.world.household.uuid())
        .bind(account.map(|a| a.uuid()))
        .bind(limit)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn a_member_is_told_nothing_that_depends_on_what_others_hold() {
    let spaces = Spaces::new(5 * GIB + 123).await;
    let (owner, member) = (spaces.world.owner, spaces.world.member);
    spaces.quota(None, 100).await;
    spaces.put(owner, Role::Owner, b"held by the owner").await;

    // The owner manages the household and sees what is left of its quota.
    assert_eq!(spaces.told(owner, Role::Owner).await, (17, 83));
    let start = spaces.told(member, Role::Member).await;
    assert_eq!(start, (0, 5 * GIB), "no household figure for a member");

    // The same figures change for bytes the household already has as for new ones.
    spaces.put(member, Role::Member, b"held by the owner").await;
    let duplicate = spaces.told(member, Role::Member).await;
    spaces.put(member, Role::Member, b"seventeen other b").await;
    let new = spaces.told(member, Role::Member).await;
    assert_eq!(
        (duplicate.0 - start.0, start.1 - duplicate.1),
        (new.0 - duplicate.0, duplicate.1 - new.1)
    );

    // Their own quota is theirs to see.
    spaces.quota(Some(member), 50).await;
    assert_eq!(spaces.told(member, Role::Member).await, (34, 16));
}

#[tokio::test]
async fn only_a_manager_is_told_the_free_disk_to_the_byte() {
    let spaces = Spaces::new(5 * GIB + 123).await;
    let (owner, member) = (spaces.world.owner, spaces.world.member);

    assert_eq!(spaces.told(owner, Role::Owner).await.1, 5 * GIB + 123);
    assert_eq!(spaces.told(member, Role::Member).await.1, 5 * GIB);

    spaces
        .free
        .store(GIB - 1, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(spaces.told(owner, Role::Owner).await.1, GIB - 1);
    assert_eq!(spaces.told(member, Role::Member).await.1, 0);
}

#[tokio::test]
async fn a_job_is_told_what_it_may_take_without_the_room_for_uploads() {
    let spaces = Spaces::new(25 * GIB).await;
    let owner = spaces.world.owner;
    let scope = stube_sdk::TxScope::for_job(spaces.world.household, "files.test");
    let told = async || {
        let space = spaces.blobs.space(&scope).await.unwrap().unwrap();
        (space.used, space.available)
    };
    spaces.put(owner, Role::Owner, b"0123456789").await;
    assert_eq!(told().await, (10, 15 * GIB));

    // The household's own quota counts in the same way.
    spaces.quota(None, 1000).await;
    assert_eq!(told().await, (10, 890));

    spaces
        .free
        .store(9 * GIB, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(told().await, (10, 0));
    assert_eq!(spaces.told(owner, Role::Owner).await, (10, 990));
}

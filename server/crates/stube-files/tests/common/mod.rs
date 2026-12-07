//! Helpers shared by the database tests: a migrated database, households, their
//! transactions and spaces. Each test binary declares it `pub mod common;`, so helpers one
//! binary leaves unused are not dead code.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use std::collections::BTreeSet;
use std::sync::Arc;

use stube_authz::engine::Engine;
use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::ctx::{ModuleCtx, ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::sealer::{DerivedKey, KeyOps, SealError, Sealer};
use stube_sdk::{
    AccountId, Authz, BoxFuture, Capability, HouseholdId, Manifest, Module, Principal, Problem,
};
use uuid::Uuid;

/// A database with the core's and Files' migrations applied.
pub async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            stube_gateway::migrations(),
            MigrationSource::module(stube_files::MODULE_ID, stube_files::MIGRATIONS),
        ],
    )
    .await
    .unwrap();
    test_db
}

/// A new household.
pub async fn household(db: &Db, name: &str) -> HouseholdId {
    Households::new(db.clone()).create(name).await.unwrap().id
}

/// A job transaction of `household`.
pub async fn begin(db: &Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), stube_files::MODULE_ID)
        .unwrap()
        .begin(&TxScope::for_job(household, "files.test"))
        .await
        .unwrap()
}

/// A space with its root folder; returns `(space, root)`.
pub async fn space(tx: &mut HouseholdTx) -> (Uuid, Uuid) {
    let (space, root) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query(
        "INSERT INTO m_files.spaces (household_id, id, kind, account_id, name, name_key, root_id) \
         VALUES (core.current_household(), $1, 'home', $2, '', '', $3)",
    )
    .bind(space)
    .bind(Uuid::now_v7())
    .bind(root)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, name, name_key, origin) \
         VALUES (core.current_household(), $1, 'folder', $2, 'root', 'root', 'managed')",
    )
    .bind(root)
    .bind(space)
    .execute(tx.conn())
    .await
    .unwrap();
    (space, root)
}

/// A managed folder `name` below `parent`.
pub async fn folder(tx: &mut HouseholdTx, space: Uuid, parent: Uuid, name: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin) VALUES (core.current_household(), $1, 'folder', $2, $3, $4, $5, 'managed')",
    )
    .bind(id)
    .bind(space)
    .bind(parent)
    .bind(name)
    .bind(stube_files::names::name_key(name))
    .execute(tx.conn())
    .await
    .unwrap();
    id
}

/// A user principal with a fresh account and a membership with `role` in `household`.
pub async fn member(db: &Db, household: HouseholdId, role: &str) -> Principal {
    let account = AccountId::new();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, 'Test', now())",
    )
    .bind(account.uuid())
    .bind(format!("u{}", account.uuid().simple()))
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, $3, now())",
    )
    .bind(household)
    .bind(account.uuid())
    .bind(role)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let scopes: Scopes = ["core:read", "core:write", "files:read", "files:write"]
        .into_iter()
        .collect();
    Principal::mint(PrincipalKind::User, Jti::new("test"), scopes)
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(match role {
            "owner" => Role::Owner,
            "admin" => Role::Admin,
            "guest" => Role::Guest,
            _ => Role::Member,
        })
}

/// The authorization engine over the core built-ins and the Files types.
#[must_use]
pub fn engine() -> Engine {
    let core = stube_authz::builtins::builtins();
    let files = stube_files::authz::types();
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|d| (stube_sdk::CORE_ID, d))
            .chain(files.iter().map(|d| ("files", d))),
    )
    .unwrap();
    Engine::new(Arc::new(schema))
}

/// A module context over `db`: the core engine with the Files types, a pass-through
/// sealer and cursors, and every module enabled.
#[must_use]
pub fn context(db: &Db) -> ModuleCtx {
    let manifest: Manifest = stube_files::Files.manifest();
    ModuleCtxBuilder::new(
        &manifest,
        serde_json::Value::Null,
        ModuleMetrics::new(stube_files::MODULE_ID, Arc::new(SharedMetrics::default())),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.clone(), stube_files::MODULE_ID).unwrap(),
    ))
    .service::<dyn Authz>(Capability::Authz, Arc::new(engine()))
    .sealer(Arc::new(PlainSealer))
    .household_modules(Arc::new(AllModules))
    .cursors(Arc::new(stube_gateway::SealedCursors::new(sealer())))
    .build()
    .unwrap()
}

/// Copies values instead of sealing them: the tests keep no secret.
struct PlainSealer;

impl KeyOps for PlainSealer {
    fn seal(&self, _: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, SealError> {
        Ok(plaintext.to_vec())
    }

    fn open(&self, _: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError> {
        Ok(sealed.to_vec())
    }

    fn mac(&self, data: &[u8]) -> Vec<u8> {
        data.to_vec()
    }

    fn verify_mac(&self, data: &[u8], tag: &[u8]) -> bool {
        data == tag
    }
}

impl Sealer for PlainSealer {
    fn seal(&self, _: &str, _: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, SealError> {
        Ok(plaintext.to_vec())
    }

    fn open(&self, _: &str, _: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError> {
        Ok(sealed.to_vec())
    }

    fn derive(&self, _: &str, _: &[u8]) -> DerivedKey {
        DerivedKey::new(Arc::new(PlainSealer))
    }
}

/// Every module is on in every household.
struct AllModules;

impl HouseholdModules for AllModules {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        _: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async { Ok(true) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(async { Ok(BTreeSet::from([stube_files::MODULE_ID.to_owned()])) })
    }
}

/// A real sealer over a freshly generated master key, so cursors and idempotency records
/// bind and refuse exactly as in the server.
#[must_use]
pub fn sealer() -> Arc<dyn Sealer> {
    let (ring, _) = stube_db::sealer::KeyRing::generate(1).unwrap();
    Arc::new(stube_db::sealer::PgSealer::new(ring))
}

/// An in-process app over the real gateway: the Files routes and pipeline with `token`
/// as the only accepted bearer.
pub fn app(db: &TestDb, ctx: ModuleCtx, principal: Principal, token: &str) -> axum::Router {
    let mut registry = stube_sdk::Registry::default();
    registry.provide(Capability::Db);
    registry.provide(Capability::Authz);
    registry.register_core(Box::new(Core)).unwrap();
    registry.register(Box::new(stube_files::Files)).unwrap();
    let order = registry
        .resolve(&stube_sdk::ModulesConfig::default())
        .unwrap();
    let mut validators = stube_sdk::Validators::new();
    stube_gateway::register_validators(&mut validators);
    stube_authz::validator::AuthzTypeValidator::register(&mut validators).unwrap();
    let collected = stube_sdk::contributions::collect(&order, &validators).unwrap();
    let table = stube_gateway::RouteTable::build(&collected.contributions).unwrap();
    let verifiers = stube_gateway::Verifiers::builder()
        .token(Arc::new(FixedToken(token.to_owned(), principal)))
        .app_password(Arc::new(NoAppPasswords))
        .build()
        .unwrap();
    let binding = stube_gateway::HouseholdBinding::new(db.db().clone(), Arc::new(AllModules));
    let limits = stube_gateway::RateLimits::new(
        &stube_gateway::RateLimitConfig::default(),
        Arc::new(|_, _| Some(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST))),
    );
    let idempotency: Arc<dyn stube_sdk::Idempotency> = Arc::new(
        stube_gateway::PgIdempotency::new(db.db().clone(), Arc::new(PlainSealer)).unwrap(),
    );
    table.router(
        &move |_| ctx.clone(),
        &verifiers,
        &binding,
        &limits,
        &idempotency,
    )
}

/// The core pseudo-module the gateway needs in the registry.
struct Core;

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(stube_sdk::CORE_ID, "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db, Capability::Authz])
    }

    fn contribute(
        &self,
        contributions: &mut stube_sdk::Contributions,
    ) -> Result<(), stube_sdk::ModuleError> {
        for def in stube_authz::builtins::builtins() {
            contributions.add(def);
        }
        Ok(())
    }
}

/// Accepts one bearer token and answers with the principal the caller set.
struct FixedToken(String, Principal);

impl stube_sdk::TokenVerifier for FixedToken {
    fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        let accepted = bearer == self.0;
        let principal = self.1.clone();
        Box::pin(async move {
            if accepted {
                Ok(principal)
            } else {
                Err(Problem::core(stube_sdk::CoreProblem::Unauthenticated))
            }
        })
    }
}

/// Rejects every app password.
struct NoAppPasswords;

impl stube_sdk::AppPasswordVerifier for NoAppPasswords {
    fn verify<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async { Err(Problem::core(stube_sdk::CoreProblem::Unauthenticated)) })
    }
}

/// One request through `app`: its status and JSON body (the raw text when it is not
/// JSON).
pub async fn call(
    app: axum::Router,
    method: http::Method,
    path: &str,
    token: &str,
    key: Option<&str>,
    body: Option<&str>,
) -> (http::StatusCode, serde_json::Value) {
    let (status, _, value) = call_with(app, method, path, token, key, &[], body).await;
    (status, value)
}

/// [`call`] with extra headers, returning the response headers too.
pub async fn call_with(
    app: axum::Router,
    method: http::Method,
    path: &str,
    token: &str,
    key: Option<&str>,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> (http::StatusCode, http::HeaderMap, serde_json::Value) {
    use tower::ServiceExt as _;

    let mut request = http::Request::builder()
        .method(method)
        .uri(path)
        .header(http::header::AUTHORIZATION, format!("Bearer {token}"));
    if let Some(key) = key {
        request = request.header("idempotency-key", key);
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let body = body.map_or_else(axum::body::Body::empty, |b| {
        axum::body::Body::from(b.to_owned())
    });
    let request = request
        .header(http::header::CONTENT_TYPE, "application/json")
        .body(body)
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let value = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| serde_json::Value::String(String::from_utf8_lossy(&bytes).into()))
    };
    (status, headers, value)
}

/// A managed file `name` below `parent`; its blob hash is 32 zero bytes.
pub async fn file(tx: &mut HouseholdTx, space: Uuid, parent: Uuid, name: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, blob_hash, size) VALUES (core.current_household(), $1, 'file', $2, $3, $4, $5, \
         'managed', $6, 1)",
    )
    .bind(id)
    .bind(space)
    .bind(parent)
    .bind(name)
    .bind(stube_files::names::name_key(name))
    .bind([0_u8; 32].to_vec())
    .execute(tx.conn())
    .await
    .unwrap();
    id
}

/// A folder `name` below `parent`, with the `parent` tuple `actor` writes on create.
pub async fn linked_folder(
    tx: &mut HouseholdTx,
    actor: &Principal,
    space: Uuid,
    parent: Uuid,
    name: &str,
) -> Uuid {
    let id = folder(tx, space, parent, name).await;
    engine()
        .write(
            tx,
            actor,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/folder", id),
                "parent",
                SubjectRef::new("files/folder", parent),
            ))],
            &[],
        )
        .await
        .unwrap();
    id
}

/// A file `name` below `parent`, with the `parent` tuple `actor` writes on create.
pub async fn linked_file(
    tx: &mut HouseholdTx,
    actor: &Principal,
    space: Uuid,
    parent: Uuid,
    name: &str,
) -> Uuid {
    let id = file(tx, space, parent, name).await;
    engine()
        .write(
            tx,
            actor,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/file", id),
                "parent",
                SubjectRef::new("files/folder", parent),
            ))],
            &[],
        )
        .await
        .unwrap();
    id
}

/// The caller's home space id and root, creating the home on first use.
pub async fn home(ctx: &ModuleCtx, principal: &Principal) -> (Uuid, Uuid) {
    let spaces = stube_files::spaces::list(ctx, principal).await.unwrap();
    let home = spaces
        .into_iter()
        .find(|space| space.kind == stube_files::spaces::SpaceKind::Home)
        .unwrap();
    (
        home.id,
        Uuid::parse_str(home.root.rsplit(':').next().unwrap()).unwrap(),
    )
}

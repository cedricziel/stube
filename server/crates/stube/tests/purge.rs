//! Removing one household's data of a module (core-foundation group 18, design D14).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::{Method, Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_jobs::KindRegistry;
use stube_jobs::config::JobsConfig;
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_jobs::runtime::{Role as ProcessRole, Runtime};
use stube_jobs::subscriptions::Subscriptions;
use stube_sdk::contributions::collect;
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::db::sqlx;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::route::RouteSpec;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::{
    AccountId, AppPasswordVerifier, Authz, BoxFuture, CORE_ID, Capability, Contributions,
    CoreProblem, HouseholdId, HouseholdPrincipal, Jti, Manifest, Migration, Module, ModuleCtx,
    ModuleError, ModulesConfig, Principal, PrincipalKind, Problem, PurgeHook, Registry, Role,
    TokenVerifier, Validators,
};
use stube_testkit::fakes::{AllModulesOn, NoCursors, NoSealer};
use tokio::sync::Notify;
use tower::ServiceExt as _;
use uuid::Uuid;

/// The schema of the test module `notes`: a table referencing another and itself, one
/// without row-level security, one without a household and one a delete trigger fills.
const NOTES_MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "notes",
    sql: "
CREATE TABLE notebooks (
  household_id uuid NOT NULL, id uuid NOT NULL,
  PRIMARY KEY (household_id, id));
SELECT core.enable_tenant_isolation('notebooks');
CREATE TABLE notes (
  household_id uuid NOT NULL, id uuid NOT NULL, notebook_id uuid NOT NULL, parent_id uuid,
  PRIMARY KEY (household_id, id),
  FOREIGN KEY (household_id, notebook_id) REFERENCES notebooks (household_id, id),
  FOREIGN KEY (household_id, parent_id) REFERENCES notes (household_id, id));
SELECT core.enable_tenant_isolation('notes');
CREATE TABLE tags (household_id uuid NOT NULL, name text NOT NULL);
CREATE TABLE labels (name text NOT NULL);
CREATE TABLE gone_notes (household_id uuid NOT NULL, id uuid NOT NULL);
SELECT core.enable_tenant_isolation('gone_notes');
CREATE FUNCTION log_gone_notes() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO m_notes.gone_notes SELECT household_id, id FROM old_rows;
  RETURN NULL;
END $$;
CREATE TRIGGER notes_gone AFTER DELETE ON notes
  REFERENCING OLD TABLE AS old_rows FOR EACH STATEMENT
  EXECUTE FUNCTION log_gone_notes();
",
}];

/// Every household table of `notes`.
const NOTES_TABLES: [&str; 4] = ["gone_notes", "notebooks", "notes", "tags"];

fn notes_source(db: &stube_db::Db) -> ModuleTxSource {
    ModuleTxSource::new(db.clone(), "notes").unwrap()
}

async fn begin(db: &stube_db::Db, household: HouseholdId) -> HouseholdTx {
    notes_source(db)
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap()
}

/// A migrated database with the households A and B, each with notes.
async fn households() -> (TestDb, HouseholdId, HouseholdId) {
    // The server's requests and the worker's loops run side by side.
    let test_db = TestDb::with_max_connections(12).await.unwrap();
    let db = test_db.db().clone();
    migrate(
        &db,
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            stube_gateway::migrations(),
            stube_jobs::migrations(),
            stube_search::migrations(),
            stube_notify::migrations(),
            MigrationSource::module("notes", NOTES_MIGRATIONS),
        ],
    )
    .await
    .unwrap();
    let households = Households::new(db.clone());
    let a = households.create("A").await.unwrap().id;
    let b = households.create("B").await.unwrap().id;
    add_notes(&db, a).await;
    add_notes(&db, b).await;
    (test_db, a, b)
}

/// One notebook, a note with a child note, and a tag.
async fn add_notes(db: &stube_db::Db, household: HouseholdId) {
    let mut tx = begin(db, household).await;
    let (notebook, parent, child) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO notebooks (household_id, id) VALUES ($1, $2)")
        .bind(household)
        .bind(notebook)
        .execute(tx.conn())
        .await
        .unwrap();
    for (id, parent) in [(parent, None), (child, Some(parent))] {
        sqlx::query(
            "INSERT INTO notes (household_id, id, notebook_id, parent_id) VALUES ($1, $2, $3, $4)",
        )
        .bind(household)
        .bind(id)
        .bind(notebook)
        .bind(parent)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    sqlx::query("INSERT INTO tags (household_id, name) VALUES ($1, 'home')")
        .bind(household)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// The household's rows in each of [`NOTES_TABLES`].
async fn rows(db: &stube_db::Db, household: HouseholdId) -> [i64; 4] {
    let mut tx = begin(db, household).await;
    let mut counts = [0; 4];
    for (count, table) in counts.iter_mut().zip(NOTES_TABLES) {
        *count = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE household_id = $1"
        )))
        .bind(household)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    }
    tx.rollback().await.unwrap();
    counts
}

/// What [`add_notes`] leaves behind.
const UNTOUCHED: [i64; 4] = [0, 1, 2, 1];
const EMPTY: [i64; 4] = [0; 4];

async fn add_settings(
    db: &stube_db::Db,
    household: HouseholdId,
    module: &str,
    account: Option<AccountId>,
) {
    let mut tx = begin(db, household).await;
    sqlx::query(
        "INSERT INTO core.settings (household_id, module_id, account_id, value) \
         VALUES ($1, $2, $3, '{}')",
    )
    .bind(household)
    .bind(module)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// The household's settings rows as `(module, is account scoped)`.
async fn settings(db: &stube_db::Db, household: HouseholdId) -> Vec<(String, bool)> {
    let mut tx = begin(db, household).await;
    let rows = sqlx::query_as(
        "SELECT module_id, account_id IS NOT NULL FROM core.settings \
         WHERE household_id = $1 ORDER BY 1, 2",
    )
    .bind(household)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows
}

async fn purge(
    db: &stube_db::Db,
    household: HouseholdId,
    hook: Option<(&dyn PurgeHook, &ModuleCtx)>,
) {
    let mut tx = begin(db, household).await;
    stube::module_purge::purge_data(&mut tx, "notes", hook)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn default_purge_removes_only_that_households_rows() {
    let (test_db, a, b) = households().await;
    let db = test_db.db().clone();
    let mut tx = begin(&db, a).await;
    sqlx::query("INSERT INTO labels (name) VALUES ('shared')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    purge(&db, a, None).await;

    assert_eq!(rows(&db, a).await, EMPTY);
    assert_eq!(rows(&db, b).await, UNTOUCHED);
    let mut tx = begin(&db, a).await;
    let labels: i64 = sqlx::query_scalar("SELECT count(*) FROM labels")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(
        labels, 1,
        "a table without households is not household data"
    );
}

#[tokio::test]
async fn purge_deletes_module_settings_of_the_household() {
    let (test_db, a, b) = households().await;
    let db = test_db.db().clone();
    add_settings(&db, a, "notes", None).await;
    add_settings(&db, a, "notes", Some(AccountId::new())).await;
    add_settings(&db, a, "tasks", None).await;
    add_settings(&db, b, "notes", None).await;

    purge(&db, a, None).await;

    assert_eq!(settings(&db, a).await, [("tasks".to_owned(), false)]);
    assert_eq!(settings(&db, b).await, [("notes".to_owned(), false)]);
}

#[tokio::test]
async fn purge_deletes_the_modules_search_rows() {
    let (test_db, a, b) = households().await;
    let db = test_db.db().clone();
    for household in [a, b] {
        let mut tx = begin(&db, household).await;
        sqlx::query(
            "INSERT INTO core.search_pending (household_id, object_id, kind, revision, op) \
             VALUES ($1, $2, 'notes/note', 1, 'upsert')",
        )
        .bind(household)
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    purge(&db, a, None).await;

    for (household, left) in [(a, 0), (b, 1)] {
        let mut tx = begin(&db, household).await;
        let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM core.search_pending")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(queued, left);
    }
}

/// A module whose delete trigger writes every deleted row back.
const STICKY_MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "sticky",
    sql: "
CREATE TABLE pins (household_id uuid NOT NULL, name text NOT NULL);
SELECT core.enable_tenant_isolation('pins');
CREATE FUNCTION pin_again() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO m_sticky.pins VALUES (OLD.household_id, OLD.name);
  RETURN NULL;
END $$;
CREATE TRIGGER pins_stay AFTER DELETE ON pins FOR EACH ROW EXECUTE FUNCTION pin_again();
",
}];

/// [`STICKY_MIGRATIONS`] with a trigger that runs only when the transaction commits.
const LATE_STICKY_MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "late_sticky",
    sql: "
CREATE TABLE pins (household_id uuid NOT NULL, name text NOT NULL);
SELECT core.enable_tenant_isolation('pins');
CREATE FUNCTION pin_again() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO m_sticky.pins VALUES (OLD.household_id, OLD.name);
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER pins_stay AFTER DELETE ON pins DEFERRABLE INITIALLY DEFERRED
  FOR EACH ROW EXECUTE FUNCTION pin_again();
",
}];

#[tokio::test]
async fn default_purge_fails_when_a_row_survives() {
    purge_of_a_sticky_row_fails(STICKY_MIGRATIONS).await;
}

#[tokio::test]
async fn default_purge_fails_when_a_deferred_trigger_brings_a_row_back() {
    purge_of_a_sticky_row_fails(LATE_STICKY_MIGRATIONS).await;
}

/// One pin of a household in the module `sticky` that `migrations` creates.
async fn one_pin(migrations: &'static [Migration]) -> (TestDb, ModuleTxSource, TxScope) {
    let (test_db, a, _) = households().await;
    let db = test_db.db().clone();
    migrate(&db, &[MigrationSource::module("sticky", migrations)])
        .await
        .unwrap();
    let source = ModuleTxSource::new(db.clone(), "sticky").unwrap();
    let scope = TxScope::for_job(a, "test");
    let mut tx = source.begin(&scope).await.unwrap();
    sqlx::query("INSERT INTO pins (household_id, name) VALUES ($1, 'keys')")
        .bind(a)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    (test_db, source, scope)
}

/// A module that logs deleted pins, from a trigger that runs only when the transaction
/// commits.
const LATE_LOG_MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "late_log",
    sql: "
CREATE TABLE gone_pins (household_id uuid NOT NULL, name text NOT NULL);
CREATE TABLE pins (household_id uuid NOT NULL, name text NOT NULL);
SELECT core.enable_tenant_isolation('gone_pins');
SELECT core.enable_tenant_isolation('pins');
CREATE FUNCTION log_gone_pin() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO m_sticky.gone_pins VALUES (OLD.household_id, OLD.name);
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER pins_gone AFTER DELETE ON pins DEFERRABLE INITIALLY DEFERRED
  FOR EACH ROW EXECUTE FUNCTION log_gone_pin();
",
}];

#[tokio::test]
async fn default_purge_removes_what_a_deferred_trigger_writes() {
    let (_test_db, source, scope) = one_pin(LATE_LOG_MIGRATIONS).await;
    let mut tx = source.begin(&scope).await.unwrap();

    stube::module_purge::purge_data(&mut tx, "sticky", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = source.begin(&scope).await.unwrap();
    let left: i64 =
        sqlx::query_scalar("SELECT (SELECT count(*) FROM pins) + (SELECT count(*) FROM gone_pins)")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert_eq!(left, 0);
}

async fn purge_of_a_sticky_row_fails(migrations: &'static [Migration]) {
    let (_test_db, source, scope) = one_pin(migrations).await;
    let mut tx = source.begin(&scope).await.unwrap();

    let result = stube::module_purge::purge_data(&mut tx, "sticky", None).await;

    assert!(result.is_err(), "a purge that leaves rows must fail");
    tx.rollback().await.unwrap();
}

/// A hook that removes the tags only and records whose purge it ran.
#[derive(Default)]
struct TagsOnly(Mutex<Vec<HouseholdId>>);

impl PurgeHook for TagsOnly {
    fn purge<'a>(
        &'a self,
        _: &'a ModuleCtx,
        tx: &'a mut HouseholdTx,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            let household = tx.household();
            self.0.lock().unwrap().push(household);
            sqlx::query("DELETE FROM tags WHERE household_id = $1")
                .bind(household)
                .execute(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))?;
            Ok(())
        })
    }
}

#[tokio::test]
async fn custom_hook_is_called_instead_of_default() {
    let (test_db, a, _) = households().await;
    let db = test_db.db().clone();
    add_settings(&db, a, "notes", None).await;
    let manifest = Manifest::new("notes", "1.0.0")
        .contract("^1")
        .capabilities(&[Capability::Db]);
    let ctx = ModuleCtxBuilder::new(
        &manifest,
        Value::Null,
        ModuleMetrics::new("notes", Arc::new(SharedMetrics::default())),
    )
    .tx_source(Arc::new(notes_source(&db)))
    .sealer(Arc::new(NoSealer))
    .household_modules(Arc::new(AllModulesOn))
    .cursors(Arc::new(NoCursors))
    .build()
    .unwrap();
    let hook = TagsOnly::default();

    purge(&db, a, Some((&hook, &ctx))).await;

    assert_eq!(*hook.0.lock().unwrap(), [a]);
    assert_eq!(rows(&db, a).await, [0, 1, 2, 0]);
    assert_eq!(settings(&db, a).await, []);
}

/// The module `notes`, on for households that made no choice.
#[derive(Default)]
struct Notes(Arc<Hold>);

/// Where the write route of one server stops, between its insert and its commit.
#[derive(Default)]
struct Hold {
    entered: Notify,
    release: Notify,
    /// How many writes reached the module.
    writes: AtomicUsize,
}

/// `POST /tags`: the tag `held` waits for [`Hold::release`] before it commits.
async fn add_tag(
    hold: Arc<Hold>,
    ctx: ModuleCtx,
    principal: HouseholdPrincipal,
    name: String,
) -> Result<StatusCode, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(&principal)?).await?;
    sqlx::query("INSERT INTO tags (household_id, name) VALUES ($1, $2)")
        .bind(tx.household())
        .bind(&name)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    hold.writes.fetch_add(1, Ordering::SeqCst);
    if name.contains("held") {
        hold.entered.notify_one();
        hold.release.notified().await;
    }
    tx.commit().await?;
    Ok(StatusCode::CREATED)
}

/// `GET /tags`: the tags served to the household.
async fn list_tags(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
) -> Result<Json<Vec<String>>, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(&principal)?).await?;
    let tags = sqlx::query_scalar("SELECT name FROM tags WHERE household_id = $1 ORDER BY name")
        .bind(tx.household())
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(Json(tags))
}

impl Module for Notes {
    fn manifest(&self) -> Manifest {
        Manifest::new("notes", "1.0.0")
            .contract("^1")
            .default_enabled(true)
            .capabilities(&[Capability::Db])
    }

    fn migrations(&self) -> &'static [Migration] {
        NOTES_MIGRATIONS
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        let hold = Arc::clone(&self.0);
        contributions.add(RouteSpec::new(
            1,
            Method::POST,
            "/tags",
            post(
                move |State(ctx): State<ModuleCtx>, principal: HouseholdPrincipal, name: String| {
                    add_tag(Arc::clone(&hold), ctx, principal, name)
                },
            ),
            OperationBuilder::new().operation_id(Some("addTag")).build(),
        ));
        contributions.add(RouteSpec::new(
            1,
            Method::GET,
            "/tags",
            get(list_tags),
            OperationBuilder::new()
                .operation_id(Some("listTags"))
                .build(),
        ));
        Ok(())
    }
}

/// The core: authorization built-ins, household modules, purge and job administration.
struct Core(
    stube::household_modules::ApiHandle,
    stube::module_purge::ApiHandle,
    stube::household_jobs::InstanceApiHandle,
);

impl Module for Core {
    fn manifest(&self) -> Manifest {
        core_manifest()
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        stube_authz::builtins::contribute(contributions)?;
        stube::household_modules::contribute(&self.0)(contributions)?;
        stube::module_purge::contribute(&self.1)(contributions)?;
        stube::household_jobs::contribute(contributions, &self.2)
    }
}

fn core_manifest() -> Manifest {
    Manifest::new(CORE_ID, "0.1.0")
        .contract("^1")
        .capabilities(&[Capability::Db, Capability::Authz, Capability::Events])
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

/// A server over one database: its routes and the job kinds its worker runs.
struct Server {
    api: Router,
    /// This server's own, cached, view of the households' choices.
    modules: Arc<dyn stube_sdk::household_modules::HouseholdModules>,
    hold: Arc<Hold>,
    kinds: Arc<KindRegistry>,
}

/// Households A and B with notes; in A, Alice owns, Carol administers and Bob is a
/// member.
struct Fixture {
    tokens: Tokens,
    _test_db: TestDb,
    db: stube_db::Db,
    server: Server,
    a: HouseholdId,
    b: HouseholdId,
}

fn member(
    name: &str,
    account: AccountId,
    household: HouseholdId,
    role: Role,
    administers: bool,
) -> Principal {
    let admin = administers.then_some("core:admin");
    Principal::mint(
        PrincipalKind::User,
        Jti::new(name),
        ["core:read", "core:write", "notes:read", "notes:write"]
            .into_iter()
            .chain(admin)
            .collect(),
    )
    .with_account_id(account)
    .with_household_id(household)
    .with_membership_role(role)
}

async fn fixture() -> Fixture {
    fixture_with(true).await
}

async fn fixture_with(instance_enabled: bool) -> Fixture {
    fixture_setup(Setup {
        instance_enabled,
        ..Setup::default()
    })
    .await
}

/// How a server configures `notes`.
struct Setup {
    instance_enabled: bool,
    default_enabled: bool,
    /// Its purge hook cannot run.
    hook_out_of_reach: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            instance_enabled: true,
            default_enabled: true,
            hook_out_of_reach: false,
        }
    }
}

async fn fixture_setup(setup: Setup) -> Fixture {
    let (test_db, a, b) = households().await;
    let db = test_db.db().clone();
    let mut tokens = Tokens::default();
    for (name, role, db_role) in [
        ("alice", Role::Owner, "owner"),
        ("carol", Role::Admin, "admin"),
        ("bob", Role::Member, "member"),
    ] {
        let account = AccountId::new();
        let mut tx = db.instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', $2, $2, now())",
        )
        .bind(account)
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, $3, now())",
        )
        .bind(a)
        .bind(account)
        .bind(db_role)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        tokens
            .0
            .insert(name, member(name, account, a, role, role != Role::Member));
        if role == Role::Owner {
            tokens.0.insert(
                "alice-without-admin",
                member("alice-without-admin", account, a, role, false),
            );
        }
    }
    tokens.0.insert(
        "instance-admin",
        Principal::mint(
            PrincipalKind::User,
            Jti::new("instance-admin"),
            ["core:read", "instance:admin"].into_iter().collect(),
        )
        .with_account_id(AccountId::new())
        .with_auth_time(time::OffsetDateTime::now_utc()),
    );
    let server = server(&db, tokens.clone(), &setup);
    Fixture {
        _test_db: test_db,
        db,
        server,
        tokens,
        a,
        b,
    }
}

/// The gateway over the core's routes, with `notes` enabled on the instance or not.
#[expect(
    clippy::too_many_lines,
    reason = "the whole server is built in one place"
)]
fn server(db: &stube_db::Db, tokens: Tokens, setup: &Setup) -> Server {
    let instance_enabled = setup.instance_enabled;
    let db = db.clone();
    let modules_handle = stube::household_modules::ApiHandle::default();
    let purge_handle = stube::module_purge::ApiHandle::default();
    let jobs_handle = stube::household_jobs::InstanceApiHandle::default();
    jobs_handle.set(db.clone());
    jobs_handle.show_kinds(["core.module-purge"]);
    let mut registry = Registry::default();
    registry.provide(Capability::Db);
    registry.provide(Capability::Authz);
    registry.provide(Capability::Events);
    registry
        .register_core(Box::new(Core(
            modules_handle.clone(),
            purge_handle.clone(),
            jobs_handle,
        )))
        .unwrap();
    let hold = Arc::new(Hold::default());
    registry
        .register(Box::new(Notes(Arc::clone(&hold))))
        .unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    stube_authz::AuthzTypeValidator::register(&mut validators).unwrap();
    let collected = collect(&order, &validators).unwrap();
    let schema = Arc::new(stube_authz::validator::compile(&collected.contributions).unwrap());
    let contributions = Arc::new(collected.contributions);
    let authz: Arc<dyn Authz> = Arc::new(stube_authz::engine::Engine::new(schema));
    let (keys, _) = KeyRing::generate(1).unwrap();
    let sealer: Arc<dyn stube_sdk::sealer::Sealer> = Arc::new(PgSealer::new(keys));
    let store = Arc::new(stube_db::household_modules::HouseholdModulesStore::new(
        db.clone(),
        stube::household_modules::availability(registry.manifests(), |id| {
            id != "notes" || instance_enabled
        })
        .map(|mut module| {
            module.default_enabled &= setup.default_enabled;
            module
        }),
    ));
    let modules: Arc<dyn stube_sdk::household_modules::HouseholdModules> = store.clone();
    let events: Arc<dyn stube_sdk::Events> = Arc::new(ModuleEvents::new(
        CORE_ID,
        Arc::new(EventTypes::from_contributions(&contributions)),
    ));
    modules_handle.set(stube::household_modules::Api::new(
        Arc::clone(&store),
        vec![stube::household_modules::ModuleEntry::new(
            &Notes::default().manifest(),
            None,
            instance_enabled,
        )],
        Arc::clone(&events),
    ));
    let kinds = Arc::new(KindRegistry::from_contributions(&contributions, |_| true));
    purge_handle.set(stube::module_purge::Api::new(
        db.clone(),
        store,
        Arc::new(stube_jobs::ModuleJobs::new(CORE_ID, Arc::clone(&kinds))),
        Arc::clone(&events),
        Arc::clone(&contributions),
        stube::exports::Contexts::default(),
        setup
            .hook_out_of_reach
            .then_some("notes")
            .into_iter()
            .collect(),
    ));
    let context = {
        let (db, authz, sealer, modules) = (
            db.clone(),
            Arc::clone(&authz),
            Arc::clone(&sealer),
            Arc::clone(&modules),
        );
        move || {
            ModuleCtxBuilder::new(
                &core_manifest(),
                Value::Null,
                ModuleMetrics::new(CORE_ID, Arc::new(SharedMetrics::default())),
            )
            .tx_source(Arc::new(ModuleTxSource::core(db.clone())))
            .service::<dyn Authz>(Capability::Authz, Arc::clone(&authz))
            .service::<dyn stube_sdk::Events>(Capability::Events, Arc::clone(&events))
            .sealer(Arc::clone(&sealer))
            .household_modules(Arc::clone(&modules))
            .cursors(Arc::new(stube_gateway::SealedCursors::new(Arc::clone(
                &sealer,
            ))))
            .build()
            .unwrap()
        }
    };
    let verifiers = stube_gateway::Verifiers::builder()
        .token(Arc::new(tokens))
        .app_password(Arc::new(NoPasswords))
        .build()
        .unwrap();
    let idempotency: Arc<dyn stube_sdk::Idempotency> =
        Arc::new(stube_gateway::PgIdempotency::new(db.clone(), Arc::clone(&sealer)).unwrap());
    // The concurrency test polls far past the default limits.
    let ample = stube_gateway::Quota::new(NonZeroU32::MAX, NonZeroU32::MAX);
    let mut limits = stube_gateway::RateLimitConfig::default();
    (limits.ip, limits.client, limits.account) = (ample, ample, ample);
    let cached = Arc::clone(&modules);
    let module_context = {
        let (db, sealer, modules) = (db.clone(), Arc::clone(&sealer), Arc::clone(&modules));
        move || {
            ModuleCtxBuilder::new(
                &Notes::default().manifest(),
                Value::Null,
                ModuleMetrics::new("notes", Arc::new(SharedMetrics::default())),
            )
            .tx_source(Arc::new(notes_source(&db)))
            .sealer(Arc::clone(&sealer))
            .household_modules(Arc::clone(&modules))
            .cursors(Arc::new(stube_gateway::SealedCursors::new(Arc::clone(
                &sealer,
            ))))
            .build()
            .unwrap()
        }
    };
    let api = stube_gateway::with_error_rendering(
        stube_gateway::RouteTable::build(&contributions)
            .unwrap()
            .router(
                &move |module| {
                    if module == "notes" {
                        module_context()
                    } else {
                        context()
                    }
                },
                &verifiers,
                &stube_gateway::HouseholdBinding::new(db, modules),
                &stube_gateway::RateLimits::new(
                    &limits,
                    Arc::new(|_, _| Some(std::net::Ipv4Addr::LOCALHOST.into())),
                ),
                &idempotency,
            ),
    );
    Server {
        api,
        kinds,
        modules: cached,
        hold,
    }
}

struct Answer {
    status: StatusCode,
    body: String,
}

impl Answer {
    fn field(&self, name: &str) -> String {
        let value: Value = serde_json::from_str(&self.body).unwrap();
        value[name].as_str().unwrap_or_default().to_owned()
    }
}

async fn send(
    server: &Server,
    method: Method,
    path: &str,
    token: &str,
    key: Option<&str>,
    body: Option<Value>,
) -> Answer {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {token}"));
    if let Some(key) = key {
        request = request.header("idempotency-key", key);
    }
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
    let response = server
        .api
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    Answer {
        status,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

const DATA: &str = "/api/v1/household/modules/notes/data";

async fn delete_data(server: &Server, token: &str, key: Option<&str>) -> Answer {
    send(server, Method::DELETE, DATA, token, key, None).await
}

async fn set_enabled(server: &Server, token: &str, enabled: bool) -> Answer {
    send(
        server,
        Method::PUT,
        "/api/v1/household/modules/notes",
        token,
        None,
        Some(json!({ "enabled": enabled })),
    )
    .await
}

/// Turns `notes` off for A, as its owner does before a purge.
async fn turn_off(fx: &Fixture) {
    let answer = set_enabled(&fx.server, "alice", false).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
}

/// `(id, state)` of every purge job.
async fn purge_jobs(db: &stube_db::Db) -> Vec<(Uuid, String)> {
    let mut tx = db.instance_tx().await.unwrap();
    let rows = sqlx::query_as(
        "SELECT id, state::text FROM core.jobs WHERE kind = 'core.module-purge' ORDER BY id",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

/// Runs `server`'s worker until no purge job is left to run.
async fn run_jobs(db: &stube_db::Db, server: &Server) {
    work_until(db, server, async || {
        !purge_jobs(db)
            .await
            .iter()
            .any(|(_, state)| ["scheduled", "pending", "running"].contains(&state.as_str()))
    })
    .await;
}

/// Runs `server`'s worker until the purge job waits for a running job.
async fn run_until_waiting(db: &stube_db::Db, server: &Server) {
    work_until(db, server, async || {
        let mut tx = db.instance_tx().await.unwrap();
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.jobs WHERE kind = 'core.module-purge' \
             AND state = 'scheduled' AND error_code = 'jobs-running')",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        waiting
    })
    .await;
}

/// Runs `server`'s worker until `done` holds, for up to 30 s.
async fn work_until(db: &stube_db::Db, server: &Server, mut done: impl AsyncFnMut() -> bool) {
    let runtime = Runtime::start(
        db.clone(),
        &server.kinds,
        Arc::new(Subscriptions::new()),
        &SharedMetrics::default(),
        &JobsConfig::default(),
        &ProcessRole::Worker {
            queues: vec!["default".to_owned()],
            concurrency: Some(1),
        },
    );
    tokio::time::timeout(Duration::from_secs(30), async {
        while !done().await {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    runtime.shutdown(Duration::from_secs(5)).await;
}

/// `(household, subject, module)` of every purge event.
async fn purged_events(db: &stube_db::Db) -> Vec<(Uuid, String, String)> {
    let mut tx = db.instance_tx().await.unwrap();
    let rows = sqlx::query_as(
        "SELECT household_id, envelope->>'subject', envelope->'data'->>'module' FROM core.events \
         WHERE type = 'dev.stube.core.module.purged' ORDER BY seq",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

async fn tag(server: &Server, name: &str) -> Answer {
    let mut request = Request::post("/api/notes/v1/tags")
        .header("authorization", "Bearer alice")
        .header("idempotency-key", format!("\"{name}\""));
    request = request.header("content-type", "text/plain");
    let response = server
        .api
        .clone()
        .oneshot(request.body(Body::from(name.to_owned())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    Answer {
        status,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

/// Turns `notes` on again and asserts that nothing of the purged data comes back.
async fn assert_nothing_comes_back(fx: &Fixture) {
    let on = set_enabled(&fx.server, "carol", true).await;
    assert_eq!(on.status, StatusCode::OK, "{}", on.body);
    let listed = send(
        &fx.server,
        Method::GET,
        "/api/notes/v1/tags",
        "alice",
        None,
        None,
    )
    .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    assert_eq!(listed.body, "[]");
    assert_eq!(rows(&fx.db, fx.a).await, EMPTY);
    assert_eq!(rows(&fx.db, fx.b).await, UNTOUCHED);
}

async fn accept_purge(fx: &Fixture) {
    turn_off(fx).await;
    let accepted = delete_data(&fx.server, "alice", None).await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
}

/// Until the purge job waits for a row lock, holding the module's lock.
async fn purge_blocked_on_a_row(db: &stube_db::Db) {
    let waiting = async {
        loop {
            let mut tx = db.instance_tx().await.unwrap();
            let waits: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event = 'transactionid')",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            if waits {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let waited = tokio::time::timeout(Duration::from_secs(20), waiting).await;
    assert!(waited.is_ok(), "the purge never reached the row");
}

fn assert_refused(answer: &Answer) {
    assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.body);
    assert_eq!(answer.field("type"), CoreProblem::NotFound.type_uri());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_admitted_before_the_disable_does_not_survive_a_finished_purge() {
    let fx = fixture().await;
    let purge = async {
        fx.server.hold.entered.notified().await;
        accept_purge(&fx).await;
        run_jobs(&fx.db, &fx.server).await;
        assert_eq!(purged_events(&fx.db).await.len(), 1);
        fx.server.hold.release.notify_one();
    };

    let (answer, ()) = tokio::join!(tag(&fx.server, "held"), purge);

    assert_refused(&answer);
    assert_eq!(rows(&fx.db, fx.a).await, EMPTY);
    assert_nothing_comes_back(&fx).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_committing_while_the_purge_runs_is_refused() {
    let fx = fixture().await;
    let entered = async {
        fx.server.hold.entered.notified().await;
    };
    let mut answered = std::pin::pin!(tag(&fx.server, "held"));
    tokio::select! {
        answer = &mut answered => panic!("not held: {}", answer.body),
        () = entered => {}
    }
    // A row the purge has to delete, locked: the purge stops half way.
    let mut row = begin(&fx.db, fx.a).await;
    sqlx::query("SELECT name FROM tags WHERE household_id = $1 AND name = 'home' FOR UPDATE")
        .bind(fx.a)
        .execute(row.conn())
        .await
        .unwrap();
    accept_purge(&fx).await;
    let commit = async {
        purge_blocked_on_a_row(&fx.db).await;
        fx.server.hold.release.notify_one();
        let answer = tokio::time::timeout(Duration::from_secs(5), &mut answered)
            .await
            .expect("the write waited for the purge");
        assert_eq!(purged_events(&fx.db).await, []);
        row.rollback().await.unwrap();
        answer
    };

    let (answer, ()) = tokio::join!(commit, run_jobs(&fx.db, &fx.server));

    assert_refused(&answer);
    assert_eq!(purged_events(&fx.db).await.len(), 1);
    assert_eq!(rows(&fx.db, fx.a).await, EMPTY);
    assert_nothing_comes_back(&fx).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_server_with_a_stale_view_cannot_write_after_the_purge() {
    let fx = fixture().await;
    let second = server(&fx.db, fx.tokens.clone(), &Setup::default());
    assert!(second.modules.is_enabled(fx.a, "notes").await.unwrap());
    accept_purge(&fx).await;
    run_jobs(&fx.db, &fx.server).await;
    assert_eq!(purged_events(&fx.db).await.len(), 1);
    assert!(
        second.modules.is_enabled(fx.a, "notes").await.unwrap(),
        "the second server's view is stale, or the test proves nothing"
    );

    let answer = tag(&second, "stale").await;

    assert_eq!(second.hold.writes.load(Ordering::SeqCst), 1, "not admitted");
    assert_refused(&answer);
    assert_eq!(rows(&fx.db, fx.a).await, EMPTY);
    assert_nothing_comes_back(&fx).await;
}

#[tokio::test]
async fn owner_purge_returns_202_and_emits_event_once() {
    let fx = fixture().await;
    add_settings(&fx.db, fx.a, "notes", None).await;
    turn_off(&fx).await;

    let answer = delete_data(&fx.server, "alice", None).await;

    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.body);
    run_jobs(&fx.db, &fx.server).await;
    let jobs = purge_jobs(&fx.db).await;
    assert_eq!(jobs.len(), 1);
    assert_eq!(answer.field("job"), format!("stube:core:job:{}", jobs[0].0));
    assert_eq!(jobs[0].1, "succeeded");
    assert_eq!(rows(&fx.db, fx.a).await, EMPTY);
    assert_eq!(settings(&fx.db, fx.a).await, []);
    assert_eq!(rows(&fx.db, fx.b).await, UNTOUCHED);
    assert_eq!(
        purged_events(&fx.db).await,
        [(
            fx.a.uuid(),
            format!("stube:core:household:{}", fx.a.uuid()),
            "notes".to_owned()
        )]
    );
}

#[tokio::test]
async fn purge_while_enabled_is_conflict() {
    let fx = fixture().await;

    let answer = delete_data(&fx.server, "alice", None).await;

    assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.body);
    assert_eq!(answer.field("type"), "urn:stube:problem:conflict");
    assert_eq!(purge_jobs(&fx.db).await, []);
    assert_eq!(rows(&fx.db, fx.a).await, UNTOUCHED);
}

#[tokio::test]
async fn core_and_unknown_modules_cannot_be_purged() {
    let fx = fixture().await;
    add_settings(&fx.db, fx.a, "core", None).await;

    for module in ["core", "nonexistent"] {
        let path = format!("/api/v1/household/modules/{module}/data");
        let answer = send(&fx.server, Method::DELETE, &path, "alice", None, None).await;

        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.body);
    }
    assert_eq!(purge_jobs(&fx.db).await, []);
    assert_eq!(settings(&fx.db, fx.a).await, [("core".to_owned(), false)]);
}

#[tokio::test]
async fn admin_purge_is_forbidden() {
    let fx = fixture().await;
    turn_off(&fx).await;

    for token in ["carol", "bob"] {
        let answer = delete_data(&fx.server, token, None).await;

        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
        assert_eq!(answer.field("type"), "urn:stube:problem:forbidden");
    }
    assert_eq!(purge_jobs(&fx.db).await, []);
    assert_eq!(rows(&fx.db, fx.a).await, UNTOUCHED);
}

#[tokio::test]
async fn purge_without_core_admin_is_forbidden() {
    let fx = fixture().await;
    turn_off(&fx).await;

    let answer = delete_data(&fx.server, "alice-without-admin", None).await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(purge_jobs(&fx.db).await, []);
}

/// The header carries the key as a quoted string.
const IDEMPOTENCY_KEY: &str = "\"purge-1\"";

#[tokio::test]
async fn idempotent_retry_returns_same_job() {
    let fx = fixture().await;
    turn_off(&fx).await;
    let first = delete_data(&fx.server, "alice", Some(IDEMPOTENCY_KEY)).await;
    assert_eq!(first.status, StatusCode::ACCEPTED, "{}", first.body);
    // A finished job no longer deduplicates, so only the key can answer the retry.
    run_jobs(&fx.db, &fx.server).await;

    let retry = delete_data(&fx.server, "alice", Some(IDEMPOTENCY_KEY)).await;

    assert_eq!(retry.status, StatusCode::ACCEPTED, "{}", retry.body);
    assert_eq!(retry.field("job"), first.field("job"));
    assert_eq!(purge_jobs(&fx.db).await.len(), 1);
}

#[tokio::test]
async fn an_instance_disabled_module_is_purged_only_once_the_household_turned_it_off() {
    let fx = fixture_with(false).await;

    let refused = delete_data(&fx.server, "alice", None).await;

    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    assert!(
        refused
            .field("detail")
            .contains("turn the module off for this household first"),
        "{}",
        refused.body
    );
    assert_eq!(purge_jobs(&fx.db).await, []);
    assert_eq!(rows(&fx.db, fx.a).await, UNTOUCHED);

    turn_off(&fx).await;
    let accepted = delete_data(&fx.server, "alice", None).await;

    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    run_jobs(&fx.db, &fx.server).await;
    assert_eq!(rows(&fx.db, fx.a).await, EMPTY);
}

#[tokio::test]
async fn job_skips_module_the_household_turned_on_before_it_runs() {
    let fx = fixture_with(false).await;
    turn_off(&fx).await;
    let answer = delete_data(&fx.server, "alice", None).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.body);
    // Written past the API: the instance keeps the module off in the process that runs the job.
    let mut tx = ModuleTxSource::core(fx.db.clone())
        .begin(&TxScope::for_job(fx.a, "test"))
        .await
        .unwrap();
    let turned_on =
        sqlx::query("UPDATE core.household_modules SET enabled = true WHERE household_id = $1")
            .bind(fx.a)
            .execute(tx.conn())
            .await
            .unwrap();
    assert_eq!(turned_on.rows_affected(), 1);
    tx.commit().await.unwrap();

    run_jobs(&fx.db, &fx.server).await;

    assert_eq!(rows(&fx.db, fx.a).await, UNTOUCHED);
    assert_eq!(purged_events(&fx.db).await, []);
    assert_eq!(purge_jobs(&fx.db).await[0].1, "succeeded");
}

#[tokio::test]
async fn purge_job_cannot_be_retried_by_job_managers() {
    let fx = fixture().await;
    turn_off(&fx).await;
    delete_data(&fx.server, "alice", None).await;
    let id = purge_jobs(&fx.db).await[0].0;
    let mut tx = fx.db.instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET state = 'dead', finished_at = now() WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    for (path, token) in [
        (format!("/api/v1/jobs/{id}/retry"), "carol"),
        (format!("/api/v1/admin/jobs/{id}/retry"), "instance-admin"),
    ] {
        let answer = send(&fx.server, Method::POST, &path, token, None, None).await;

        assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.body);
    }
    assert_eq!(purge_jobs(&fx.db).await, [(id, "dead".to_owned())]);
}

/// The household's stored choice for `notes`.
async fn choice(db: &stube_db::Db, household: HouseholdId) -> Option<bool> {
    let mut tx = begin(db, household).await;
    let choice = sqlx::query_scalar(
        "SELECT enabled FROM core.household_modules \
         WHERE household_id = $1 AND module_id = 'notes'",
    )
    .bind(household)
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    choice
}

#[tokio::test]
async fn enable_while_purge_pending_is_conflict() {
    let fx = fixture().await;
    turn_off(&fx).await;
    delete_data(&fx.server, "alice", None).await;

    let answer = set_enabled(&fx.server, "carol", true).await;

    assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.body);
    assert_eq!(answer.field("type"), "urn:stube:problem:conflict");
    assert_eq!(choice(&fx.db, fx.a).await, Some(false));
    run_jobs(&fx.db, &fx.server).await;
    assert_eq!(rows(&fx.db, fx.a).await, EMPTY);
}

#[tokio::test]
async fn enable_while_purge_running_is_conflict() {
    let fx = fixture().await;
    turn_off(&fx).await;
    delete_data(&fx.server, "alice", None).await;
    // As a worker does: the job is running and holds the module's lock.
    let mut instance = fx.db.instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET state = 'running' WHERE kind = 'core.module-purge'")
        .execute(instance.conn())
        .await
        .unwrap();
    instance.commit().await.unwrap();
    let mut purging = begin(&fx.db, fx.a).await;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("stube/household-module/{}/notes", fx.a))
        .execute(purging.conn())
        .await
        .unwrap();

    let answer = tokio::time::timeout(
        Duration::from_secs(5),
        set_enabled(&fx.server, "carol", true),
    )
    .await
    .unwrap();

    assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.body);
    purging.rollback().await.unwrap();
}

#[tokio::test]
async fn member_enable_while_purge_pending_is_forbidden() {
    let fx = fixture().await;
    turn_off(&fx).await;
    delete_data(&fx.server, "alice", None).await;

    let answer = set_enabled(&fx.server, "bob", true).await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.field("type"), "urn:stube:problem:forbidden");
    assert_eq!(choice(&fx.db, fx.a).await, Some(false));
}

#[tokio::test]
async fn enable_after_finished_purge_succeeds() {
    let fx = fixture().await;
    turn_off(&fx).await;
    delete_data(&fx.server, "alice", None).await;
    run_jobs(&fx.db, &fx.server).await;

    let answer = set_enabled(&fx.server, "carol", true).await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(choice(&fx.db, fx.a).await, Some(true));
    assert_eq!(rows(&fx.db, fx.a).await, EMPTY);
}

/// A transaction holding A's `notes` lock, as a purge or a toggle does.
async fn lock_notes(fx: &Fixture) -> HouseholdTx {
    let mut tx = begin(&fx.db, fx.a).await;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("stube/household-module/{}/notes", fx.a))
        .execute(tx.conn())
        .await
        .unwrap();
    tx
}

/// Waits until `count` transactions of this database wait for an advisory lock.
async fn lock_waiters(db: &stube_db::Db, count: i64) {
    let waiting = async {
        loop {
            let mut tx = db.instance_tx().await.unwrap();
            let waiters: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_locks l JOIN pg_database d ON d.oid = l.database \
                 WHERE d.datname = current_database() AND l.locktype = 'advisory' \
                 AND NOT l.granted",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            if waiters == count {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), waiting)
        .await
        .unwrap();
}

/// Both orders, each forced: the lock is granted in the order the requests asked.
#[tokio::test]
async fn concurrent_enable_and_purge_never_delete_new_rows() {
    for purge_first in [true, false] {
        let fx = fixture().await;
        turn_off(&fx).await;
        let holding = lock_notes(&fx).await;
        let delete = async {
            if !purge_first {
                lock_waiters(&fx.db, 1).await;
            }
            delete_data(&fx.server, "alice", None).await
        };
        let enable = async {
            if purge_first {
                lock_waiters(&fx.db, 1).await;
            }
            set_enabled(&fx.server, "carol", true).await
        };
        let release = async {
            lock_waiters(&fx.db, 2).await;
            holding.rollback().await.unwrap();
        };

        let (delete, enable, ()) = tokio::join!(delete, enable, release);

        if purge_first {
            // The module stays off until the purge is done.
            assert_eq!(delete.status, StatusCode::ACCEPTED, "{}", delete.body);
            assert_eq!(enable.status, StatusCode::CONFLICT, "{}", enable.body);
            let enabled_and_written = async {
                while set_enabled(&fx.server, "carol", true).await.status != StatusCode::OK {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                add_notes(&fx.db, fx.a).await;
            };
            tokio::join!(run_jobs(&fx.db, &fx.server), enabled_and_written);
            assert_eq!(rows(&fx.db, fx.a).await, UNTOUCHED);
        } else {
            // The module was on first: nothing to purge.
            assert_eq!(enable.status, StatusCode::OK, "{}", enable.body);
            assert_eq!(delete.status, StatusCode::CONFLICT, "{}", delete.body);
            assert_eq!(purge_jobs(&fx.db).await, []);
        }
    }
}

/// A purge accepted and running: its job is claimed and it holds the module's lock.
async fn running_purge(fx: &Fixture) -> (Answer, HouseholdTx) {
    turn_off(fx).await;
    let accepted = delete_data(&fx.server, "alice", None).await;
    let mut instance = fx.db.instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET state = 'running' WHERE kind = 'core.module-purge'")
        .execute(instance.conn())
        .await
        .unwrap();
    instance.commit().await.unwrap();
    (accepted, lock_notes(fx).await)
}

#[tokio::test]
async fn a_second_purge_request_answers_with_the_running_purge() {
    let fx = fixture().await;
    let (first, purging) = running_purge(&fx).await;

    let second = tokio::time::timeout(
        Duration::from_secs(5),
        delete_data(&fx.server, "alice", None),
    )
    .await
    .expect("the request waited for the purge");

    assert_eq!(second.status, StatusCode::ACCEPTED, "{}", second.body);
    assert_eq!(second.field("job"), first.field("job"));
    purging.rollback().await.unwrap();
}

#[tokio::test]
async fn turning_off_during_a_running_purge_answers_without_waiting() {
    let fx = fixture().await;
    let (_, purging) = running_purge(&fx).await;

    let answer = tokio::time::timeout(
        Duration::from_secs(5),
        set_enabled(&fx.server, "carol", false),
    )
    .await
    .expect("the request waited for the purge");

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(choice(&fx.db, fx.a).await, Some(false));
    purging.rollback().await.unwrap();
}

#[tokio::test]
async fn purging_again_while_the_purge_is_cancelled_is_conflict() {
    let fx = fixture().await;
    let (_, purging) = running_purge(&fx).await;
    let mut instance = fx.db.instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET cancel_requested = true WHERE kind = 'core.module-purge'")
        .execute(instance.conn())
        .await
        .unwrap();
    instance.commit().await.unwrap();

    let second = tokio::time::timeout(
        Duration::from_secs(5),
        delete_data(&fx.server, "alice", None),
    )
    .await
    .unwrap();

    assert_eq!(second.status, StatusCode::CONFLICT, "{}", second.body);
    assert!(
        second.field("detail").contains("being cancelled"),
        "{}",
        second.body
    );
    let enable = set_enabled(&fx.server, "carol", true).await;
    assert_eq!(enable.status, StatusCode::CONFLICT, "{}", enable.body);
    purging.rollback().await.unwrap();
}

#[tokio::test]
async fn turning_off_during_a_purge_stores_a_choice_that_was_only_the_default() {
    let fx = fixture_setup(Setup {
        default_enabled: false,
        ..Setup::default()
    })
    .await;
    let accepted = delete_data(&fx.server, "alice", None).await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);

    let answer = set_enabled(&fx.server, "carol", false).await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(choice(&fx.db, fx.a).await, Some(false));
}

#[tokio::test]
async fn purging_again_after_the_hook_went_out_of_reach_is_conflict() {
    let fx = fixture().await;
    turn_off(&fx).await;
    delete_data(&fx.server, "alice", None).await;
    let restarted = server(
        &fx.db,
        fx.tokens.clone(),
        &Setup {
            instance_enabled: false,
            hook_out_of_reach: true,
            ..Setup::default()
        },
    );

    let second = delete_data(&restarted, "alice", None).await;

    assert_eq!(second.status, StatusCode::CONFLICT, "{}", second.body);
}

/// A job of `module` on a queue no worker of these tests serves.
async fn add_job(db: &stube_db::Db, household: HouseholdId, module: &str, state: &str) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state, \
                                claim_token, lease_expires_at) \
         VALUES ($1, $2, 'idle', $3 || '.index', $3, '{}', $4::core.job_state, $1, \
                 now() + interval '1 hour')",
    )
    .bind(id)
    .bind(household)
    .bind(module)
    .bind(state)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn add_schedule(db: &stube_db::Db, household: HouseholdId, module: &str) {
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.job_schedules \
           (id, household_id, module, name, kind, payload, cron, next_run_at) \
         VALUES ($1, $2, $3, $3 || '.nightly', $3 || '.index', '{}', '0 0 1 1 *', \
                 now() + interval '1 day')",
    )
    .bind(Uuid::now_v7())
    .bind(household)
    .bind(module)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// The ids of every job but purges, in order.
async fn other_jobs(db: &stube_db::Db) -> Vec<Uuid> {
    let mut tx = db.instance_tx().await.unwrap();
    let ids = sqlx::query_scalar(
        "SELECT id FROM core.jobs WHERE kind <> 'core.module-purge' ORDER BY id",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    ids
}

#[tokio::test]
async fn purge_removes_the_modules_jobs_and_schedules() {
    let fx = fixture().await;
    turn_off(&fx).await;
    add_job(&fx.db, fx.a, "notes", "pending").await;
    add_job(&fx.db, fx.a, "notes", "succeeded").await;
    add_schedule(&fx.db, fx.a, "notes").await;
    let mut kept = vec![
        add_job(&fx.db, fx.a, "tasks", "pending").await,
        add_job(&fx.db, fx.a, "core", "pending").await,
        add_job(&fx.db, fx.b, "notes", "pending").await,
    ];
    add_schedule(&fx.db, fx.b, "notes").await;
    delete_data(&fx.server, "alice", None).await;

    run_jobs(&fx.db, &fx.server).await;

    kept.sort();
    assert_eq!(other_jobs(&fx.db).await, kept);
    let mut tx = fx.db.instance_tx().await.unwrap();
    let schedules: Vec<Uuid> = sqlx::query_scalar("SELECT household_id FROM core.job_schedules")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(schedules, [fx.b.uuid()]);
}

#[tokio::test]
async fn a_running_job_holds_the_purge_back() {
    let fx = fixture().await;
    turn_off(&fx).await;
    let running = add_job(&fx.db, fx.a, "notes", "running").await;
    delete_data(&fx.server, "alice", None).await;

    run_until_waiting(&fx.db, &fx.server).await;

    assert_eq!(rows(&fx.db, fx.a).await, UNTOUCHED);
    assert_eq!(purged_events(&fx.db).await, []);
    let refused = set_enabled(&fx.server, "carol", true).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    let mut tx = fx.db.instance_tx().await.unwrap();
    let asked: bool = sqlx::query_scalar("SELECT cancel_requested FROM core.jobs WHERE id = $1")
        .bind(running)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    // Waiting spends attempts, so the purge must never run out of them.
    let attempts: i32 =
        sqlx::query_scalar("SELECT max_attempts FROM core.jobs WHERE kind = 'core.module-purge'")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    // Its handler stopped.
    sqlx::query("UPDATE core.jobs SET state = 'cancelled', finished_at = now() WHERE id = $1")
        .bind(running)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(asked);
    assert_eq!(attempts, i32::MAX);

    run_jobs(&fx.db, &fx.server).await;

    assert_eq!(rows(&fx.db, fx.a).await, EMPTY);
    assert_eq!(other_jobs(&fx.db).await, Vec::<Uuid>::new());
}

#[tokio::test]
async fn a_job_running_after_the_jobs_were_removed_holds_the_purge_back() {
    let fx = fixture().await;
    turn_off(&fx).await;
    add_schedule(&fx.db, fx.a, "notes").await;
    // Fires when the removal of the jobs commits, before the data goes.
    let mut tx = fx.db.instance_tx().await.unwrap();
    sqlx::raw_sql(
        "CREATE FUNCTION core.start_a_job() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN \
           INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state, \
                                  claim_token, lease_expires_at) \
           VALUES (gen_random_uuid(), OLD.household_id, 'idle', 'notes.index', OLD.module, \
                   '{}', 'running', gen_random_uuid(), now() + interval '1 hour'); \
           RETURN NULL; \
         END $$; \
         CREATE CONSTRAINT TRIGGER start_a_job AFTER DELETE ON core.job_schedules \
           DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION core.start_a_job();",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    delete_data(&fx.server, "alice", None).await;

    run_until_waiting(&fx.db, &fx.server).await;

    assert_eq!(rows(&fx.db, fx.a).await, UNTOUCHED);
    assert_eq!(purged_events(&fx.db).await, []);
}

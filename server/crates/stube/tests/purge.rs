//! Removing one household's data of a module (core-foundation group 18, design D14).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::sync::{Arc, Mutex};

use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::db::sqlx;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::{
    AccountId, BoxFuture, Capability, HouseholdId, Manifest, Migration, ModuleCtx, Problem,
    PurgeHook,
};
use stube_testkit::fakes::{AllModulesOn, NoCursors, NoSealer};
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
    let test_db = TestDb::new().await.unwrap();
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
        serde_json::Value::Null,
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

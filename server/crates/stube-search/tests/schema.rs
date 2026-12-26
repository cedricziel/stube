//! Row-level security of the search and activity tables (tasks 3.2): a household
//! transaction sees only its own rows, instance scope reads and deletes but cannot
//! insert, and the core-foundation startup policy check accepts the schema.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use sqlx::AssertSqlSafe;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource, invariants};
use stube_sdk::HouseholdId;
use stube_sdk::scope::{TxScope, TxSource};
use uuid::Uuid;

/// The tables of this change.
const TABLES: [&str; 8] = [
    "core.search_settings",
    "core.search_pending",
    "core.search_documents",
    "core.search_tombstones",
    "core.search_embeddings",
    "core.search_reindex_runs",
    "core.search_source_versions",
    "core.activities",
];

async fn migrated() -> TestDb {
    let test_db = TestDb::with_max_connections(5).await.unwrap();
    migrate(
        test_db.db(),
        &[stube_db::core_migrations(), stube_search::migrations()],
    )
    .await
    .unwrap();
    test_db
}

async fn household(db: &Db, name: &str) -> HouseholdId {
    Households::new(db.clone()).create(name).await.unwrap().id
}

/// One row in every table of the change, written in `household`'s transaction.
async fn insert_all(db: &Db, household: HouseholdId) {
    let source = ModuleTxSource::core(db.clone());
    let mut tx = source
        .begin(&TxScope::for_job(household, "core.search-index"))
        .await
        .unwrap();
    let object = Uuid::now_v7();
    sqlx::query("INSERT INTO core.search_settings (household_id) VALUES ($1)")
        .bind(household.uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.search_documents (household_id, object_id, kind, revision, title, \
         body, lang, created_at, updated_at, generation, tsv) \
         VALUES ($1, $2, 'files/file', 1, 't', 'b', 'simple', now(), now(), 1, ''::tsvector)",
    )
    .bind(household.uuid())
    .bind(object)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.search_embeddings (household_id, object_id, space, embedding) \
         VALUES ($1, $2, 'clip-vit-b32', '[1,0]'::vector)",
    )
    .bind(household.uuid())
    .bind(object)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.search_pending (household_id, object_id, kind, revision, op) \
         VALUES ($1, $2, 'files/file', 1, 'upsert')",
    )
    .bind(household.uuid())
    .bind(object)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.search_tombstones (household_id, object_id, revision) VALUES ($1, $2, 1)",
    )
    .bind(household.uuid())
    .bind(object)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.search_reindex_runs (id, household_id, generation, state, requested_by) \
         VALUES ($1, $2, 1, 'queued', $3)",
    )
    .bind(Uuid::now_v7())
    .bind(household.uuid())
    .bind(Uuid::now_v7())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.search_source_versions (household_id, kind, version) \
         VALUES ($1, 'files/file', 1)",
    )
    .bind(household.uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.activities (household_id, id, type, actor_kind, actor_id, object_kind, \
         object_id, published) VALUES ($1, $2, 'Create', 'core/account', $3, 'files/file', $4, now())",
    )
    .bind(household.uuid())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(object)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// The rows `household` sees in `table`.
async fn count(db: &Db, household: HouseholdId, table: &str) -> i64 {
    let source = ModuleTxSource::core(db.clone());
    let mut tx = source
        .begin(&TxScope::for_job(household, "core.search-index"))
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    count
}

#[tokio::test]
async fn search_tables_enforce_tenant_rls() {
    let test_db = migrated().await;
    let db = test_db.db();
    let alice = household(db, "alice").await;
    let bob = household(db, "bob").await;
    insert_all(db, alice).await;

    for table in TABLES {
        assert_eq!(count(db, alice, table).await, 1, "{table}: own row");
        assert_eq!(count(db, bob, table).await, 0, "{table}: other household");
    }
}

#[tokio::test]
async fn instance_scope_can_delete_but_not_insert() {
    let test_db = migrated().await;
    let db = test_db.db();
    let alice = household(db, "alice").await;
    insert_all(db, alice).await;

    let mut tx = db.instance_tx().await.unwrap();
    let deleted = sqlx::query("DELETE FROM core.activities")
        .execute(tx.conn())
        .await
        .unwrap();
    assert_eq!(deleted.rows_affected(), 1);
    tx.commit().await.unwrap();

    let mut tx = db.instance_tx().await.unwrap();
    let error = sqlx::query("INSERT INTO core.search_settings (household_id) VALUES ($1)")
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap_err();
    assert!(error.to_string().contains("row-level security"), "{error}");
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn startup_policy_check_accepts_the_schema() {
    let test_db = migrated().await;

    invariants::check_schema(test_db.db()).await.unwrap();
}

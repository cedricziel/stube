//! The blob tables' schema and row-level security (blob-storage tasks 3.1 to 3.3): the
//! startup policy check accepts them, a household transaction sees only its own rows in
//! all seven tables, instance scope sees every household's, and a referenced blob row
//! cannot be deleted.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource, invariants};
use stube_sdk::HouseholdId;
use stube_sdk::scope::{TxScope, TxSource};
use uuid::Uuid;

/// The seven tables of `core/blobs`.
const TABLES: [&str; 7] = [
    "core.blobs",
    "core.blob_refs",
    "core.blob_claims",
    "core.blob_charges",
    "core.uploads",
    "core.storage_quotas",
    "core.storage_usage",
];

async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[stube_db::core_migrations(), stube_blobs::migrations()],
    )
    .await
    .unwrap();
    test_db
}

async fn household(db: &Db, name: &str) -> HouseholdId {
    Households::new(db.clone()).create(name).await.unwrap().id
}

fn source(db: &Db) -> ModuleTxSource {
    ModuleTxSource::new(db.clone(), "files").unwrap()
}

// Each statement binds `$1` household, `$2` hash, `$3` account (as `uuid`, unused
// ones still typed so every statement takes the same three parameters).
const ROWS: [&str; 7] = [
    "INSERT INTO core.blobs (household_id, hash, size, sha256, state) \
     SELECT $1, $2, 5, $2, 'present' WHERE $3::uuid IS NOT NULL",
    "INSERT INTO core.blob_refs \
     (household_id, hash, owner_module, owner_type, owner_id, account_id) \
     VALUES ($1, $2, 'files', 'file', $3, $3)",
    "INSERT INTO core.blob_claims (household_id, hash, account_id, expires_at) \
     VALUES ($1, $2, $3, now() + interval '1 day')",
    "INSERT INTO core.blob_charges (household_id, hash, account_id) VALUES ($1, $2, $3)",
    "INSERT INTO core.uploads (household_id, id, account_id, client_id, state, result_hash) \
     VALUES ($1, $3, $3, 'cli', 'open', $2)",
    "INSERT INTO core.storage_quotas (household_id, account_id, limit_bytes, updated_by) \
     SELECT $1, $3, 10, $3 WHERE $2::bytea IS NOT NULL",
    "INSERT INTO core.storage_usage (household_id, account_id, used_bytes) \
     SELECT $1, $3, 5 WHERE $2::bytea IS NOT NULL",
];

/// Writes one row into each of the seven tables, in `household`'s own transaction.
async fn fill(db: &Db, household: HouseholdId) {
    let account = Uuid::now_v7();
    let hash = vec![7_u8; 32];
    let mut tx = source(db)
        .begin(&TxScope::for_job(household, "files.test"))
        .await
        .unwrap();
    let h = household.uuid();
    for statement in ROWS {
        sqlx::query(statement)
            .bind(h)
            .bind(&hash)
            .bind(account)
            .execute(tx.conn())
            .await
            .map_err(|e| format!("{statement}: {e}"))
            .unwrap();
    }
    tx.commit().await.unwrap();
}

/// The households whose rows each table shows to `tx`, in table order.
async fn visible(conn: &mut sqlx::PgConnection) -> Vec<Vec<Uuid>> {
    let mut seen = Vec::new();
    for table in TABLES {
        // `table` comes from the constant list above.
        let households: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT DISTINCT household_id FROM {table} ORDER BY 1"
        )))
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        seen.push(households);
    }
    seen
}

#[tokio::test]
async fn startup_rls_check_accepts_blob_tables() {
    let test_db = migrated().await;

    invariants::check_schema(test_db.db()).await.unwrap();

    let forced: Vec<bool> = sqlx::query_scalar(
        "SELECT relrowsecurity AND relforcerowsecurity FROM pg_class \
         WHERE oid = ANY($1::text[]::regclass[])",
    )
    .bind(TABLES.as_slice())
    .fetch_all(test_db.db().pool())
    .await
    .unwrap();
    assert_eq!(forced, [true; 7]);
}

#[tokio::test]
async fn blob_rows_of_other_household_are_invisible_under_rls() {
    let test_db = migrated().await;
    let db = test_db.db();
    let a = household(db, "A").await;
    let b = household(db, "B").await;
    fill(db, a).await;
    fill(db, b).await;

    for (me, other) in [(a, b), (b, a)] {
        let mut tx = source(db)
            .begin(&TxScope::for_job(me, "files.test"))
            .await
            .unwrap();
        assert_eq!(visible(tx.conn()).await, vec![vec![me.uuid()]; 7]);
        tx.commit().await.unwrap();

        // Writing into the other household is refused by the policy's check (42501),
        // in every table.
        for statement in ROWS {
            let mut tx = source(db)
                .begin(&TxScope::for_job(me, "files.test"))
                .await
                .unwrap();
            let error = sqlx::query(statement)
                .bind(other.uuid())
                .bind(vec![9_u8; 32])
                .bind(Uuid::now_v7())
                .execute(tx.conn())
                .await
                .unwrap_err();
            let code = error.as_database_error().unwrap().code().unwrap();
            assert_eq!(code, "42501", "{statement}: {error}");
        }
    }
}

#[tokio::test]
async fn instance_scope_sees_blob_rows_only_in_instance_tx() {
    let test_db = migrated().await;
    let db = test_db.db();
    let a = household(db, "A").await;
    let b = household(db, "B").await;
    fill(db, a).await;
    fill(db, b).await;
    let mut both = vec![a.uuid(), b.uuid()];
    both.sort();

    let mut tx = db.instance_tx().await.unwrap();
    assert_eq!(visible(tx.conn()).await, vec![both; 7]);
    tx.commit().await.unwrap();

    // Instance scope updates and deletes (GC, purge) but never inserts: jobs create
    // rows in the household's own transaction.
    for table in TABLES {
        let mut tx = db.instance_tx().await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET household_id = household_id"
        )))
        .execute(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
    }
    for statement in ROWS {
        let mut tx = db.instance_tx().await.unwrap();
        let error = sqlx::query(statement)
            .bind(a.uuid())
            .bind(vec![9_u8; 32])
            .bind(Uuid::now_v7())
            .execute(tx.conn())
            .await
            .unwrap_err();
        let code = error.as_database_error().unwrap().code().unwrap();
        assert_eq!(code, "42501", "{statement}: {error}");
    }
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.storage_quotas")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Without a scope, a connection sees nothing.
    let mut conn = db.pool().acquire().await.unwrap();
    assert_eq!(visible(&mut conn).await, vec![Vec::<Uuid>::new(); 7]);
}

#[tokio::test]
async fn deleting_referenced_blob_row_is_rejected_by_fk() {
    let test_db = migrated().await;
    let db = test_db.db();
    let a = household(db, "A").await;
    fill(db, a).await;

    // Only the reference is left pointing at the blob.
    let mut tx = db.instance_tx().await.unwrap();
    let server_version_num: i32 =
        sqlx::query_scalar("SELECT current_setting('server_version_num')::int")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    for table in ["core.blob_claims", "core.blob_charges"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
            .execute(tx.conn())
            .await
            .unwrap();
    }
    let error = sqlx::query("DELETE FROM core.blobs")
        .execute(tx.conn())
        .await
        .unwrap_err();

    let error = error.as_database_error().unwrap();
    // PostgreSQL 18+ reports ON DELETE RESTRICT as 23001; older versions use 23503.
    let expected_code = if server_version_num >= 180_000 {
        "23001"
    } else {
        "23503"
    };
    assert_eq!(error.code().as_deref(), Some(expected_code), "{error}");
    assert_eq!(
        error.constraint(),
        Some("blob_refs_household_id_hash_fkey"),
        "{error}"
    );
}

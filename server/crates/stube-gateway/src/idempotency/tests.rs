//! Postgres tests of the idempotency table's isolation.

use sqlx::PgConnection;
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sdk::HouseholdId;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};

async fn migrated() -> TestDb {
    let db = TestDb::migrated().await.unwrap();
    migrate(db.db(), &[super::migrations()]).await.unwrap();
    db
}

async fn household(db: &TestDb, name: &str) -> HouseholdId {
    Households::new(db.db().clone())
        .create(name)
        .await
        .unwrap()
        .id
}

async fn household_tx(db: &TestDb, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.db().clone(), "core")
        .unwrap()
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap()
}

async fn insert(conn: &mut PgConnection, household: HouseholdId) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO core.idempotency_keys \
         (household_id, principal_id, client_id, key_hash, fingerprint, state, lock_token, locked_until) \
         VALUES ($1, gen_random_uuid(), 'app', sha256(gen_random_uuid()::text::bytea), \
                 sha256('f'), 'in_flight', gen_random_uuid(), now() + interval '60 seconds')",
    )
    .bind(household)
    .execute(conn)
    .await
    .map(drop)
}

async fn count(conn: &mut PgConnection) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM core.idempotency_keys")
        .fetch_one(conn)
        .await
        .unwrap()
}

#[tokio::test]
async fn idempotency_table_is_household_isolated() {
    let db = migrated().await;
    let a = household(&db, "A").await;
    let b = household(&db, "B").await;
    let mut tx = household_tx(&db, a).await;
    insert(tx.conn(), a).await.unwrap();
    assert_eq!(count(tx.conn()).await, 1);
    tx.commit().await.unwrap();

    let mut tx = household_tx(&db, b).await;
    assert_eq!(count(tx.conn()).await, 0);
    // Writing into another household is refused by the policy's check.
    assert!(insert(tx.conn(), a).await.is_err());
    tx.rollback().await.unwrap();

    // A connection bound to no household and not in instance scope.
    let mut conn = db.db().pool().acquire().await.unwrap();
    assert_eq!(count(&mut conn).await, 0);
    assert!(insert(&mut conn, a).await.is_err());
}

#[tokio::test]
async fn instance_scope_can_select_and_delete_but_not_insert() {
    let db = migrated().await;
    let a = household(&db, "A").await;
    let b = household(&db, "B").await;
    for h in [a, b] {
        let mut tx = household_tx(&db, h).await;
        insert(tx.conn(), h).await.unwrap();
        tx.commit().await.unwrap();
    }

    let mut tx = db.db().instance_tx().await.unwrap();
    assert_eq!(count(tx.conn()).await, 2);
    assert!(insert(tx.conn(), a).await.is_err());
    tx.rollback().await.unwrap();

    let mut tx = db.db().instance_tx().await.unwrap();
    let deleted = sqlx::query("DELETE FROM core.idempotency_keys")
        .execute(tx.conn())
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(deleted, 2);
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn rls_startup_check_passes_on_idempotency_table() {
    let db = migrated().await;

    stube_db::invariants::check_schema(db.db()).await.unwrap();
}

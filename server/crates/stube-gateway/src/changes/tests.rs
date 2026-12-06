//! Postgres tests of the change tables and `PgChanges`.

use sqlx::PgConnection;
use stube_sdk::HouseholdId;

use crate::testing::{household, household_tx, migrated};

async fn insert(conn: &mut PgConnection, household: HouseholdId) -> Result<(), sqlx::Error> {
    sqlx::query(
        "WITH counter AS ( \
           INSERT INTO core.change_counters (household_id, collection, seq) \
           VALUES ($1, 'files/folders', 1) \
           ON CONFLICT (household_id, collection) DO UPDATE \
             SET seq = core.change_counters.seq + 1 \
           RETURNING seq) \
         INSERT INTO core.change_log (household_id, collection, seq, object_id, kind) \
         SELECT $1, 'files/folders', seq, 'files/folder:x', 1 FROM counter",
    )
    .bind(household)
    .execute(conn)
    .await
    .map(drop)
}

async fn counts(conn: &mut PgConnection) -> (i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM core.change_counters), \
                (SELECT count(*) FROM core.change_log)",
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

#[tokio::test]
async fn change_tables_are_household_isolated() {
    let db = migrated().await;
    let a = household(&db, "A").await;
    let b = household(&db, "B").await;
    let mut tx = household_tx(&db, a).await;
    insert(tx.conn(), a).await.unwrap();
    assert_eq!(counts(tx.conn()).await, (1, 1));
    tx.commit().await.unwrap();

    let mut tx = household_tx(&db, b).await;
    assert_eq!(counts(tx.conn()).await, (0, 0));
    // Writing into another household is refused by the policies' check.
    assert!(insert(tx.conn(), a).await.is_err());
    tx.rollback().await.unwrap();

    // A connection bound to no household and not in instance scope.
    let mut conn = db.db().pool().acquire().await.unwrap();
    assert_eq!(counts(&mut conn).await, (0, 0));
    assert!(insert(&mut conn, a).await.is_err());
}

#[tokio::test]
async fn instance_scope_can_prune_change_log() {
    let db = migrated().await;
    let a = household(&db, "A").await;
    let b = household(&db, "B").await;
    for h in [a, b] {
        let mut tx = household_tx(&db, h).await;
        insert(tx.conn(), h).await.unwrap();
        tx.commit().await.unwrap();
    }

    let mut tx = db.db().instance_tx().await.unwrap();
    assert_eq!(counts(tx.conn()).await, (2, 2));
    // Instance scope reads and deletes, but never writes entries.
    assert!(insert(tx.conn(), a).await.is_err());
    tx.rollback().await.unwrap();

    let mut tx = db.db().instance_tx().await.unwrap();
    for (table, sql) in [
        ("change_log", "DELETE FROM core.change_log"),
        ("change_counters", "DELETE FROM core.change_counters"),
    ] {
        let deleted = sqlx::query(sql)
            .execute(tx.conn())
            .await
            .unwrap()
            .rows_affected();
        assert_eq!(deleted, 2, "{table}");
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn rls_startup_check_passes_on_change_tables() {
    let db = migrated().await;

    stube_db::invariants::check_schema(db.db()).await.unwrap();
}

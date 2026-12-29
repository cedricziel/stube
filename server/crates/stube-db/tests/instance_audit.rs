//! The server's audit log is append only, out of a household's reach, and lasts a year.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource, instance_audit};
use stube_sdk::scope::{TxScope, TxSource};

/// Writes an entry about `object_id`, `days` ago, by an account that does not exist.
async fn written(db: &Db, object_id: &str, days: i32) {
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.instance_audit \
           (id, occurred_at, account_id, module_id, action, object_id, details) \
         VALUES ($1, now() - make_interval(days => $2), gen_random_uuid(), 'notes', 'x', $3, '{}')",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(days)
    .bind(object_id)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn objects(db: &Db) -> Vec<String> {
    let entries = instance_audit::list(db, None, 10).await.unwrap();
    entries.into_iter().map(|entry| entry.object_id).collect()
}

#[tokio::test]
async fn an_entry_cannot_be_changed_or_removed() {
    let test = TestDb::migrated().await.unwrap();
    written(test.db(), "kept", 364).await;

    // No policy lets the server update a row, so it finds none to change. The guard refuses
    // the other two.
    for (statement, expected) in [
        (
            "UPDATE core.instance_audit SET object_id = 'other'",
            Some(0),
        ),
        ("DELETE FROM core.instance_audit", None),
        ("TRUNCATE core.instance_audit", None),
    ] {
        let mut tx = test.db().instance_tx().await.unwrap();
        let done = sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(tx.conn())
            .await;
        let changed = done.ok().map(|done| done.rows_affected());
        assert_eq!(changed, expected, "{statement}");
        if changed.is_some() {
            tx.commit().await.unwrap();
        }
        assert_eq!(objects(test.db()).await, ["kept"], "{statement}");
    }
}

#[tokio::test]
async fn the_clean_up_drops_entries_after_a_year() {
    let test = TestDb::migrated().await.unwrap();
    written(test.db(), "old", 366).await;
    written(test.db(), "older", 367).await;
    written(test.db(), "kept", 364).await;

    for deleted in [1, 1, 0] {
        let mut tx = test.db().instance_tx().await.unwrap();
        let batch = instance_audit::prune_batch(&mut tx, 1).await.unwrap();
        assert_eq!(batch, deleted);
        tx.commit().await.unwrap();
    }

    assert_eq!(objects(test.db()).await, ["kept"]);
}

#[tokio::test]
async fn a_household_transaction_sees_and_writes_nothing() {
    let test = TestDb::migrated().await.unwrap();
    written(test.db(), "secret", 0).await;
    let household = Households::new(test.db().clone())
        .create("A")
        .await
        .unwrap()
        .id;
    let files = ModuleTxSource::new(test.db().clone(), "files").unwrap();
    let mut tx = files
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap();

    let seen: Result<i64, _> = sqlx::query_scalar("SELECT count(*) FROM core.instance_audit")
        .fetch_one(tx.conn())
        .await;
    assert!(seen.map_or(true, |seen| seen == 0));
    drop(tx);

    let mut tx = files
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap();
    let forged = sqlx::query(
        "INSERT INTO core.instance_audit (id, account_id, module_id, action, object_id, details) \
         VALUES (gen_random_uuid(), gen_random_uuid(), 'files', 'x', 'x', '{}')",
    )
    .execute(tx.conn())
    .await;
    assert!(forged.is_err());
}

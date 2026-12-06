//! Row-level security: what each kind of transaction can see and change.

use stube_db::households::Households;
use stube_db::testing::TestDb;

#[tokio::test]
async fn instance_tx_lists_all_households() {
    let test_db = TestDb::migrated().await.unwrap();
    let households = Households::new(test_db.db().clone());
    households.create("One").await.unwrap();
    households.create("Two").await.unwrap();

    let mut tx = test_db.db().instance_tx().await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM core.households")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(count, 2);
}

#[tokio::test]
async fn plain_session_sees_no_households() {
    let test_db = TestDb::migrated().await.unwrap();
    Households::new(test_db.db().clone())
        .create("Hidden")
        .await
        .unwrap();

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM core.households")
        .fetch_one(test_db.db().pool())
        .await
        .unwrap();
    let inserted =
        sqlx::query("INSERT INTO core.households (id, name) VALUES (gen_random_uuid(), 'x')")
            .execute(test_db.db().pool())
            .await;

    assert_eq!(count, 0);
    assert!(inserted.is_err());
}

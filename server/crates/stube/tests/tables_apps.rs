//! Household isolation and one publication per table under concurrent requests.
#![cfg(feature = "tables")]
#![expect(clippy::unwrap_used, reason = "a failed fixture aborts the test")]

use stube_db::{
    ModuleTxSource,
    households::Households,
    migrate::{MigrationSource, migrate},
    testing::TestDb,
};
use stube_sdk::{
    HouseholdId, Module,
    db::sqlx,
    scope::{TxScope, TxSource as _},
};
use stube_tables::Tables;
use uuid::Uuid;

async fn insert(
    source: &ModuleTxSource,
    household: HouseholdId,
    collection: Uuid,
    app: Uuid,
) -> bool {
    let mut tx = source
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap();
    let result = sqlx::query(
        "INSERT INTO apps (household_id, id, collection_id, name, icon)
         VALUES ($1, $2, $3, 'Inventory', 'files')
         ON CONFLICT (household_id, collection_id) DO NOTHING",
    )
    .bind(household)
    .bind(app)
    .bind(collection)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    result.rows_affected() == 1
}

#[tokio::test]
async fn apps_isolate_households_and_racing_publications() {
    let db = TestDb::migrated().await.unwrap();
    migrate(
        db.db(),
        &[MigrationSource::module(
            "tables",
            Tables::default().migrations(),
        )],
    )
    .await
    .unwrap();
    let households = Households::new(db.db().clone());
    let a = households.create("One").await.unwrap().id;
    let b = households.create("Two").await.unwrap().id;
    let source = ModuleTxSource::new(db.db().clone(), "tables").unwrap();
    let collection = Uuid::now_v7();
    let first = Uuid::now_v7();
    let second = Uuid::now_v7();
    let (one, two) = tokio::join!(
        insert(&source, a, collection, first),
        insert(&source, a, collection, second),
    );
    assert_ne!(one, two);
    let winner = if one { first } else { second };
    let mut tx = source.begin(&TxScope::for_job(b, "test")).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM apps")
            .fetch_one(tx.conn())
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query("DELETE FROM apps WHERE id = $1")
            .bind(winner)
            .execute(tx.conn())
            .await
            .unwrap()
            .rows_affected(),
        0
    );
    tx.commit().await.unwrap();
    assert!(insert(&source, b, collection, winner).await);
    let mut tx = source.begin(&TxScope::for_job(a, "test")).await.unwrap();
    let visible: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM apps")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    assert_eq!(visible, [winner]);
}

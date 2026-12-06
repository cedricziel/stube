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

#[tokio::test]
async fn helpers_refuse_tables_outside_the_migration_schema() {
    use stube_db::migrate::{MigrationSource, migrate};
    use stube_sdk::Migration;
    static FOREIGN: [Migration; 1] = [Migration {
        version: 1,
        name: "foreign",
        sql: "SELECT core.enable_instance_scope('core.households', ARRAY['SELECT']);",
    }];
    static OWN: [Migration; 1] = [Migration {
        version: 1,
        name: "own",
        sql: "CREATE TABLE items (household_id uuid NOT NULL, id uuid NOT NULL);
              SELECT core.enable_tenant_isolation('items');",
    }];
    let test_db = TestDb::migrated().await.unwrap();

    let err = migrate(test_db.db(), &[MigrationSource::module("files", &FOREIGN)])
        .await
        .unwrap_err();
    migrate(test_db.db(), &[MigrationSource::module("photos", &OWN)])
        .await
        .unwrap();

    assert!(err.to_string().contains("outside"), "{err}");
}

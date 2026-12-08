//! The migration runner against a real database.

use stube_db::migrate::{MigrateError, MigrationSource, migrate, require_current};
use stube_db::testing::TestDb;
use stube_sdk::Migration;

const V1: Migration = Migration {
    version: 1,
    name: "items",
    sql: "CREATE TABLE items (household_id uuid NOT NULL, id uuid NOT NULL);",
};
const V2: Migration = Migration {
    version: 2,
    name: "tags",
    sql: "CREATE TABLE tags (household_id uuid NOT NULL, name text NOT NULL);",
};

fn files(migrations: &'static [Migration]) -> MigrationSource {
    MigrationSource::module("files", migrations)
}

async fn recorded(test_db: &TestDb) -> sqlx::Result<Vec<(String, i32, i32)>> {
    sqlx::query_as(
        "SELECT source, version, length(checksum) FROM core.schema_migrations ORDER BY source, version",
    )
    .fetch_all(test_db.db().pool())
    .await
}

async fn table_exists(test_db: &TestDb, name: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
        .bind(name)
        .fetch_one(test_db.db().pool())
        .await
}

#[tokio::test]
async fn fresh_database_applies_all_and_records_them() {
    let test_db = TestDb::new().await.unwrap();

    let report = migrate(test_db.db(), &[files(&[V1, V2])]).await.unwrap();

    assert_eq!(
        report.applied,
        [("m_files".to_owned(), 1), ("m_files".to_owned(), 2)]
    );
    assert!(table_exists(&test_db, "m_files.items").await.unwrap());
    assert!(table_exists(&test_db, "m_files.tags").await.unwrap());
    assert_eq!(
        recorded(&test_db).await.unwrap(),
        [("m_files".to_owned(), 1, 32), ("m_files".to_owned(), 2, 32)]
    );
}

#[tokio::test]
async fn restart_executes_nothing() {
    let test_db = TestDb::new().await.unwrap();
    migrate(test_db.db(), &[files(&[V1, V2])]).await.unwrap();

    // Re-running `CREATE TABLE items` would fail: nothing may execute.
    let report = migrate(test_db.db(), &[files(&[V1, V2])]).await.unwrap();

    assert_eq!(report.applied, []);
}

#[tokio::test]
async fn failing_migration_is_rolled_back_and_unrecorded() {
    const BROKEN: Migration = Migration {
        version: 2,
        name: "broken",
        sql: "CREATE TABLE tags (x int); SELECT 1 / 0;",
    };
    let test_db = TestDb::new().await.unwrap();

    let err = migrate(test_db.db(), &[files(&[V1, BROKEN])])
        .await
        .unwrap_err();

    assert!(
        matches!(&err, MigrateError::Failed { version: 2, .. }),
        "{err}"
    );
    let message = err.to_string();
    assert!(
        message.contains("m_files") && message.contains('2'),
        "{message}"
    );
    assert!(!table_exists(&test_db, "m_files.tags").await.unwrap());
    assert_eq!(
        recorded(&test_db).await.unwrap(),
        [("m_files".to_owned(), 1, 32)]
    );
}

#[tokio::test]
async fn edited_migration_aborts() {
    const EDITED: Migration = Migration {
        version: 1,
        name: "items",
        sql: "CREATE TABLE items (household_id uuid NOT NULL, id uuid NOT NULL, x int);",
    };
    let test_db = TestDb::new().await.unwrap();
    migrate(test_db.db(), &[files(&[V1])]).await.unwrap();

    let err = migrate(test_db.db(), &[files(&[EDITED, V2])])
        .await
        .unwrap_err();

    assert!(
        matches!(&err, MigrateError::ChecksumMismatch { version: 1, .. }),
        "{err}"
    );
    assert!(!table_exists(&test_db, "m_files.tags").await.unwrap());
}

#[tokio::test]
async fn database_newer_than_binary_aborts() {
    let test_db = TestDb::new().await.unwrap();
    migrate(test_db.db(), &[files(&[V1, V2])]).await.unwrap();

    let err = migrate(test_db.db(), &[files(&[V1])]).await.unwrap_err();

    assert!(
        matches!(&err, MigrateError::UnknownVersion { version: 2, .. }),
        "{err}"
    );
}

#[tokio::test]
async fn two_runners_apply_each_migration_once() {
    let test_db = TestDb::new().await.unwrap();
    let sources = [files(&[V1, V2])];

    let (a, b) = tokio::join!(
        migrate(test_db.db(), &sources),
        migrate(test_db.db(), &sources)
    );

    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a.applied.len() + b.applied.len(), 2);
    assert_eq!(recorded(&test_db).await.unwrap().len(), 2);
}

#[tokio::test]
async fn migrations_run_without_the_pool_statement_timeout() {
    const SNAPSHOT: Migration = Migration {
        version: 1,
        name: "timeout",
        sql: "CREATE TABLE seen AS SELECT current_setting('statement_timeout') AS value;",
    };
    let test_db = TestDb::new().await.unwrap();

    migrate(test_db.db(), &[files(&[SNAPSHOT])]).await.unwrap();

    let value: String = sqlx::query_scalar("SELECT value FROM m_files.seen")
        .fetch_one(test_db.db().pool())
        .await
        .unwrap();
    assert_eq!(value, "0");
}

#[tokio::test]
async fn refused_start_applies_nothing() {
    const EDITED: Migration = Migration {
        version: 1,
        name: "items",
        sql: "CREATE TABLE items (household_id uuid NOT NULL);",
    };
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[MigrationSource::module("photos", &[V1]), files(&[V1])],
    )
    .await
    .unwrap();

    let err = migrate(
        test_db.db(),
        &[
            MigrationSource::module("photos", &[V1, V2]),
            files(&[EDITED]),
        ],
    )
    .await
    .unwrap_err();

    assert!(
        matches!(&err, MigrateError::ChecksumMismatch { .. }),
        "{err}"
    );
    assert!(!table_exists(&test_db, "m_photos.tags").await.unwrap());
}

#[tokio::test]
async fn require_current_refuses_a_lagging_schema() {
    let test_db = TestDb::new().await.unwrap();
    let sources = [files(&[V1])];

    // Nothing applied, not even the tracking table: refused, not failing on SQL.
    let err = require_current(test_db.db(), &sources).await.unwrap_err();
    assert!(
        matches!(&err, MigrateError::Pending { version: 1, .. }),
        "{err}"
    );

    migrate(test_db.db(), &sources).await.unwrap();
    require_current(test_db.db(), &sources).await.unwrap();

    // A migration this binary carries but the database misses is refused too.
    let err = require_current(test_db.db(), &[files(&[V1, V2])])
        .await
        .unwrap_err();
    assert!(
        matches!(&err, MigrateError::Pending { version: 2, .. }),
        "{err}"
    );
    assert!(!table_exists(&test_db, "m_files.tags").await.unwrap());
}

#[tokio::test]
async fn report_names_the_tracking_key() {
    let test_db = TestDb::new().await.unwrap();

    let report = migrate(test_db.db(), &[MigrationSource::core("db", &[V1])])
        .await
        .unwrap();

    assert_eq!(report.applied, [("core/db".to_owned(), 1)]);
}

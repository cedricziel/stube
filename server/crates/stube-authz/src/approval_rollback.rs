//! The documented rollback SQL removes only the approval schema and records.

use sqlx::{AssertSqlSafe, Connection, PgConnection};
use stube_db::Db;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::{TestDb, core_migrations_until};
use stube_sdk::Migration;

const ROLLBACK_BEGIN: &str = "-- ROLLBACK SQL BEGIN";
const ROLLBACK_END: &str = "-- ROLLBACK SQL END";

fn documented_rollback(migration: &str) -> String {
    let rest = migration
        .split_once(ROLLBACK_BEGIN)
        .map_or("", |(_, rest)| rest);
    let block = rest.split_once(ROLLBACK_END).map_or("", |(block, _)| block);
    let sql = block
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            trimmed.strip_prefix("--").unwrap_or(trimmed).trim_start()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!sql.trim().is_empty(), "missing rollback SQL block");
    sql
}

async fn recorded_approval_versions(admin: &mut PgConnection) -> Vec<(String, i32)> {
    sqlx::query_as(
        "SELECT source, version FROM core.schema_migrations \
         WHERE (source = 'core/authz' AND version = 8) \
            OR (source = 'core/db' AND version = 15) \
         ORDER BY source, version",
    )
    .fetch_all(&mut *admin)
    .await
    .unwrap()
}

async fn table_exists(admin: &mut PgConnection, table: &str) -> bool {
    sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
        .bind(table)
        .fetch_one(&mut *admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn record_approvals_rollback_and_reapply() {
    let test_db = TestDb::new().await.unwrap();
    let db: &Db = test_db.db();
    let authz_migrations: &'static [Migration] = &super::MIGRATIONS;
    migrate(
        db,
        &[
            core_migrations_until(15),
            stube_identity::migrations(),
            MigrationSource::core("authz", &authz_migrations[..8]),
        ],
    )
    .await
    .unwrap();

    let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
    assert_eq!(
        recorded_approval_versions(&mut admin).await,
        vec![("core/authz".to_owned(), 8), ("core/db".to_owned(), 15)]
    );
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM core.schema_migrations")
        .fetch_one(&mut admin)
        .await
        .unwrap();
    assert!(table_exists(&mut admin, "core.record_approvals").await);
    assert!(table_exists(&mut admin, "core.record_executions").await);

    let authz_rollback =
        documented_rollback(include_str!("../migrations/0008_record_approvals.sql"));
    let db_rollback = documented_rollback(include_str!(
        "../../stube-db/migrations/0015_record_approvals.sql"
    ));
    let mut tx = admin.begin().await.unwrap();
    sqlx::raw_sql(AssertSqlSafe(authz_rollback))
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::raw_sql(AssertSqlSafe(db_rollback))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        recorded_approval_versions(&mut admin).await,
        Vec::<(String, i32)>::new()
    );
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM core.schema_migrations")
        .fetch_one(&mut admin)
        .await
        .unwrap();
    assert_eq!(after, before - 2);
    assert!(!table_exists(&mut admin, "core.record_approvals").await);
    assert!(!table_exists(&mut admin, "core.record_executions").await);
    let approval_column: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.columns \
         WHERE table_schema = 'core' AND table_name = 'record_crossings' \
           AND column_name = 'approval_id')",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert!(!approval_column);

    let pre = migrate(
        db,
        &[
            core_migrations_until(14),
            stube_identity::migrations(),
            MigrationSource::core("authz", &authz_migrations[..7]),
        ],
    )
    .await
    .unwrap();
    assert_eq!(pre.applied, Vec::<(String, u32)>::new());

    let reapplied = migrate(
        db,
        &[
            core_migrations_until(15),
            stube_identity::migrations(),
            crate::migrations(),
        ],
    )
    .await
    .unwrap();
    assert_eq!(
        reapplied.applied,
        vec![
            ("core/db".to_owned(), 15u32),
            ("core/authz".to_owned(), 8u32),
            ("core/authz".to_owned(), 9u32)
        ]
    );
    assert_eq!(
        recorded_approval_versions(&mut admin).await,
        vec![("core/authz".to_owned(), 8), ("core/db".to_owned(), 15)]
    );
    assert!(table_exists(&mut admin, "core.record_approvals").await);
    assert!(table_exists(&mut admin, "core.record_executions").await);
}

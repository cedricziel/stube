//! The one thing the read-only backup login may change.

use sqlx::{Connection, Executor, PgConnection};
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

const CALL: &str = "SELECT core.record_backup_outcome('ok')";

/// A migrated database for which the backup login existed before the migrations, and an
/// administrator's connection to it. Roles belong to the server, which tests share.
async fn migrated_with_backup_login() -> Result<(TestDb, PgConnection)> {
    let db = TestDb::new().await?;
    let mut admin = PgConnection::connect(db.admin_url()).await?;
    admin
        .execute(
            "DO $$ BEGIN CREATE ROLE stube_backup NOLOGIN BYPASSRLS;
             EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL; END $$",
        )
        .await?;
    migrate(db.db(), &[stube_db::core_migrations()]).await?;
    // Production gives this through pg_read_all_data.
    admin
        .execute("GRANT USAGE ON SCHEMA core TO stube_backup")
        .await?;
    Ok((db, admin))
}

#[tokio::test]
async fn the_backup_login_records_outcomes_and_writes_no_table() -> Result {
    let (_db, mut admin) = migrated_with_backup_login().await?;
    admin.execute("SET ROLE stube_backup").await?;

    admin.execute(CALL).await?;
    admin
        .execute("SELECT core.record_backup_outcome('failed')")
        .await?;

    let writes: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM pg_class WHERE relnamespace <> 'pg_catalog'::regnamespace
           AND relkind IN ('r','p','v','f')
           AND (has_table_privilege(oid, 'INSERT,UPDATE,DELETE,TRUNCATE,TRIGGER')
             OR has_any_column_privilege(oid, 'INSERT,UPDATE')))",
    )
    .fetch_one(&mut admin)
    .await?;
    assert!(!writes);
    assert!(
        admin
            .execute("UPDATE core.backup_status SET last_outcome = 'ok'")
            .await
            .is_err()
    );
    admin.execute("RESET ROLE").await?;
    let (rows, outcome, succeeded): (i64, String, bool) = sqlx::query_as(
        "SELECT count(*), min(last_outcome), bool_and(last_success_at < last_attempt_at)
           FROM core.backup_status",
    )
    .fetch_one(&mut admin)
    .await?;
    assert_eq!((rows, outcome.as_str(), succeeded), (1, "failed", true));
    Ok(())
}

#[tokio::test]
async fn an_unknown_outcome_is_refused() -> Result {
    let (_db, mut admin) = migrated_with_backup_login().await?;
    admin.execute("SET ROLE stube_backup").await?;

    for outcome in ["'gone'", "NULL"] {
        let call = format!("SELECT core.record_backup_outcome({outcome})");
        assert!(
            admin.execute(sqlx::AssertSqlSafe(call)).await.is_err(),
            "{outcome}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_role_without_the_grant_cannot_record() -> Result {
    let (_db, mut admin) = migrated_with_backup_login().await?;
    let stranger = format!("stube_stranger_{}", uuid::Uuid::now_v7().simple());
    for statement in [
        format!("CREATE ROLE {stranger} NOLOGIN"),
        format!("GRANT USAGE ON SCHEMA core TO {stranger}"),
        format!("SET ROLE {stranger}"),
    ] {
        admin.execute(sqlx::AssertSqlSafe(statement)).await?;
    }

    let refused = admin.execute(CALL).await;

    for statement in [
        "RESET ROLE".to_owned(),
        format!("DROP OWNED BY {stranger}"),
        format!("DROP ROLE {stranger}"),
    ] {
        admin.execute(sqlx::AssertSqlSafe(statement)).await?;
    }
    let message = refused.expect_err("the call was admitted").to_string();
    assert!(message.contains("record_backup_outcome"), "{message}");
    Ok(())
}

#[tokio::test]
async fn recording_leaves_the_callers_binding_as_it_was() -> Result {
    let (_db, mut admin) = migrated_with_backup_login().await?;
    let mut tx = admin.begin().await?;
    tx.execute("SELECT set_config('stube.household_id', 'kept', true)")
        .await?;

    tx.execute(CALL).await?;

    let bound: (String, String) = sqlx::query_as(
        "SELECT current_setting('stube.household_id', true), \
                coalesce(current_setting('stube.scope', true), '')",
    )
    .fetch_one(&mut *tx)
    .await?;
    assert_eq!(bound, ("kept".to_owned(), String::new()));
    Ok(())
}

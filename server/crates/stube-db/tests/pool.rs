//! The pool and the test database harness.

use sqlx::Connection;
use stube_db::testing::TestDb;

#[tokio::test]
async fn test_db_connects_as_non_superuser_without_temp() {
    let test_db = TestDb::new().await.unwrap();
    let pool = test_db.db().pool();

    let (superuser, bypass_rls): (bool, bool) =
        sqlx::query_as("SELECT rolsuper, rolbypassrls FROM pg_roles WHERE rolname = current_user")
            .fetch_one(pool)
            .await
            .unwrap();
    let temp: bool = sqlx::query_scalar(
        "SELECT has_database_privilege(current_user, current_database(), 'TEMP')",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let timeout: String = sqlx::query_scalar("SHOW statement_timeout")
        .fetch_one(pool)
        .await
        .unwrap();

    assert!(!superuser && !bypass_rls);
    assert!(!temp);
    assert_eq!(timeout, "30s");
    let err = sqlx::query("CREATE TEMP TABLE t (x int)")
        .execute(pool)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("permission denied"), "{err}");
}

#[tokio::test]
async fn released_connection_forgets_session_settings() {
    let test_db = TestDb::with_max_connections(1).await.unwrap();
    let pool = test_db.db().pool();

    let mut conn = pool.acquire().await.unwrap();
    sqlx::query("SET application_name = 'leaked'")
        .execute(&mut *conn)
        .await
        .unwrap();
    drop(conn);

    let name: String = sqlx::query_scalar("SHOW application_name")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_ne!(name, "leaked");
}

#[tokio::test]
async fn released_connection_releases_advisory_locks() {
    let test_db = TestDb::with_max_connections(1).await.unwrap();
    let pool = test_db.db().pool();

    let mut conn = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(42)")
        .execute(&mut *conn)
        .await
        .unwrap();
    drop(conn);
    // Let the pool run the release hook on the returned connection.
    pool.acquire().await.unwrap();

    let mut other = sqlx::PgConnection::connect(test_db.url()).await.unwrap();
    let free: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock(42)")
        .fetch_one(&mut other)
        .await
        .unwrap();
    assert!(free);
}

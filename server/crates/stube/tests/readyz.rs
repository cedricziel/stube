//! `/readyz` against a real database: ready only after startup, not while migrations
//! wait, and not once the database is gone.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

mod common;

use std::time::Duration;

use common::{closed_port, get, spawn, wait_for};
use stube_db::testing::TestDb;
use stube_sdk::db::sqlx::{self, Connection as _};

fn status(response: &str) -> &str {
    response.split(' ').nth(1).unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn ready_after_startup() {
    let db = TestDb::new().await.unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let mut server = spawn(&addr, Some(db.url()), "30s");

    let ready = wait_for(&addr, "/readyz", Duration::from_secs(60), |r| {
        status(r) == "200"
    });

    assert!(ready.contains(r#"{"status":"ready"}"#), "{ready}");
    let discovery = get(&addr, "/.well-known/stube").unwrap();
    assert_eq!(status(&discovery), "200", "{discovery}");
    let exit = server.terminate(Duration::from_secs(10));
    assert!(exit.is_some_and(|s| s.success()), "{exit:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn not_ready_while_migrating() {
    let db = TestDb::new().await.unwrap();
    // Hold the migration lock, so the server waits in front of its migrations.
    let mut lock = db.db().pool().acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(0x0053_5455_4245_i64)
        .execute(&mut *lock)
        .await
        .unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let _server = spawn(&addr, Some(db.url()), "30s");

    let pending = wait_for(&addr, "/readyz", Duration::from_secs(60), |r| {
        r.contains(r#""database":"ok""#)
    });

    assert_eq!(status(&pending), "503", "{pending}");
    assert!(pending.contains("urn:stube:problem:not-ready"), "{pending}");
    assert!(pending.contains(r#""migrations":"pending""#), "{pending}");
    drop(lock);
    wait_for(&addr, "/readyz", Duration::from_secs(60), |r| {
        status(r) == "200"
    });
}

/// A new subscriber starts at the newest event. A server that is ready before its
/// subscribers are registered would never deliver what a person did in between.
#[tokio::test(flavor = "multi_thread")]
async fn not_ready_before_event_subscribers_are_registered() {
    let db = TestDb::new().await.unwrap();
    let migrations = [stube_db::core_migrations(), stube_jobs::migrations()];
    stube_db::migrate::migrate(db.db(), &migrations)
        .await
        .unwrap();
    // Registration waits for this lock; nothing before it in the startup does.
    let mut lock = db.db().pool().begin().await.unwrap();
    sqlx::query("LOCK TABLE core.event_subscriptions IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let _server = spawn(&addr, Some(db.url()), "30s");

    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE NOT granted \
             AND relation = 'core.event_subscriptions'::regclass)",
        )
        .fetch_one(db.db().pool())
        .await
        .unwrap();
        if waiting {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the server never registered its subscribers"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // Long enough for a server that does not wait for the registration to become ready.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let pending = get(&addr, "/readyz").unwrap();
    assert_eq!(status(&pending), "503", "{pending}");
    lock.rollback().await.unwrap();
    wait_for(&addr, "/readyz", Duration::from_secs(60), |r| {
        status(r) == "200"
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn not_ready_when_database_stops() {
    let db = TestDb::new().await.unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let _server = spawn(&addr, Some(db.url()), "30s");
    wait_for(&addr, "/readyz", Duration::from_secs(60), |r| {
        status(r) == "200"
    });

    // The database goes away: no new connections, existing ones are ended.
    // From the server's `postgres` database: a session cannot lock out its own.
    let mut server_admin = url::Url::parse(db.admin_url()).unwrap();
    let name = server_admin.path().trim_start_matches('/').to_owned();
    server_admin.set_path("/postgres");
    let mut admin = sqlx::PgConnection::connect(server_admin.as_str())
        .await
        .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "ALTER DATABASE \"{name}\" ALLOW_CONNECTIONS false"
    )))
    .execute(&mut admin)
    .await
    .unwrap();
    sqlx::query("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = $1")
        .bind(&name)
        .execute(&mut admin)
        .await
        .unwrap();

    // After the 1 s probe cache expires.
    let failing = wait_for(&addr, "/readyz", Duration::from_secs(10), |r| {
        status(r) == "503"
    });
    assert!(failing.contains(r#""database":"failing""#), "{failing}");
}

#[tokio::test(flavor = "multi_thread")]
async fn ready_server_registered_the_declared_recurring_jobs() {
    let db = TestDb::new().await.unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let _server = spawn(&addr, Some(db.url()), "30s");
    wait_for(&addr, "/readyz", Duration::from_secs(60), |r| {
        status(r) == "200"
    });

    let mut tx = db.db().instance_tx().await.unwrap();
    let schedules: Vec<(String, String, bool)> =
        sqlx::query_as("SELECT name, module, enabled FROM core.job_schedules ORDER BY name")
            .fetch_all(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();

    let registered =
        |name: &str, module: &str| schedules.contains(&(name.to_owned(), module.to_owned(), true));
    assert!(registered("core.export-expiry", "core"), "{schedules:?}");
    assert!(
        registered("core.blobs.expire-uploads", "core"),
        "{schedules:?}"
    );
    #[cfg(feature = "files")]
    assert!(
        registered("files.trash-retention", "files"),
        "{schedules:?}"
    );
}

//! `/readyz` against a real database: ready only after startup, not while migrations
//! wait, and not once the database is gone.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

mod common;

use std::time::Duration;

use common::{Killed, closed_port, get, server, wait_for};
use stube_db::testing::TestDb;
use stube_sdk::db::sqlx::{self, Connection as _};

fn status(response: &str) -> &str {
    response.split(' ').nth(1).unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn ready_after_startup() {
    let db = TestDb::new().await.unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let _server = Killed(server(&addr, Some(db.url()), "30s").spawn().unwrap());

    let ready = wait_for(&addr, "/readyz", Duration::from_secs(60), |r| {
        status(r) == "200"
    });

    assert!(ready.contains(r#"{"status":"ready"}"#), "{ready}");
    let discovery = get(&addr, "/.well-known/stube").unwrap();
    assert_eq!(status(&discovery), "200", "{discovery}");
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
    let _server = Killed(server(&addr, Some(db.url()), "30s").spawn().unwrap());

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

#[tokio::test(flavor = "multi_thread")]
async fn not_ready_when_database_stops() {
    let db = TestDb::new().await.unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let _server = Killed(server(&addr, Some(db.url()), "30s").spawn().unwrap());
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

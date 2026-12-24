//! The upload expiry runs in a server whose configuration says nothing about its queue,
//! as in every installation from before the job existed.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use std::time::Duration;

use inprocess::{base_env, serve, sources};
use net::closed_port;
use stube::server;
use stube_blobs::expiry::EXPIRE_UPLOADS_JOB;
use stube_db::testing::TestDb;
use stube_sdk::db::sqlx;

/// Starts a server with `extra` configuration, makes the job due and waits for it.
async fn runs_the_job_with(extra: &[(&'static str, &str)]) {
    let test_db = TestDb::new().await.unwrap();
    let data = tempfile::tempdir().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let mut env = base_env(&test_db, &addr);
    env.extend(extra.iter().map(|(key, value)| (*key, (*value).to_owned())));
    let running = serve(
        server::load(&sources(&env, &data), vec![]).unwrap(),
        axum::Router::new(),
    );
    running.wait_ready(&addr).await;

    let mut tx = test_db.db().instance_tx().await.unwrap();
    let due = sqlx::query("UPDATE core.job_schedules SET next_run_at = now() WHERE name = $1")
        .bind(EXPIRE_UPLOADS_JOB)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(due.rows_affected(), 1);

    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let mut tx = test_db.db().instance_tx().await.unwrap();
            let state: Option<String> = sqlx::query_scalar(
                "SELECT state::text FROM core.jobs WHERE kind = $1 AND queue = 'core-uploads'",
            )
            .bind(EXPIRE_UPLOADS_JOB)
            .fetch_optional(tx.conn())
            .await
            .unwrap();
            tx.rollback().await.unwrap();
            if state.as_deref() == Some("succeeded") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    running.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn it_runs_without_any_queue_configuration() {
    runs_the_job_with(&[]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn it_runs_when_only_other_queues_are_configured() {
    runs_the_job_with(&[
        ("STUBE_JOBS__QUEUES__DEFAULT__CONCURRENCY", "2"),
        ("STUBE_JOBS__QUEUES__DEFAULT__RUN_IN", "worker"),
    ])
    .await;
}

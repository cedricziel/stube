//! The shipped server cleans up its finished jobs every hour (jobs-and-events task 5.4).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use std::time::Duration;

use inprocess::{base_env, serve, sources};
use net::closed_port;
use stube::server;
use stube_db::testing::TestDb;
use stube_jobs::prune::KIND;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{JobKind, RecurringJob};

#[test]
fn the_shipped_core_prunes_every_hour() {
    let contributions = server::contributions_for(Vec::new()).unwrap();

    assert!(contributions.get::<JobKind>().any(|(_, k)| k.kind == KIND));
    assert!(
        contributions
            .get::<RecurringJob>()
            .any(|(_, job)| job.kind == KIND && job.cron == "37 * * * *" && !job.per_household)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_due_run_deletes_old_finished_jobs_and_audit_entries() {
    let test_db = TestDb::new().await.unwrap();
    let data = tempfile::tempdir().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let env = base_env(&test_db, &addr);
    let running = serve(
        server::load(&sources(&env, &data), vec![]).unwrap(),
        axum::Router::new(),
    );
    running.wait_ready(&addr).await;

    let mut tx = test_db.db().instance_tx().await.unwrap();
    for statement in [
        "INSERT INTO core.jobs (id, queue, kind, module, payload, state, finished_at) \
         SELECT gen_random_uuid(), 'default', 'core.test', 'core', '{}', 'succeeded', \
                now() - make_interval(days => days) FROM unnest(ARRAY[6, 8]) AS days",
        "INSERT INTO core.instance_audit \
           (id, occurred_at, account_id, module_id, action, object_id, details) \
         SELECT gen_random_uuid(), now() - make_interval(days => days), gen_random_uuid(), \
                'files', 'x', 'y', '{}' FROM unnest(ARRAY[364, 366]) AS days",
    ] {
        sqlx::query(statement).execute(tx.conn()).await.unwrap();
    }
    let due = sqlx::query("UPDATE core.job_schedules SET next_run_at = now() WHERE name = $1")
        .bind(KIND)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(due.rows_affected(), 1);

    let left = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let mut tx = test_db.db().instance_tx().await.unwrap();
            let (done, jobs, entries): (bool, i64, i64) = sqlx::query_as(
                "SELECT EXISTS (SELECT 1 FROM core.jobs WHERE kind = $1 AND state = 'succeeded'), \
                        (SELECT count(*) FROM core.jobs WHERE kind = 'core.test'), \
                        (SELECT count(*) FROM core.instance_audit)",
            )
            .bind(KIND)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.rollback().await.unwrap();
            if done {
                break (jobs, entries);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(left, (1, 1));
    running.shutdown().await.unwrap();
}

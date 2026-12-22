//! The server and `stube worker` remove a purged module's jobs (jobs-and-events task 15.2).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use std::time::Duration;

use inprocess::{base_env, serve, sources, wait_ready};
use net::closed_port;
use stube::server;
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_jobs::enqueue_instance_in;
use stube_jobs::module_purge::{KIND, SUBSCRIBER};
use stube_sdk::db::sqlx;
use stube_sdk::events::EventSubscriber;
use stube_sdk::jobs::{EnqueueRequest, JobKind};

#[test]
fn the_shipped_core_removes_the_jobs_of_a_purged_module() {
    let contributions = server::contributions_for(Vec::new()).unwrap();

    assert!(
        contributions
            .get::<EventSubscriber>()
            .any(|(_, subscriber)| subscriber.name == SUBSCRIBER
                && subscriber.patterns == ["dev.stube.core.module.purged"])
    );
    assert!(
        contributions
            .get::<JobKind>()
            .any(|(_, job)| job.kind == KIND)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worker_removes_the_jobs_of_a_purged_module() {
    let test_db = TestDb::new().await.unwrap();
    let data = tempfile::tempdir().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let config = sources(&base_env(&test_db, &addr), &data);
    let load = || server::load(&config, Vec::new()).unwrap();
    // The server migrates; the worker expects a current schema.
    let running = serve(load(), axum::Router::new());
    wait_ready(&addr).await;
    running.shutdown().await.unwrap();

    let db = test_db.db().clone();
    let household = Households::new(db.clone()).create("A").await.unwrap().id;
    let loaded = load();
    let payload = serde_json::json!({
        "household": household,
        "module": "photos",
        "before": "2999-01-01T00:00:00Z",
        "position": null,
    });
    let mut tx = db.instance_tx().await.unwrap();
    enqueue_instance_in(
        tx.conn(),
        loaded.kinds(),
        EnqueueRequest::new(KIND, payload.to_string()),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let worker = stube::worker::Worker {
        queues: vec!["default".into()],
        concurrency: Some(1),
    };
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let serving = stube::worker::serve(loaded, &worker, async move {
        let _ = stopped.await;
    });
    let (served, ()) = tokio::join!(serving, async {
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let mut tx = db.instance_tx().await.unwrap();
                let state: String =
                    sqlx::query_scalar("SELECT state::text FROM core.jobs WHERE kind = $1")
                        .bind(KIND)
                        .fetch_one(tx.conn())
                        .await
                        .unwrap();
                tx.rollback().await.unwrap();
                if state == "succeeded" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        let _ = stop.send(());
    });
    served.unwrap();
}

//! `stube worker` on the default queue runs the module purge, as the server does.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use std::time::Duration;

use inprocess::{base_env, serve, sources, wait_ready};
use net::closed_port;
use stube::module_purge::PURGE_JOB;
use stube::server;
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_jobs::ModuleJobs;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{EnqueueRequest, Jobs as _};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{CORE_ID, Capability, Manifest, Module};

/// A module without tables or hooks.
struct Notes;

impl Module for Notes {
    fn manifest(&self) -> Manifest {
        Manifest::new("notes", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db])
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worker_runs_the_module_purge() {
    let test_db = TestDb::new().await.unwrap();
    let data = tempfile::tempdir().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let mut env = base_env(&test_db, &addr);
    env.push(("STUBE_MODULES__NOTES__ENABLED", "false".to_owned()));
    let config = sources(&env, &data);
    let load = || server::load(&config, vec![Box::new(Notes)]).unwrap();
    // The server migrates; the worker expects a current schema.
    let running = serve(load(), axum::Router::new());
    wait_ready(&addr).await;
    running.shutdown().await.unwrap();

    let db = test_db.db().clone();
    let household = Households::new(db.clone()).create("A").await.unwrap().id;
    let loaded = load();
    let mut tx = ModuleTxSource::core(db.clone())
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap();
    ModuleJobs::new(CORE_ID, loaded.kinds().clone())
        .enqueue(
            &mut tx,
            EnqueueRequest::new(PURGE_JOB, r#"{"module":"notes"}"#.to_owned()),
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
                        .bind(PURGE_JOB)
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

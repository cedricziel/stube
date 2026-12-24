//! `stube worker` on the default queue runs the module purge, as the server does.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use std::time::Duration;

use inprocess::{base_env, serve, sources};
use net::closed_port;
use stube::module_purge::PURGE_JOB;
use stube::server;
use stube_db::ModuleTxSource;
use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_jobs::ModuleJobs;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{EnqueueRequest, Jobs as _};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{CORE_ID, Capability, HouseholdId, Manifest, Migration, Module};

/// A module with one table and no hooks.
struct Notes;

impl Module for Notes {
    fn manifest(&self) -> Manifest {
        Manifest::new("notes", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db])
    }

    fn migrations(&self) -> &'static [Migration] {
        &[Migration {
            version: 1,
            name: "notes",
            sql: "CREATE TABLE tags (household_id uuid NOT NULL, name text NOT NULL); \
                  SELECT core.enable_tenant_isolation('tags');",
        }]
    }
}

/// The rows of `notes` the household has.
async fn tags(db: &stube_db::Db, household: HouseholdId) -> i64 {
    let mut tx = ModuleTxSource::new(db.clone(), "notes")
        .unwrap()
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap();
    let count = sqlx::query_scalar("SELECT count(*) FROM tags")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    count
}

/// Stores the household's own choice to turn `notes` off: the instance setting alone
/// does not let a purge delete anything.
async fn turn_off(db: &stube_db::Db, household: HouseholdId) {
    let store = HouseholdModulesStore::new(
        db.clone(),
        [ModuleAvailability {
            id: "notes".to_owned(),
            default_enabled: true,
            instance_enabled: false,
        }],
    );
    let mut tx = ModuleTxSource::core(db.clone())
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap();
    store.set(&mut tx, "notes", false, None).await.unwrap();
    store.commit(tx).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worker_runs_the_module_purge() {
    let test_db = TestDb::new().await.unwrap();
    let data = tempfile::tempdir().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let mut env = base_env(&test_db, &addr);
    let load =
        |env: &[(&str, String)]| server::load(&sources(env, &data), vec![Box::new(Notes)]).unwrap();
    // The server migrates, with `notes` on so that it has its table; the worker expects a
    // current schema.
    let running = serve(load(&env), axum::Router::new());
    running.wait_ready(&addr).await;
    running.shutdown().await.unwrap();

    let db = test_db.db().clone();
    let household = Households::new(db.clone()).create("A").await.unwrap().id;
    let mut tx = ModuleTxSource::new(db.clone(), "notes")
        .unwrap()
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap();
    sqlx::query("INSERT INTO tags (household_id, name) VALUES ($1, 'home')")
        .bind(household)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    turn_off(&db, household).await;
    env.push(("STUBE_MODULES__NOTES__ENABLED", "false".to_owned()));
    let loaded = load(&env);
    // The upload expiry is the server's: this worker must never claim it.
    let expiry = stube_blobs::expiry::EXPIRE_UPLOADS_JOB;
    assert!(!loaded.kinds().kinds_on("default").contains_key(expiry));
    assert!(
        loaded
            .kinds()
            .kinds_on(stube_blobs::expiry::QUEUE)
            .contains_key(expiry)
    );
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
    assert_eq!(tags(&db, household).await, 0);
    let mut tx = db.instance_tx().await.unwrap();
    let purged: Vec<String> = sqlx::query_scalar(
        "SELECT envelope->'data'->>'module' FROM core.events \
         WHERE type = 'dev.stube.core.module.purged'",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(purged, ["notes"]);
}

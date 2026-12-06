//! The jobs runtime in the server process (jobs-and-events group 7).
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "common/worker.rs"]
mod worker;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use stube::server;
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_sdk::db::sqlx::{self, Connection as _};
use stube_sdk::jobs::{EnqueueRequest, JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::scope::TxScope;
use stube_sdk::{BoxFuture, Capability, Contributions, Manifest, Module, ModuleCtx, ModuleError};
use tempfile::TempDir;

use inprocess::{base_env, serve, sources, wait_ready};
use net::closed_port;
use worker::work;

struct Done;

impl JobHandler for Done {
    fn run(&self, _ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        Box::pin(async { JobOutcome::Done })
    }
}

/// A module with one job kind on the default queue and one on `ml`; it keeps its
/// context so the test can enqueue through it.
struct Files {
    ctx: Arc<Mutex<Option<ModuleCtx>>>,
}

impl Module for Files {
    fn manifest(&self) -> Manifest {
        Manifest::new("files", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db, Capability::Jobs])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions
            .add(JobKind::new("files.thumbnail", Arc::new(Done)))
            .add(JobKind::new("files.embed", Arc::new(Done)).queue("ml"));
        Ok(())
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        *self.ctx.lock().unwrap_or_else(PoisonError::into_inner) = Some(ctx);
        Box::pin(async { Ok(()) })
    }
}

async fn states(db: &TestDb) -> Vec<(String, String)> {
    let mut conn = sqlx::PgConnection::connect(db.admin_url()).await.unwrap();
    sqlx::query_as("SELECT kind, state::text FROM core.jobs ORDER BY kind")
        .fetch_all(&mut conn)
        .await
        .unwrap()
}

#[tokio::test]
async fn server_does_not_claim_worker_queues() {
    let db = TestDb::new().await.unwrap();
    let ctx = Arc::default();
    let modules: Vec<Box<dyn Module>> = vec![Box::new(Files {
        ctx: Arc::clone(&ctx),
    })];
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let mut env = base_env(&db, &addr);
    env.push(("STUBE_JOBS__QUEUES__ML__RUN_IN", "worker".to_owned()));
    let loaded = server::load(&sources(&env, &dir), modules).unwrap();
    let running = serve(loaded, axum::Router::new());
    wait_ready(&addr).await;

    let household = Households::new(db.db().clone())
        .create("A")
        .await
        .unwrap()
        .id;
    let ctx = ctx
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap();
    let mut tx = ctx
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap();
    for kind in ["files.thumbnail", "files.embed"] {
        ctx.jobs()
            .unwrap()
            .enqueue(&mut tx, EnqueueRequest::new(kind, "{}"))
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = states(&db).await;
    while seen[1].1 != "succeeded" && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(100)).await;
        seen = states(&db).await;
    }
    // Long enough for the server to have claimed `ml` too if it ran that queue.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let seen = states(&db).await;
    running.shutdown().await.unwrap();

    assert_eq!(
        seen,
        [
            ("files.embed".to_owned(), "pending".to_owned()),
            ("files.thumbnail".to_owned(), "succeeded".to_owned()),
        ]
    );
}

/// Enqueues one job of each of `kinds` in a new household through `ctx`.
async fn enqueue(db: &TestDb, ctx: &Arc<Mutex<Option<ModuleCtx>>>, kinds: &[&str]) {
    let household = Households::new(db.db().clone())
        .create("A")
        .await
        .unwrap()
        .id;
    let ctx = ctx
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap();
    let mut tx = ctx
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap();
    for kind in kinds {
        ctx.jobs()
            .unwrap()
            .enqueue(&mut tx, EnqueueRequest::new(*kind, "{}"))
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn worker_claims_only_named_queues() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let mut env = base_env(&db, &addr);
    // The server claims neither queue.
    env.push(("STUBE_JOBS__QUEUES__ML__RUN_IN", "worker".to_owned()));
    env.push(("STUBE_JOBS__QUEUES__DEFAULT__RUN_IN", "worker".to_owned()));
    let files = || -> (Arc<Mutex<Option<ModuleCtx>>>, Vec<Box<dyn Module>>) {
        let ctx = Arc::default();
        let modules: Vec<Box<dyn Module>> = vec![Box::new(Files {
            ctx: Arc::clone(&ctx),
        })];
        (ctx, modules)
    };

    // Before the server migrated the database, a worker refuses to start.
    let (_, modules) = files();
    let loaded = server::load(&sources(&env, &dir), modules).unwrap();
    let refused = work(loaded, &["ml"]).shutdown().await.unwrap_err();
    assert!(refused.to_string().contains("pending migrations"), "{refused}");

    let (ctx, modules) = files();
    let loaded = server::load(&sources(&env, &dir), modules).unwrap();
    let running = serve(loaded, axum::Router::new());
    wait_ready(&addr).await;
    enqueue(&db, &ctx, &["files.thumbnail", "files.embed"]).await;

    let (_, modules) = files();
    let loaded = server::load(&sources(&env, &dir), modules).unwrap();
    let worker = work(loaded, &["ml"]);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = states(&db).await;
    while seen[0].1 != "succeeded" && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(100)).await;
        seen = states(&db).await;
    }
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let seen = states(&db).await;
    worker.shutdown().await.unwrap();
    running.shutdown().await.unwrap();

    assert_eq!(
        seen,
        [
            ("files.embed".to_owned(), "succeeded".to_owned()),
            ("files.thumbnail".to_owned(), "pending".to_owned()),
        ]
    );
}

//! Cancellation (task 5.3).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{Done, Fixture, FnHandler};
use stube_jobs::KindRegistry;
use stube_jobs::runner::{Running, finish, run_queue};
use stube_sdk::HouseholdId;
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobError, JobId, JobKind, JobOutcome, Jobs};
use tokio::sync::watch;

async fn cancel(
    fx: &Fixture,
    module: &'static str,
    household: HouseholdId,
    id: JobId,
) -> Result<(), JobError> {
    let mut tx = fx.tx(module, household).await;
    let result = fx.jobs(module).cancel(&mut tx, id).await;
    tx.commit().await.unwrap();
    result
}

async fn code(fx: &Fixture, id: JobId) -> Option<String> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let code = sqlx::query_scalar("SELECT error_code FROM core.jobs WHERE id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    code
}

#[tokio::test]
async fn cancel_pending_job_never_runs() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    let mut tx = fx.tx("files", a).await;
    let scheduled = fx
        .jobs("files")
        .enqueue(&mut tx, EnqueueRequest::new("files.thumbnail", "{}"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    cancel(&fx, "files", a, scheduled).await.unwrap();
    let pending = fx.pending("files", a, "files.thumbnail").await;

    // Another module, or another household, cannot see the job.
    assert_eq!(
        cancel(&fx, "photos", a, pending).await,
        Err(JobError::NotFound)
    );
    assert_eq!(
        cancel(&fx, "files", b, pending).await,
        Err(JobError::NotFound)
    );
    cancel(&fx, "files", a, pending).await.unwrap();
    // Cancelling again changes nothing.
    cancel(&fx, "files", a, pending).await.unwrap();

    assert_eq!(fx.claim_one("default").await, None);
    for id in [scheduled, pending] {
        assert_eq!(fx.job(id).await.0, "cancelled");
        assert_eq!(code(&fx, id).await.as_deref(), Some("cancelled"));
    }
}

#[tokio::test]
async fn cancel_running_job_ends_cancelled_at_a_heartbeat() {
    // A heartbeat every 4 s, so a slow machine has 8 s to spare before the lease ends.
    let lease = Duration::from_secs(12);
    let mut registry = KindRegistry::default();
    registry.register(
        "files",
        JobKind::new(
            "files.thumbnail",
            Arc::new(FnHandler(|ctx: stube_sdk::jobs::JobCtx, _payload| {
                let fut: stube_sdk::BoxFuture<'static, JobOutcome> = Box::pin(async move {
                    ctx.cancelled().await;
                    JobOutcome::Retry {
                        after: None,
                        code: ErrorCode::new("stopped").unwrap(),
                    }
                });
                fut
            })),
        )
        .lease(lease),
    );
    let fx = Fixture::from_registry(5, registry).await;
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.thumbnail").await;
    let (stop, stopped) = watch::channel(false);
    let worker = tokio::spawn(run_queue(
        fx.db().clone(),
        Arc::clone(&fx.registry),
        stube_jobs::metrics::JobMetrics::default(),
        "default".into(),
        1,
        Arc::new(Running::default()),
        stopped,
    ));
    while fx.job(id).await.0 != "running" {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    cancel(&fx, "files", a, id).await.unwrap();
    let asked = tokio::time::Instant::now();
    while fx.job(id).await.0 == "running" {
        // The handler stops only when it hears of the cancel, and heartbeats go on until then.
        assert!(asked.elapsed() < lease, "still running");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    stop.send(true).unwrap();
    worker.await.unwrap();
    assert_eq!(fx.job(id).await.0, "cancelled");
    assert_eq!(code(&fx, id).await.as_deref(), Some("cancelled"));
}

#[tokio::test]
async fn done_racing_cancel_stays_succeeded() {
    let mut registry = KindRegistry::default();
    registry.register("files", JobKind::new("files.thumbnail", Arc::new(Done)));
    let fx = Fixture::from_registry(5, registry).await;
    let a = fx.household("A").await;
    let done = fx.pending("files", a, "files.thumbnail").await;
    let failed = fx.pending("files", a, "files.thumbnail").await;
    let jobs = fx.claim("default", 2).await;
    cancel(&fx, "files", a, done).await.unwrap();
    cancel(&fx, "files", a, failed).await.unwrap();

    let mut tx = fx.db().instance_tx().await.unwrap();
    for job in &jobs {
        let outcome = if job.id == done {
            JobOutcome::Done
        } else {
            JobOutcome::Retry {
                after: None,
                code: ErrorCode::new("stopped").unwrap(),
            }
        };
        assert!(finish(tx.conn(), job, &outcome).await.unwrap());
    }
    tx.commit().await.unwrap();

    assert_eq!(fx.job(done).await.0, "succeeded");
    assert_eq!(fx.job(failed).await.0, "cancelled");
    assert_eq!(code(&fx, failed).await.as_deref(), Some("cancelled"));
}

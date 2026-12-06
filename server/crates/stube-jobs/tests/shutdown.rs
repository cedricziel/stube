//! Graceful shutdown (task 7.3).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{Fixture, FnHandler};
use stube_jobs::KindRegistry;
use stube_jobs::metrics::JobMetrics;
use stube_jobs::runner::run_queue;
use stube_sdk::jobs::{JobCtx, JobKind, JobOutcome};
use tokio::sync::watch;

/// A registry whose `files.work` handler runs `body` after being cancelled.
fn registry(ignores_cancel: bool) -> KindRegistry {
    let mut registry = KindRegistry::default();
    registry.register(
        "files",
        JobKind::new(
            "files.work",
            Arc::new(FnHandler(move |ctx: JobCtx, _payload| {
                let fut: stube_sdk::BoxFuture<'static, JobOutcome> = Box::pin(async move {
                    if ignores_cancel {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                    } else {
                        ctx.cancelled().await;
                        // Wraps up its current step, then finishes.
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                    JobOutcome::Done
                });
                fut
            })),
        ),
    );
    registry
}

async fn run_until_stopped(fx: &Fixture, grace: Duration) -> stube_sdk::jobs::JobId {
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.work").await;
    let (stop, stopped) = watch::channel(false);
    let worker = tokio::spawn(run_queue(
        fx.db().clone(),
        Arc::clone(&fx.registry),
        JobMetrics::default(),
        "default".into(),
        1,
        grace,
        stopped,
    ));
    while fx.job(id).await.0 != "running" {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // SIGTERM.
    stop.send(true).unwrap();
    tokio::time::timeout(grace + Duration::from_secs(5), worker)
        .await
        .unwrap()
        .unwrap();
    id
}

#[tokio::test]
async fn sigterm_returns_unfinished_job_to_pending_with_attempt_restored() {
    let fx = Fixture::from_registry(5, registry(true)).await;

    let id = run_until_stopped(&fx, Duration::from_millis(500)).await;

    assert_eq!(fx.job(id).await, ("pending".into(), 0, None));
}

#[tokio::test]
async fn handler_finishing_within_grace_completes_normally() {
    let fx = Fixture::from_registry(5, registry(false)).await;

    let id = run_until_stopped(&fx, Duration::from_secs(3)).await;

    assert_eq!(fx.job(id).await.0, "succeeded");
}

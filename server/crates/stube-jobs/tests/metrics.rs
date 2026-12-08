//! Job metrics (task 5.5).

pub mod common;

use std::sync::Arc;

use common::{Done, Fixture, FnHandler};
use stube_jobs::KindRegistry;
use stube_jobs::metrics::JobMetrics;
use stube_jobs::runner::{Running, run_claimed};
use stube_sdk::SharedMetrics;
use stube_sdk::jobs::{ErrorCode, JobKind, JobOutcome};

#[tokio::test]
async fn job_run_increments_runs_total_with_outcome_label() {
    let mut registry = KindRegistry::default();
    registry.register("files", JobKind::new("files.thumbnail", Arc::new(Done)));
    registry.register(
        "files",
        JobKind::new(
            "files.exif",
            Arc::new(FnHandler(|_ctx, _payload| {
                let fut: stube_sdk::BoxFuture<'static, JobOutcome> = Box::pin(async {
                    JobOutcome::Retry {
                        after: None,
                        code: ErrorCode::new("exif-unreadable").unwrap(),
                    }
                });
                fut
            })),
        ),
    );
    let fx = Fixture::from_registry(5, registry).await;
    let a = fx.household("A").await;
    fx.pending("files", a, "files.thumbnail").await;
    fx.pending("files", a, "files.exif").await;
    let metrics = JobMetrics::default();
    let shared = SharedMetrics::default();
    metrics.register(&shared);

    for job in fx.claim("default", 2).await {
        metrics.observe_claim("default", job.waited);
        let running = Arc::new(Running::default());
        let cancelled = running.begin(job.claim_token);
        run_claimed(
            fx.db().clone(),
            Arc::clone(&fx.registry),
            metrics.clone(),
            job,
            cancelled,
            running,
        )
        .await;
    }
    metrics.refresh_states(fx.db()).await.unwrap();

    let text = shared.encode().unwrap();
    for line in [
        r#"stube_job_runs_total{kind="files.thumbnail",outcome="done"} 1"#,
        r#"stube_job_runs_total{kind="files.exif",outcome="retry"} 1"#,
        r#"stube_jobs{queue="default",state="succeeded"} 1"#,
        r#"stube_jobs{queue="default",state="scheduled"} 1"#,
        r#"stube_jobs{queue="default",state="running"} 0"#,
        r#"stube_job_claim_latency_seconds_count{queue="default"} 2"#,
    ] {
        assert!(text.contains(line), "missing {line}:\n{text}");
    }
}

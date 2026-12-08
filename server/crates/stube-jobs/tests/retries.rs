//! Retries (task 5.1): exponential backoff with jitter, error codes only.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{Done, Fixture, FnHandler};
use stube_jobs::KindRegistry;
use stube_jobs::runner::{Running, finish, retry_delay, run_claimed};
use stube_sdk::jobs::{ErrorCode, JobKind, JobOutcome};

#[test]
fn backoff_delay_within_half_to_full_of_capped_exponential() {
    for attempt in 1..=40 {
        let exponential = 10 * 2_u64.pow(u32::try_from(attempt - 1).unwrap().min(12));
        let capped = Duration::from_secs(exponential.min(3600));
        assert_eq!(
            retry_delay(None, attempt, 0.0),
            capped / 2,
            "jitter's lower end"
        );
        for step in 0..=1000 {
            let unit = f64::from(step) / 1000.0;
            let delay = retry_delay(None, attempt, unit);
            assert!(
                delay >= capped / 2 && delay <= capped,
                "attempt {attempt}, unit {unit}: {delay:?} not in [{:?}, {capped:?}]",
                capped / 2
            );
        }
    }
    // A handler's own delay is jittered the same way, and capped at a day.
    let asked = Duration::from_secs(100);
    assert_eq!(retry_delay(Some(asked), 1, 0.0), asked / 2);
    assert!(retry_delay(Some(Duration::MAX), 1, 1.0) <= Duration::from_secs(86_400));
}

fn retry() -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new("exif-unreadable").unwrap(),
    }
}

#[tokio::test]
async fn third_failure_scheduled_20_to_40s_later() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.thumbnail").await;

    for attempt in 1..=3 {
        let job = fx.claim("default", 1).await.remove(0);
        assert_eq!(job.attempt, attempt);
        let mut tx = fx.db().instance_tx().await.unwrap();
        assert!(finish(tx.conn(), &job, &retry()).await.unwrap());
        if attempt < 3 {
            sqlx::query("UPDATE core.jobs SET run_at = now() WHERE id = $1")
                .bind(id)
                .execute(tx.conn())
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
        fx.promote().await;
    }

    let mut tx = fx.db().instance_tx().await.unwrap();
    let (state, seconds): (String, f64) = sqlx::query_as(
        "SELECT state::text, extract(epoch FROM run_at - now())::float8 \
         FROM core.jobs WHERE id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "scheduled");
    assert!((19.0..=40.0).contains(&seconds), "{seconds} s");
}

#[tokio::test]
async fn handler_message_never_stored_only_code() {
    let mut registry = KindRegistry::default();
    registry.register("files", JobKind::new("files.thumbnail", Arc::new(Done)));
    registry.register(
        "files",
        JobKind::new(
            "files.exif",
            Arc::new(FnHandler(|ctx: stube_sdk::jobs::JobCtx, _payload| {
                let fut: stube_sdk::BoxFuture<'static, JobOutcome> = Box::pin(async move {
                    tracing::warn!(job.id = %ctx.job_id(), "cannot read holiday.jpg");
                    retry()
                });
                fut
            })),
        ),
    );
    let fx = Fixture::from_registry(5, registry).await;
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.exif").await;
    let job = fx.claim("default", 1).await.remove(0);

    let running = Arc::new(Running::default());

    let cancelled = running.begin(job.claim_token);

    run_claimed(
        fx.db().clone(),
        Arc::clone(&fx.registry),
        stube_jobs::metrics::JobMetrics::default(),
        job,
        cancelled,
        running,
    )
    .await;

    let mut tx = fx.db().instance_tx().await.unwrap();
    let (code, row): (Option<String>, String) =
        sqlx::query_as("SELECT error_code, row_to_json(j)::text FROM core.jobs j WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(code.as_deref(), Some("exif-unreadable"));
    assert!(!row.contains("holiday"), "{row}");
}

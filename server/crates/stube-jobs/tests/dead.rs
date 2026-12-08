//! Dead letters (task 5.2): a job goes `dead` at its attempt limit, at once on a
//! permanent failure, and after one attempt when its payload does not deserialize.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::Arc;

use common::{Done, Fixture};
use stube_jobs::KindRegistry;
use stube_jobs::runner::{Running, finish, run_claimed};
use stube_sdk::jobs::{ErrorCode, JobId, JobKind, JobOutcome, JobPayload, typed_handler};

async fn outcome_of_one_attempt(fx: &Fixture, outcome: &JobOutcome) {
    let job = fx.claim("default", 1).await.remove(0);
    let mut tx = fx.db().instance_tx().await.unwrap();
    assert!(finish(tx.conn(), &job, outcome).await.unwrap());
    // Due again at once, so the next round can claim it.
    sqlx::query("UPDATE core.jobs SET run_at = now() WHERE id = $1")
        .bind(job.id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    fx.promote().await;
}

async fn dead_row(fx: &Fixture, id: JobId) -> (String, i32, Option<String>, bool) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let row = sqlx::query_as(
        "SELECT state::text, attempt, error_code, finished_at IS NOT NULL \
         FROM core.jobs WHERE id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    row
}

#[tokio::test]
async fn tenth_failure_moves_job_to_dead() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.thumbnail").await;
    let retry = JobOutcome::Retry {
        after: None,
        code: ErrorCode::new("exif-unreadable").unwrap(),
    };

    for attempt in 1..=9 {
        outcome_of_one_attempt(&fx, &retry).await;
        assert_eq!(fx.job(id).await.0, "pending", "after attempt {attempt}");
    }
    outcome_of_one_attempt(&fx, &retry).await;

    assert_eq!(
        dead_row(&fx, id).await,
        ("dead".into(), 10, Some("exif-unreadable".into()), true)
    );
}

#[tokio::test]
async fn permanent_failure_skips_retries() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.thumbnail").await;

    outcome_of_one_attempt(
        &fx,
        &JobOutcome::Permanent {
            code: ErrorCode::new("unsupported-format").unwrap(),
        },
    )
    .await;

    assert_eq!(
        dead_row(&fx, id).await,
        ("dead".into(), 1, Some("unsupported-format".into()), true)
    );
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Thumbnail {
    file: String,
}

impl JobPayload for Thumbnail {
    const KIND: &'static str = "files.typed";
}

#[tokio::test]
async fn invalid_payload_dead_after_one_attempt() {
    let mut registry = KindRegistry::default();
    registry.register("files", JobKind::new("files.thumbnail", Arc::new(Done)));
    registry.register(
        "files",
        JobKind::new(
            Thumbnail::KIND,
            typed_handler(|_ctx, _p: Thumbnail| async { JobOutcome::Done }),
        ),
    );
    let fx = Fixture::from_registry(5, registry).await;
    let a = fx.household("A").await;
    // `{}` lacks `file`.
    let id = fx.pending("files", a, Thumbnail::KIND).await;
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

    assert_eq!(
        dead_row(&fx, id).await,
        ("dead".into(), 1, Some("payload-invalid".into()), true)
    );
}

#[tokio::test]
async fn dead_job_publishes_dead_lettered_event_in_same_tx() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.thumbnail").await;
    let job = fx.claim("default", 1).await.remove(0);
    let permanent = JobOutcome::Permanent {
        code: ErrorCode::new("unsupported-format").unwrap(),
    };

    let state = stube_jobs::runner::record(fx.db(), &job, &permanent)
        .await
        .unwrap();
    assert_eq!(state.as_deref(), Some("dead"));

    let mut tx = fx.db().instance_tx().await.unwrap();
    // `xid8`'s low half is the `xid`; the job row's `xmin` is the transaction that last
    // updated it, so equality means the event and the dead state committed together.
    let (household, ty, module, subject, envelope, same_tx): (
        uuid::Uuid,
        String,
        String,
        String,
        serde_json::Value,
        bool,
    ) = sqlx::query_as(
        "SELECT e.household_id, e.type, e.module, e.subject, e.envelope, \
                (e.txid::text::bigint % 4294967296) = j.xmin::text::bigint \
         FROM core.events e, core.jobs j WHERE j.id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(household, a.uuid());
    assert_eq!(ty, "dev.stube.core.job.dead-lettered");
    assert_eq!(module, "core");
    assert_eq!(subject, id.to_string());
    assert_eq!(
        envelope["data"],
        serde_json::json!({
            "kind": "files.thumbnail",
            "queue": "default",
            "attempt": 1,
            "error_code": "unsupported-format",
        })
    );
    assert!(same_tx, "the event and the dead job committed apart");
}

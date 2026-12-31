//! The reaper (D5): a `running` job whose lease expired more than [`GRACE`] ago takes the
//! failure path with `lease-expired`, counting the lost run as an attempt. Each job is
//! recorded in its own transaction, fenced on the claim token it was read with, so one
//! failure neither rolls back nor blocks the others.

use std::time::Duration;

use stube_db::{Db, DbError};
use stube_sdk::jobs::{ErrorCode, JobOutcome};

use crate::metrics::JobMetrics;
use crate::queue::Claimed;
use crate::runner::record;

/// How long past its lease a job may still heartbeat before it is reaped.
pub const GRACE: Duration = Duration::from_secs(5);

/// How long a job whose reaping failed waits before the reaper tries it again.
pub const SET_ASIDE: Duration = Duration::from_secs(60);

/// Jobs examined per round, oldest lease first.
pub const BATCH: i64 = 500;

type ExpiredRow = (
    stube_sdk::jobs::JobId,
    Option<stube_sdk::HouseholdId>,
    String,
    i32,
    i32,
    Option<uuid::Uuid>,
    uuid::Uuid,
);

/// Reaps up to [`BATCH`] expired leases. Returns how many were recorded; failures are
/// logged and counted in `stube_job_reap_errors_total`.
///
/// # Errors
///
/// Reading the expired jobs failed.
pub async fn reap(db: &Db, metrics: &JobMetrics) -> Result<usize, DbError> {
    let mut tx = db.instance_tx().await?;
    let expired: Vec<ExpiredRow> = sqlx::query_as(
        "SELECT id, household_id, kind, attempt, max_attempts, automation_parent, \
                claim_token FROM core.jobs \
         WHERE state = 'running' AND lease_expires_at < now() - make_interval(secs => $1) \
         ORDER BY lease_expires_at, id LIMIT $2",
    )
    .bind(GRACE.as_secs_f64())
    .bind(BATCH)
    .fetch_all(tx.conn())
    .await?;
    tx.commit().await?;

    let outcome = JobOutcome::Retry {
        after: None,
        code: ErrorCode::LEASE_EXPIRED,
    };
    let mut reaped = 0;
    for (id, household, kind, attempt, max_attempts, automation_parent, claim_token) in expired {
        let job = Claimed {
            id,
            household,
            kind,
            payload: String::new(),
            dedup_key: None,
            attempt,
            max_attempts,
            automation_parent,
            claim_token,
            waited: Duration::ZERO,
        };
        match record(db, &job, &outcome).await {
            Ok(state) => {
                if state.is_some() {
                    metrics.record_run(&job.kind, "expired");
                }
                reaped += 1;
            }
            Err(error) => {
                metrics.reap_errors.inc();
                tracing::error!(job.id = %job.id, %error, "reaping an expired job failed");
                set_aside(db, &job).await;
            }
        }
    }
    Ok(reaped)
}

/// Moves a job whose failure could not be recorded to the back of the reaper's order, so
/// a row that keeps failing cannot hold up the other expired jobs. Best effort.
async fn set_aside(db: &Db, job: &Claimed) {
    let moved = async {
        let mut tx = db.instance_tx().await?;
        sqlx::query(
            "UPDATE core.jobs SET lease_expires_at = now() + make_interval(secs => $3) \
             WHERE id = $1 AND claim_token = $2 AND state = 'running'",
        )
        .bind(job.id)
        .bind(job.claim_token)
        .bind(SET_ASIDE.as_secs_f64())
        .execute(tx.conn())
        .await?;
        tx.commit().await
    };
    if let Err(error) = moved.await {
        tracing::warn!(job.id = %job.id, %error, "could not set aside an unreapable job");
    }
}

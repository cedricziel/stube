//! `core.prune` (D5): an hourly instance job that deletes finished jobs, succeeded and
//! cancelled ones after 7 days and dead ones after 30, and the
//! server's audit entries after a year. A transaction deletes at most [`BATCH`] rows of
//! both together, so none holds back the event sequencer's horizon for long.

use std::sync::{Arc, OnceLock};

use stube_db::{Db, InstanceTx};
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob};
use stube_sdk::{BoxFuture, Contributions, ModuleError};

/// The job kind.
pub const KIND: &str = "core.prune";

/// Rows deleted per transaction, of both tables together.
pub const BATCH: i64 = 1000;

/// Batches of one run. A server that never cleaned up has a long backlog; the next hour
/// continues it, so one run does not keep a place in the queue for long.
pub const MAX_BATCHES: u32 = 100;

/// Deletes up to [`BATCH`] expired finished jobs in `tx`; returns how many.
///
/// # Errors
///
/// The database failed.
pub async fn prune_batch(tx: &mut InstanceTx) -> Result<u64, sqlx::Error> {
    let deleted = sqlx::query(
        "DELETE FROM core.jobs WHERE id IN ( \
           SELECT id FROM core.jobs \
           WHERE state IN ('succeeded', 'cancelled', 'dead') \
             AND finished_at < now() - interval '7 days' \
             AND (state <> 'dead' OR finished_at < now() - interval '30 days') \
           ORDER BY finished_at LIMIT $1 \
           FOR UPDATE SKIP LOCKED)",
    )
    .bind(BATCH)
    .execute(tx.conn())
    .await?;
    Ok(deleted.rows_affected())
}

/// Prunes batch after batch, each in its own transaction, until a batch comes back
/// short, [`MAX_BATCHES`] are done or `cancelled` resolves; returns the number of batches committed, or `None`
/// when it was cancelled first.
///
/// # Errors
///
/// The database failed.
pub async fn prune(
    db: &Db,
    cancelled: impl Future<Output = ()>,
) -> Result<Option<u32>, stube_db::DbError> {
    let mut cancelled = std::pin::pin!(cancelled);
    let mut batches = 0;
    loop {
        let batch = async {
            let mut tx = db.instance_tx().await?;
            let jobs = prune_batch(&mut tx).await?;
            let left = BATCH.saturating_sub_unsigned(jobs);
            let entries = stube_db::instance_audit::prune_batch(&mut tx, left).await?;
            tx.commit().await?;
            Ok::<_, stube_db::DbError>(jobs + entries)
        };
        // Dropping an unfinished batch rolls its transaction back.
        let deleted = tokio::select! {
            biased;
            () = &mut cancelled => return Ok(None),
            deleted = batch => deleted?,
        };
        batches += 1;
        if deleted < BATCH.unsigned_abs() || batches == MAX_BATCHES {
            return Ok(Some(batches));
        }
    }
}

/// Adds the job, run after everything else that waits, and its hourly schedule. It prunes
/// the database `db` holds once the core started.
///
/// # Errors
///
/// Never; the signature matches a `CoreModule` part.
pub fn contribute(
    db: &Arc<OnceLock<Db>>,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let db = Arc::clone(db);
    move |contributions| {
        contributions.add(JobKind::new(KIND, Arc::new(Prune(Arc::clone(&db)))).priority(-1));
        contributions.add(RecurringJob::new(KIND, KIND, "37 * * * *"));
        Ok(())
    }
}

struct Prune(Arc<OnceLock<Db>>);

impl JobHandler for Prune {
    fn run(&self, ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        let db = self.0.get().cloned();
        Box::pin(async move {
            let Some(db) = db else {
                return JobOutcome::Retry {
                    after: None,
                    code: ErrorCode::new("not-ready").unwrap_or(ErrorCode::PANICKED),
                };
            };
            match prune(&db, ctx.cancelled()).await {
                Ok(Some(_)) => JobOutcome::Done,
                Ok(None) => JobOutcome::Retry {
                    after: None,
                    code: ErrorCode::CANCELLED,
                },
                Err(error) => {
                    tracing::warn!(job.id = %ctx.job_id(), %error, "pruning jobs and audit entries failed");
                    JobOutcome::Retry {
                        after: None,
                        code: ErrorCode::new("database-error").unwrap_or(ErrorCode::PANICKED),
                    }
                }
            }
        })
    }
}

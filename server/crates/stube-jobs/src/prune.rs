//! `core.prune` (D5): an hourly instance job that deletes finished jobs, succeeded and
//! cancelled ones after 7 days and dead ones after 30, at most [`BATCH`] rows per
//! transaction so no transaction holds back the event sequencer's horizon for long. It
//! also drops the server's audit entries after a year.

use std::sync::Arc;

use stube_db::{Db, InstanceTx};
use stube_sdk::BoxFuture;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome};

/// The job kind.
pub const KIND: &str = "core.prune";

/// Rows deleted per transaction.
pub const BATCH: i64 = 1000;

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
           LIMIT $1)",
    )
    .bind(BATCH)
    .execute(tx.conn())
    .await?;
    Ok(deleted.rows_affected())
}

/// Prunes batch after batch, each in its own transaction, until a batch comes back
/// short or `cancelled` resolves; returns the number of batches committed, or `None`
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
            let deleted = prune_batch(&mut tx).await?;
            tx.commit().await?;
            Ok::<_, stube_db::DbError>(deleted)
        };
        // Dropping an unfinished batch rolls its transaction back.
        let deleted = tokio::select! {
            biased;
            () = &mut cancelled => return Ok(None),
            deleted = batch => deleted?,
        };
        batches += 1;
        if deleted < BATCH.unsigned_abs() {
            return Ok(Some(batches));
        }
    }
}

/// The `core.prune` job kind, run by the core.
#[must_use]
pub fn kind(db: Db) -> JobKind {
    JobKind::new(KIND, Arc::new(Prune(db)))
}

struct Prune(Db);

impl JobHandler for Prune {
    fn run(&self, ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        let db = self.0.clone();
        Box::pin(async move {
            let pruned = async {
                stube_db::instance_audit::prune(&db).await?;
                prune(&db, ctx.cancelled()).await
            };
            match pruned.await {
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

//! Deletes expired idempotency records (design §8): every 10 minutes, in batches of
//! 1000, each in an `InstanceTx`.

use std::time::Duration;

use stube_db::{Db, DbError};

/// How often the sweeper runs.
const SWEEP_INTERVAL: Duration = Duration::from_secs(10 * 60);

/// Records deleted per transaction.
const BATCH: u64 = 1000;

/// Deletes every record past its `expires_at`, batch after batch; returns how many.
///
/// # Errors
///
/// When the database fails; batches committed before stay deleted.
pub async fn sweep_expired(db: &Db) -> Result<u64, DbError> {
    let mut deleted = 0;
    loop {
        let mut tx = db.instance_tx().await?;
        let batch = sqlx::query(
            "DELETE FROM core.idempotency_keys WHERE ctid IN ( \
               SELECT ctid FROM core.idempotency_keys WHERE expires_at < now() LIMIT $1)",
        )
        .bind(i64::try_from(BATCH).unwrap_or(i64::MAX))
        .execute(tx.conn())
        .await?
        .rows_affected();
        tx.commit().await?;
        deleted += batch;
        if batch < BATCH {
            return Ok(deleted);
        }
    }
}

/// The expiry sweeper; it stops when dropped.
#[derive(Debug)]
pub struct IdempotencySweeper(tokio::task::AbortHandle);

impl IdempotencySweeper {
    /// Sweeps `db` now and every 10 minutes after.
    #[must_use]
    pub fn spawn(db: Db) -> Self {
        let task = tokio::spawn(async move {
            let mut every = tokio::time::interval(SWEEP_INTERVAL);
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                match sweep_expired(&db).await {
                    Ok(deleted) => tracing::debug!(deleted, "swept expired idempotency records"),
                    Err(error) => tracing::warn!(%error, "could not sweep idempotency records"),
                }
            }
        });
        Self(task.abort_handle())
    }
}

impl Drop for IdempotencySweeper {
    fn drop(&mut self) {
        self.0.abort();
    }
}

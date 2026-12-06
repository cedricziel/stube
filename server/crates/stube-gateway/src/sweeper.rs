//! Background sweeps of the gateway's tables: expired idempotency records every 10
//! minutes, change log entries past retention every hour.

use std::future::Future;
use std::time::Duration;

use stube_db::{Db, DbError};

use crate::changes::prune_changes;
use crate::idempotency::sweep_expired;

/// The gateway's sweeps; they stop when dropped.
#[derive(Debug)]
pub struct Sweepers {
    _idempotency: Periodic,
    _changes: Periodic,
}

impl Sweepers {
    /// Sweeps `db` now and periodically after.
    #[must_use]
    pub fn spawn(db: &Db) -> Self {
        Self {
            _idempotency: Periodic::spawn(
                db.clone(),
                Duration::from_secs(10 * 60),
                "expired idempotency records",
                |db| async move { sweep_expired(&db).await },
            ),
            _changes: Periodic::spawn(
                db.clone(),
                Duration::from_secs(60 * 60),
                "change log entries past retention",
                |db| async move { prune_changes(&db).await },
            ),
        }
    }
}

/// A sweep running every interval; it stops when dropped.
#[derive(Debug)]
struct Periodic(tokio::task::AbortHandle);

impl Periodic {
    /// Runs `sweep` on `db` now and every `interval` after, logging what it deleted
    /// as `what`.
    fn spawn<F, Fut>(db: Db, interval: Duration, what: &'static str, sweep: F) -> Self
    where
        F: Fn(Db) -> Fut + Send + 'static,
        Fut: Future<Output = Result<u64, DbError>> + Send,
    {
        let task = tokio::spawn(async move {
            let mut every = tokio::time::interval(interval);
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                match sweep(db.clone()).await {
                    Ok(deleted) => tracing::debug!(deleted, what, "swept"),
                    Err(error) => tracing::warn!(%error, what, "could not sweep"),
                }
            }
        });
        Self(task.abort_handle())
    }
}

impl Drop for Periodic {
    fn drop(&mut self) {
        self.0.abort();
    }
}

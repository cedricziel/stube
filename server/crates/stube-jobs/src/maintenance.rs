//! The maintenance loop every process runs (D5). Each step works in its own
//! `InstanceTx`.

use std::sync::Arc;
use std::time::Duration;

use stube_db::Db;
use tokio::sync::watch;

use crate::metrics::JobMetrics;
use crate::queue::{move_to_current_queues, promote_due};
use crate::reaper::reap;
use crate::registry::KindRegistry;
use crate::schedule::{DUE_BATCH, run_due};

/// How often the maintenance loop runs.
pub const TICK: Duration = Duration::from_secs(1);

/// Every `every` until `stop` turns true: moves jobs of an older server to the queues
/// their kinds run on now, promotes due jobs, so a delayed job becomes
/// claimable within one tick of its `run_at`, reaps expired leases and enqueues the
/// occurrences of due schedules.
pub async fn run_maintenance(
    db: Db,
    registry: Arc<KindRegistry>,
    metrics: JobMetrics,
    every: Duration,
    mut stop: watch::Receiver<bool>,
) {
    let mut ticker = tokio::time::interval(every);
    let mut ticks: u32 = 0;
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        if *stop.borrow() {
            return;
        }
        tokio::select! {
            _ = ticker.tick() => {
                // At the start, and again for what an older server still leaves behind.
                if ticks.is_multiple_of(15) {
                    move_misplaced(&db, &registry).await;
                }
                promote_all(&db, &stop).await;
                if let Err(error) = reap(&db, &metrics).await {
                    tracing::warn!(%error, "reaping expired jobs failed");
                }
                run_all_due(&db, &registry, &stop).await;
                // `stube_jobs` counts every row; refresh it every 15 ticks only.
                if ticks.is_multiple_of(15)
                    && let Err(error) = metrics.refresh_states(&db).await
                {
                    tracing::warn!(%error, "refreshing job counts failed");
                }
                ticks = ticks.wrapping_add(1);
            }
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    return;
                }
            }
        }
    }
}

/// Runs due schedules batch after batch until a batch comes back short or `stop` is set.
async fn run_all_due(db: &Db, registry: &KindRegistry, stop: &watch::Receiver<bool>) {
    while !*stop.borrow() {
        match run_due(db, registry).await {
            Ok(due) if due.schedules == usize::try_from(DUE_BATCH).unwrap_or(usize::MAX) => {}
            Ok(_) => return,
            Err(error) => {
                tracing::warn!(%error, "running due schedules failed");
                return;
            }
        }
    }
}

/// Moves waiting jobs to the queues their kinds run on; errors are logged and retried.
async fn move_misplaced(db: &Db, registry: &KindRegistry) {
    let moved = async {
        let mut tx = db.instance_tx().await?;
        let moved = move_to_current_queues(&mut tx, registry).await?;
        tx.commit().await?;
        Ok::<_, stube_db::DbError>(moved)
    }
    .await;
    match moved {
        Ok(0) => {}
        Ok(moved) => tracing::info!(moved, "jobs moved to the queue their kind runs on now"),
        Err(error) => tracing::warn!(%error, "moving jobs to their queues failed"),
    }
}

/// Promotes batches until none is left or `stop` is set; errors are logged and retried
/// next tick.
async fn promote_all(db: &Db, stop: &watch::Receiver<bool>) {
    while !*stop.borrow() {
        let promoted = async {
            let mut tx = db.instance_tx().await?;
            let promoted = promote_due(&mut tx).await?;
            tx.commit().await?;
            Ok::<_, stube_db::DbError>(promoted)
        }
        .await;
        match promoted {
            Ok(n) if n == crate::queue::PROMOTE_BATCH.unsigned_abs() => {}
            Ok(_) => return,
            Err(error) => {
                tracing::warn!(%error, "promoting due jobs failed");
                return;
            }
        }
    }
}

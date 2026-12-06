//! The maintenance loop every process runs (D5). Each step works in its own
//! `InstanceTx`.

use std::time::Duration;

use stube_db::Db;
use tokio::sync::watch;

use crate::metrics::JobMetrics;
use crate::queue::promote_due;
use crate::reaper::reap;

/// How often the maintenance loop runs.
pub const TICK: Duration = Duration::from_secs(1);

/// Every `every` until `stop` turns true: promotes due jobs, so a delayed job becomes
/// claimable within one tick of its `run_at`, and reaps expired leases.
pub async fn run_maintenance(
    db: Db,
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
                promote_all(&db, &stop).await;
                if let Err(error) = reap(&db, &metrics).await {
                    tracing::warn!(%error, "reaping expired jobs failed");
                }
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

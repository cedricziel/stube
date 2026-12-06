//! The jobs runtime of one process (D5, D11): a claim loop per queue it runs, and the
//! maintenance loop.

use std::sync::Arc;
use std::time::Duration;

use stube_db::Db;
use stube_sdk::jobs::RecurringJob;
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::config::QueuePlan;
use crate::maintenance::{TICK, run_maintenance};
use crate::metrics::JobMetrics;
use crate::registry::KindRegistry;
use crate::runner::run_queue;

/// The core's own recurring jobs: `core.prune` every hour.
#[must_use]
pub fn core_schedules() -> Vec<RecurringJob> {
    vec![RecurringJob::new(
        "core.prune-hourly",
        crate::prune::KIND,
        "17 * * * *",
    )]
}

/// The running claim and maintenance loops; [`JobRuntime::stop`] shuts them down.
#[derive(Debug)]
pub struct JobRuntime {
    stop: watch::Sender<bool>,
    tasks: JoinSet<()>,
}

impl JobRuntime {
    /// Starts a claim loop for every queue of `plan` with its concurrency, and the
    /// maintenance loop. Must run inside a Tokio runtime.
    #[must_use]
    pub fn start(
        db: &Db,
        registry: &Arc<KindRegistry>,
        metrics: &JobMetrics,
        plan: &QueuePlan,
        grace: Duration,
    ) -> Self {
        let (stop, stopped) = watch::channel(false);
        let mut tasks = JoinSet::new();
        for (queue, concurrency) in plan {
            tracing::info!(queue, concurrency, "claiming jobs");
            tasks.spawn(run_queue(
                db.clone(),
                Arc::clone(registry),
                metrics.clone(),
                queue.clone(),
                *concurrency,
                grace,
                stopped.clone(),
            ));
        }
        tasks.spawn(run_maintenance(
            db.clone(),
            Arc::clone(registry),
            metrics.clone(),
            TICK,
            stopped,
        ));
        Self { stop, tasks }
    }

    /// Stops claiming and waits for the loops: running handlers get the grace period,
    /// and jobs still running after it return to `pending` (D5).
    pub async fn stop(mut self) {
        let _ = self.stop.send(true);
        while self.tasks.join_next().await.is_some() {}
    }
}

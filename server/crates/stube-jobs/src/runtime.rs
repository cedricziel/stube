//! The background loops of one process (D5, D11): a claim loop per queue the process
//! serves, the maintenance loop every process runs, and, in the server only, the event
//! loops. The server and `stube worker` differ only in the [`Role`] they start with.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use stube_db::Db;
use stube_sdk::SharedMetrics;
use tokio::sync::watch;

use crate::config::{JobsConfig, RunIn};
use crate::lanes::run_lanes;
use crate::maintenance::{self, run_maintenance};
use crate::metrics::{EventMetrics, JobMetrics};
use crate::registry::KindRegistry;
use crate::runner::{Running, return_unfinished, run_queue};
use crate::sequencer::run_sequencer;
use crate::subscriptions::{POLL, REFRESH, Subscriptions, run_router};

/// What a process runs (D11).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Role {
    /// The server: every queue configured `run_in = "serve"`, plus the sequencer, the
    /// router and the lane loops.
    Server,
    /// `stube worker --queues`: exactly those queues and no event loops. `concurrency`
    /// overrides every queue's configured one.
    Worker {
        /// The queues to claim.
        queues: Vec<String>,
        /// `--concurrency`, when given.
        concurrency: Option<usize>,
    },
}

/// The queues a process claims and each one's concurrency: the server serves every queue
/// with a registered kind that is not configured `run_in = "worker"`, a worker serves
/// exactly the queues it was started with (D11).
#[must_use]
pub fn served_queues(
    registry: &KindRegistry,
    config: &JobsConfig,
    role: &Role,
) -> Vec<(String, usize)> {
    match role {
        Role::Server => registry
            .queues()
            .filter(|queue| config.queue(queue).run_in == RunIn::Serve)
            .map(|queue| (queue.to_owned(), config.queue(queue).concurrency))
            .collect(),
        Role::Worker {
            queues,
            concurrency,
        } => {
            // `--queues ml,ml` must not run two loops over one queue and double its
            // permits.
            let mut seen = BTreeSet::new();
            queues
                .iter()
                .filter(|queue| seen.insert(queue.as_str()))
                .map(|queue| {
                    let settings = config.queue(queue);
                    (queue.clone(), concurrency.unwrap_or(settings.concurrency))
                })
                .collect()
        }
    }
}

/// The loops of one process; dropping it stops them, [`Runtime::shutdown`] also hands
/// what is running back.
#[derive(Debug)]
pub struct Runtime {
    db: Db,
    /// Turns true to stop the loops.
    stop: watch::Sender<bool>,
    /// Every attempt the claim loops started, for the shutdown (D5).
    running: Arc<Running>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Runtime {
    /// Starts the loops of `role` over `db`, with the job kinds and event subscribers
    /// every compiled-in module declares. Metrics go to `shared`, so the admin listener
    /// reports them.
    pub fn start(
        db: Db,
        registry: &Arc<KindRegistry>,
        subscriptions: Arc<Subscriptions>,
        shared: &SharedMetrics,
        config: &JobsConfig,
        role: &Role,
    ) -> Self {
        let jobs = JobMetrics::default();
        jobs.register(shared);
        let events = EventMetrics::default();
        events.register(shared);
        let (stop, stopped) = watch::channel(false);
        let running = Arc::new(Running::default());
        let mut tasks = Vec::new();
        for (queue, concurrency) in served_queues(registry, config, role) {
            tracing::info!(%queue, concurrency, "claiming jobs");
            tasks.push(tokio::spawn(run_queue(
                db.clone(),
                Arc::clone(registry),
                jobs.clone(),
                queue,
                concurrency,
                Arc::clone(&running),
                stopped.clone(),
            )));
        }
        tasks.push(tokio::spawn(run_maintenance(
            db.clone(),
            Arc::clone(registry),
            jobs.clone(),
            maintenance::TICK,
            stopped.clone(),
        )));
        if *role == Role::Server {
            tasks.push(tokio::spawn(run_sequencer(
                db.clone(),
                events,
                stopped.clone(),
            )));
            tasks.push(tokio::spawn(run_router(
                db.clone(),
                Arc::clone(&subscriptions),
                Arc::clone(registry),
                POLL,
                REFRESH,
                stopped.clone(),
            )));
            tasks.push(tokio::spawn(run_lanes(
                db.clone(),
                subscriptions,
                config.events.lane_concurrency,
                POLL,
                stopped,
            )));
        }
        Self {
            db,
            stop,
            running,
            tasks,
        }
    }

    /// Stops the loops without cancelling or returning anything: a process dying leaves
    /// its attempts to their leases.
    pub fn stop(&self) {
        let _ = self.stop.send(true);
    }

    /// Graceful shutdown (D5): stops claiming, fires `cancelled()` on every running
    /// handler while its heartbeats keep the lease, waits up to `grace` for the
    /// handlers, and returns what is still `running` to `pending` without counting the
    /// interrupted attempt.
    pub async fn shutdown(mut self, grace: Duration) {
        self.stop();
        self.running.cancel_all();
        let stopping = async {
            while let Some(task) = self.tasks.pop() {
                let _ = task.await;
            }
            self.running.wait_idle().await;
        };
        if tokio::time::timeout(grace, stopping).await.is_err() {
            tracing::warn!(
                ?grace,
                "shutdown grace reached; returning the unfinished jobs to pending"
            );
        }
        let tokens = self.running.tokens();
        match return_unfinished(&self.db, &tokens).await {
            Ok(0) => {}
            Ok(returned) => tracing::info!(returned, "unfinished jobs are pending again"),
            Err(error) => tracing::error!(%error, "returning unfinished jobs failed"),
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.stop();
    }
}

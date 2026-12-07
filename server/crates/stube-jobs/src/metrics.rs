//! The job system's metrics, registered under the core's name.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use prometheus_client::encoding::EncodeLabelSet;
use prometheus_client::metrics::counter::Counter;
use prometheus_client::metrics::family::Family;
use prometheus_client::metrics::gauge::Gauge;
use prometheus_client::metrics::histogram::{Histogram, exponential_buckets};
use stube_db::Db;
use stube_sdk::SharedMetrics;

/// Labels of `stube_job_runs_total`.
#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
pub struct RunLabels {
    /// The job kind.
    pub kind: String,
    /// What became of the attempt: `done`, `retry`, `dead`, `cancelled`, `lost` (this
    /// process lost the lease) or `expired` (the reaper failed it).
    pub outcome: String,
}

/// Labels of `stube_jobs`.
#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
pub struct StateLabels {
    /// The queue.
    pub queue: String,
    /// The job state.
    pub state: String,
}

/// Labels of `stube_job_claim_latency_seconds`.
#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
pub struct QueueLabels {
    /// The queue.
    pub queue: String,
}

type LatencyFamily = Family<QueueLabels, Histogram, fn() -> Histogram>;

fn latency_histogram() -> Histogram {
    Histogram::new(exponential_buckets(0.005, 2.0, 16))
}

/// Every job state, so `stube_jobs` reports 0 instead of dropping a series.
const STATES: [&str; 6] = [
    "scheduled",
    "pending",
    "running",
    "succeeded",
    "dead",
    "cancelled",
];

/// Counters, gauges and histograms of the job system.
#[derive(Debug, Clone)]
pub struct JobMetrics {
    /// Expired leases whose failure could not be recorded
    /// (`stube_job_reap_errors_total`).
    pub reap_errors: Counter,
    /// Finished attempts by kind and outcome (`stube_job_runs_total`).
    pub runs: Family<RunLabels, Counter>,
    /// Seconds from a job being due to being claimed, by queue
    /// (`stube_job_claim_latency_seconds`).
    pub claim_latency: LatencyFamily,
    /// Jobs by queue and state, refreshed by the maintenance loop (`stube_jobs`).
    pub jobs: Family<StateLabels, Gauge>,
    /// Queues `stube_jobs` has reported, so an emptied queue reads 0.
    queues: Arc<Mutex<BTreeSet<String>>>,
}

impl Default for JobMetrics {
    fn default() -> Self {
        Self {
            reap_errors: Counter::default(),
            runs: Family::default(),
            claim_latency: Family::new_with_constructor(latency_histogram),
            jobs: Family::default(),
            queues: Arc::default(),
        }
    }
}

impl JobMetrics {
    /// Registers the metrics in the server's registry.
    pub fn register(&self, shared: &SharedMetrics) {
        shared.register(
            "core",
            "stube_job_reap_errors",
            "Expired job leases whose failure could not be recorded.",
            self.reap_errors.clone(),
        );
        shared.register(
            "core",
            "stube_job_runs",
            "Finished job attempts by kind and outcome.",
            self.runs.clone(),
        );
        shared.register(
            "core",
            "stube_job_claim_latency_seconds",
            "Seconds from a job being due to being claimed.",
            self.claim_latency.clone(),
        );
        shared.register(
            "core",
            "stube_jobs",
            "Jobs by queue and state.",
            self.jobs.clone(),
        );
    }

    /// Counts one finished attempt of `kind` with `outcome` (see [`RunLabels`]).
    pub fn record_run(&self, kind: &str, outcome: &str) {
        self.runs
            .get_or_create(&RunLabels {
                kind: kind.to_owned(),
                outcome: outcome.to_owned(),
            })
            .inc();
    }

    /// Records that a job of `queue` waited `waited` from due to claim.
    pub fn observe_claim(&self, queue: &str, waited: Duration) {
        self.claim_latency
            .get_or_create(&QueueLabels {
                queue: queue.to_owned(),
            })
            .observe(waited.as_secs_f64());
    }

    /// Re-reads `stube_jobs` from the database.
    ///
    /// # Errors
    ///
    /// The database failed.
    pub async fn refresh_states(&self, db: &Db) -> Result<(), stube_db::DbError> {
        let mut tx = db.instance_tx().await?;
        let rows: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT queue, state::text, count(*) FROM core.jobs GROUP BY queue, state",
        )
        .fetch_all(tx.conn())
        .await?;
        tx.commit().await?;
        let mut counts: BTreeMap<(String, String), i64> = BTreeMap::new();
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        for (queue, state, count) in rows {
            queues.insert(queue.clone());
            counts.insert((queue, state), count);
        }
        // Set every series in place: no window without them, and 0 rather than a gap.
        for queue in queues.iter() {
            for state in STATES {
                let key = (queue.clone(), state.to_owned());
                let count = counts.get(&key).copied().unwrap_or(0);
                self.jobs
                    .get_or_create(&StateLabels {
                        queue: key.0,
                        state: key.1,
                    })
                    .set(count);
            }
        }
        Ok(())
    }
}

/// The event system's metrics (D10).
#[derive(Debug, Clone, Default)]
pub struct EventMetrics {
    /// Age in seconds of the oldest unsequenced event
    /// (`stube_events_sequencer_lag_seconds`).
    sequencer_lag: Gauge<f64, AtomicU64>,
}

impl EventMetrics {
    /// Registers the metrics in the server's registry.
    pub fn register(&self, shared: &SharedMetrics) {
        shared.register(
            "core",
            "stube_events_sequencer_lag_seconds",
            "Age of the oldest event no sequencing transaction has positioned yet.",
            self.sequencer_lag.clone(),
        );
    }

    /// The last measured sequencer lag, in seconds.
    #[must_use]
    pub fn lag(&self) -> f64 {
        self.sequencer_lag.get()
    }

    /// Re-reads the age of the oldest unsequenced event and returns it (0 when every
    /// committed event has a position). An open writing transaction holds the horizon,
    /// so its producers' events age until it ends (D7).
    ///
    /// # Errors
    ///
    /// The database failed.
    pub async fn refresh_lag(&self, db: &Db) -> Result<f64, stube_db::DbError> {
        let mut tx = db.instance_tx().await?;
        let lag: f64 = sqlx::query_scalar(
            "SELECT coalesce(extract(epoch FROM now() - min(created_at)), 0)::float8 \
             FROM core.events WHERE position IS NULL",
        )
        .fetch_one(tx.conn())
        .await?;
        tx.commit().await?;
        let lag = lag.max(0.0);
        self.sequencer_lag.set(lag);
        Ok(lag)
    }
}

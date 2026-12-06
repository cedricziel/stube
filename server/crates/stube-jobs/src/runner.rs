//! Running claimed jobs (D5): one claim loop per queue with `concurrency` permits, a
//! heartbeat per running job every `lease / 3`, and every write after the claim fenced on
//! `(id, claim_token)`, so a stale attempt can never complete or fail a job another claim
//! owns, even in the same process.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sqlx::PgConnection;
use sqlx::postgres::{PgListener, PgPoolOptions};
use stube_db::{Db, ModuleTxSource};
use stube_sdk::BoxFuture;
use stube_sdk::CORE_ID;
use stube_sdk::jobs::{ErrorCode, JobControl, JobCtx, JobError, JobId, JobOutcome};
use stube_sdk::problem::Problem;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::scope::{TxScope, TxSource};
use tokio::sync::{Semaphore, watch};
use uuid::Uuid;

use crate::enqueue::internal;
use crate::metrics::JobMetrics;
use crate::queue::{Claimed, claim, promote_due};
use crate::registry::KindRegistry;

/// How long a claim loop sleeps without a notification before it polls again.
pub const POLL: Duration = Duration::from_secs(1);

/// How long a claim loop polls before it tries to LISTEN again after a failure.
const LISTEN_RETRY: Duration = Duration::from_secs(5);

/// Extends the lease of attempt `token` of job `id` by `lease`. Returns the job's
/// `cancel_requested`, or `None` when the attempt lost its claim. Touches only the
/// unindexed `lease_expires_at`, so the update stays HOT.
///
/// # Errors
///
/// The database failed.
pub async fn heartbeat(
    conn: &mut PgConnection,
    id: JobId,
    token: Uuid,
    lease: Duration,
) -> Result<Option<bool>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE core.jobs SET lease_expires_at = now() + make_interval(secs => $3) \
         WHERE id = $1 AND claim_token = $2 AND state = 'running' \
         RETURNING cancel_requested",
    )
    .bind(id)
    .bind(token)
    .bind(lease.as_secs_f64())
    .fetch_optional(conn)
    .await
}

/// Records the outcome of attempt `job.claim_token`, fenced on the token; a stale
/// attempt changes nothing. Returns whether the row was this attempt's.
///
/// # Errors
///
/// The database failed.
pub async fn finish(
    conn: &mut PgConnection,
    job: &Claimed,
    outcome: &JobOutcome,
) -> Result<bool, sqlx::Error> {
    Ok(finish_to(conn, job, outcome).await?.is_some())
}

/// [`finish`], returning the state the job moved to (`None`: the claim was stale).
///
/// # Errors
///
/// The database failed.
pub async fn finish_to(
    conn: &mut PgConnection,
    job: &Claimed,
    outcome: &JobOutcome,
) -> Result<Option<String>, sqlx::Error> {
    let (state, code, delay) = match outcome {
        JobOutcome::Done => ("succeeded", None, None),
        JobOutcome::Retry { code, .. } if job.attempt >= job.max_attempts => {
            ("dead", Some(code), None)
        }
        JobOutcome::Retry { after, code } => (
            "scheduled",
            Some(code),
            Some(retry_delay(*after, job.attempt, random_unit())),
        ),
        JobOutcome::Permanent { code } => ("dead", Some(code), None),
        // A newer SDK outcome this host does not know: fail safe.
        _ => ("dead", Some(&ErrorCode::PANICKED), None),
    };
    // A retry whose dedup key was enqueued again while it ran is superseded by that
    // job: it would collide with it on `jobs_dedup`, and the new job does the work. A
    // job whose cancellation was requested ends `cancelled` unless it succeeded: a
    // `Done` that raced the cancel stays `succeeded` (D5).
    sqlx::query_scalar(
        "WITH s AS (SELECT $3 = 'scheduled' AND EXISTS ( \
                       SELECT 1 FROM core.jobs j, core.jobs d \
                       WHERE j.id = $1 AND j.dedup_key IS NOT NULL \
                         AND d.household_id IS NOT DISTINCT FROM j.household_id \
                         AND d.kind = j.kind AND d.dedup_key = j.dedup_key \
                         AND d.state IN ('scheduled', 'pending') AND d.id <> j.id) \
                     AS superseded) \
         UPDATE core.jobs SET \
                state = CASE WHEN s.superseded OR (cancel_requested AND $3 <> 'succeeded') \
                             THEN 'cancelled' ELSE $3::core.job_state END, \
                error_code = CASE WHEN cancel_requested AND $3 <> 'succeeded' THEN 'cancelled' \
                                  WHEN s.superseded THEN 'superseded' \
                                  ELSE $4 END, \
                updated_at = now(), lease_expires_at = NULL, \
                claim_token = CASE WHEN $3 = 'scheduled' THEN NULL ELSE claim_token END, \
                run_at = CASE WHEN $3 = 'scheduled' AND NOT s.superseded \
                              AND NOT cancel_requested \
                              THEN now() + make_interval(secs => $5) ELSE run_at END, \
                finished_at = CASE WHEN $3 = 'scheduled' AND NOT s.superseded \
                                   AND NOT cancel_requested \
                                   THEN NULL ELSE now() END \
         FROM s \
         WHERE id = $1 AND claim_token = $2 AND state = 'running' \
         RETURNING state::text",
    )
    .bind(job.id)
    .bind(job.claim_token)
    .bind(state)
    .bind(code.map(ErrorCode::as_str))
    .bind(delay.map_or(0.0, |d| d.as_secs_f64()))
    .fetch_optional(conn)
    .await
}

/// Records `outcome` for `job` in a transaction of its own: a host-minted `HouseholdTx`
/// for a household job, so the failure path can publish in the household (D5), and an
/// `InstanceTx` for an instance job. Returns the state the job moved to, or `None` when
/// the claim was no longer current.
///
/// # Errors
///
/// The database failed.
pub async fn record(
    db: &Db,
    job: &Claimed,
    outcome: &JobOutcome,
) -> Result<Option<String>, RecordError> {
    if let Some(household) = job.household {
        let source = ModuleTxSource::new(db.clone(), CORE_ID)?;
        let mut tx = source
            .begin(&TxScope::for_job(household, job.kind.clone()))
            .await?;
        let mine = finish_to(tx.conn(), job, outcome).await?;
        tx.commit().await?;
        Ok(mine)
    } else {
        let mut tx = db.instance_tx().await?;
        let mine = finish_to(tx.conn(), job, outcome).await?;
        tx.commit().await?;
        Ok(mine)
    }
}

/// Recording an outcome failed.
#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    /// The instance transaction or the query failed.
    #[error(transparent)]
    Db(#[from] stube_db::DbError),
    /// The household transaction failed; the cause is logged.
    #[error("household transaction failed: {}", .0.type_uri())]
    Household(Problem),
}

impl From<sqlx::Error> for RecordError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

impl From<Problem> for RecordError {
    fn from(problem: Problem) -> Self {
        Self::Household(problem)
    }
}

/// The longest delay a handler may ask for in `Retry { after }`.
pub const MAX_RETRY_DELAY: Duration = Duration::from_secs(24 * 3600);

/// The delay before the next attempt after failed attempt `attempt` (D5): the handler's
/// `after` (at most [`MAX_RETRY_DELAY`]) or `min(1 h, 10 s · 2^(attempt − 1))`, times a
/// jitter factor `0.5 + unit / 2` for `unit` in `[0, 1)`, so retries of a burst spread out.
#[must_use]
pub fn retry_delay(after: Option<Duration>, attempt: i32, unit: f64) -> Duration {
    let base = after.map_or_else(
        || {
            let exponent = u32::try_from(attempt.saturating_sub(1))
                .unwrap_or(0)
                .min(12);
            Duration::from_secs(10 * 2_u64.pow(exponent)).min(Duration::from_secs(3600))
        },
        |after| after.min(MAX_RETRY_DELAY),
    );
    let unit = if unit.is_finite() {
        unit.clamp(0.0, 1.0)
    } else {
        0.5
    };
    base.mul_f64(0.5 + unit / 2.0)
}

/// The `stube_job_runs_total` outcome of a job that moved to `state`.
fn run_outcome(state: &str) -> &'static str {
    match state {
        "succeeded" => "done",
        "scheduled" => "retry",
        "dead" => "dead",
        "cancelled" => "cancelled",
        _ => "other",
    }
}

/// A uniform draw from `[0, 1)`; 0.5 if the OS has no randomness to give.
fn random_unit() -> f64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "53 random bits fit an f64 mantissa exactly"
    )]
    getrandom::u64().map_or(0.5, |bits| (bits >> 11) as f64 / (1_u64 << 53) as f64)
}

/// Aborts the task when dropped.
struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The host side of one running attempt.
struct Control {
    id: JobId,
    token: Uuid,
    cancelled: watch::Receiver<bool>,
    /// Set once `complete_in` marked the job succeeded in the handler's transaction.
    completed: Arc<AtomicBool>,
}

impl JobControl for Control {
    fn cancelled(&self) -> BoxFuture<'static, ()> {
        let mut cancelled = self.cancelled.clone();
        Box::pin(async move {
            // A dropped sender means the attempt is over: treat it as cancelled.
            let _ = cancelled.wait_for(|c| *c).await;
        })
    }

    fn complete_in<'a>(&'a self, tx: &'a mut HouseholdTx) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async move {
            let done = sqlx::query(
                "UPDATE core.jobs SET state = 'succeeded', finished_at = now(), \
                        updated_at = now(), lease_expires_at = NULL, error_code = NULL \
                 WHERE id = $1 AND claim_token = $2 AND state = 'running'",
            )
            .bind(self.id)
            .bind(self.token)
            .execute(tx.conn())
            .await
            .map_err(internal)?;
            if done.rows_affected() == 1 {
                // Committed or not, the attempt's end is the handler's to decide; if its
                // transaction rolls back, the job stays running until its lease lapses.
                self.completed.store(true, Ordering::Release);
                Ok(())
            } else {
                Err(JobError::LeaseLost)
            }
        })
    }
}

/// Runs one claimed attempt to its end: calls the handler, heartbeats every
/// `lease / 3`, and records the outcome fenced on the claim token. When a heartbeat
/// finds the claim lost, `cancelled()` fires and the outcome is dropped.
pub async fn run_claimed(db: Db, registry: Arc<KindRegistry>, metrics: JobMetrics, job: Claimed) {
    let (_never, shutdown) = watch::channel(false);
    run_claimed_until(db, registry, metrics, job, shutdown).await;
}

/// [`run_claimed`], also firing `cancelled()` once `shutdown` turns true.
async fn run_claimed_until(
    db: Db,
    registry: Arc<KindRegistry>,
    metrics: JobMetrics,
    job: Claimed,
    mut shutdown: watch::Receiver<bool>,
) {
    let Some(info) = registry.get(&job.kind) else {
        // The claim only takes known kinds.
        tracing::error!(job.id = %job.id, kind = %job.kind, "claimed a job without a handler");
        return;
    };
    let lease = info.kind.lease;
    let (cancel, cancelled) = watch::channel(false);
    let completed = Arc::new(AtomicBool::new(false));
    let control = Arc::new(Control {
        id: job.id,
        token: job.claim_token,
        cancelled,
        completed: Arc::clone(&completed),
    });
    let attempt = u32::try_from(job.attempt).unwrap_or(0);
    let ctx = JobCtx::new(job.id, &job.kind, job.household, attempt, control);
    // Aborted with this task, so a handler never outlives an aborted attempt.
    let mut handler = AbortOnDrop(tokio::spawn(
        info.kind.handler.run(ctx, job.payload.clone()),
    ));
    let mut shutting_down = false;
    let mut ticker = tokio::time::interval(lease / 3);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ticker.tick().await;
    let mut last_beat = tokio::time::Instant::now();
    let outcome = loop {
        tokio::select! {
            changed = shutdown.changed(), if !shutting_down => {
                // Shutdown (D5): ask the handler to stop; heartbeats go on meanwhile.
                shutting_down = true;
                if changed.is_ok() && *shutdown.borrow() {
                    cancel.send_replace(true);
                }
            }
            result = &mut handler.0 => {
                break result.unwrap_or_else(|error| {
                    tracing::error!(job.id = %job.id, %error, "job handler panicked");
                    JobOutcome::Retry { after: None, code: ErrorCode::PANICKED }
                });
            }
            _ = ticker.tick() => {
                if completed.load(Ordering::Acquire) {
                    // Succeeded in the handler's transaction: no lease to keep.
                    continue;
                }
                let beat = async {
                    let mut tx = db.instance_tx().await?;
                    let beat = heartbeat(tx.conn(), job.id, job.claim_token, lease).await?;
                    tx.commit().await?;
                    Ok::<_, stube_db::DbError>(beat)
                };
                let lost = match beat.await {
                    Ok(Some(cancel_requested)) => {
                        last_beat = tokio::time::Instant::now();
                        if cancel_requested {
                            cancel.send_replace(true);
                        }
                        false
                    }
                    Ok(None) => !completed.load(Ordering::Acquire),
                    Err(error) => {
                        tracing::warn!(job.id = %job.id, %error, "job heartbeat failed");
                        // Without a heartbeat for a whole lease, the reaper may already
                        // have handed the job to someone else.
                        last_beat.elapsed() >= lease
                    }
                };
                if lost {
                    metrics.record_run(&job.kind, "lost");
                    tracing::warn!(job.id = %job.id, "job lease lost; dropping its outcome");
                    cancel.send_replace(true);
                    return;
                }
            }
        }
    };
    if completed.load(Ordering::Acquire) {
        metrics.record_run(&job.kind, "done");
        return;
    }
    match record(&db, &job, &outcome).await {
        Ok(Some(state)) => metrics.record_run(&job.kind, run_outcome(&state)),
        Ok(None) => {
            metrics.record_run(&job.kind, "lost");
            tracing::warn!(job.id = %job.id, "job outcome dropped: claim no longer current");
        }
        Err(error) => tracing::error!(job.id = %job.id, %error, "recording the job outcome failed"),
    }
}

/// Runs queue `queue` with `concurrency` permits until `stop` turns true or its sender
/// is dropped: waits for a free permit and a wakeup (`LISTEN core_jobs`, or a [`POLL`]),
/// promotes due jobs, claims up to the free permits and runs each claimed job in a task.
///
/// Then it shuts down (D5): it stops claiming, fires `cancelled()` on every running
/// handler and waits up to `grace` while heartbeats continue. Jobs still running after
/// that are aborted and returned to `pending` with the interrupted attempt uncounted.
pub async fn run_queue(
    db: Db,
    registry: Arc<KindRegistry>,
    metrics: JobMetrics,
    queue: String,
    concurrency: usize,
    grace: Duration,
    mut stop: watch::Receiver<bool>,
) {
    let permits = Arc::new(Semaphore::new(concurrency));
    let mut running = tokio::task::JoinSet::new();
    let mine: Arc<Mutex<BTreeSet<Uuid>>> = Arc::default();
    let (shutdown, shutting_down) = watch::channel(false);
    let mut listener = None;
    let mut listen_after = tokio::time::Instant::now();
    'claiming: while !*stop.borrow() {
        while running.try_join_next().is_some() {}
        if listener.is_none() && tokio::time::Instant::now() >= listen_after {
            listener = listen(&db).await;
            if listener.is_none() {
                listen_after = tokio::time::Instant::now() + LISTEN_RETRY;
            }
        }
        let free = permits.available_permits();
        let mut claimed = Vec::new();
        if free > 0 {
            match next_batch(&db, &registry, &queue, free).await {
                Ok(jobs) => claimed = jobs,
                Err(error) => tracing::warn!(%queue, %error, "claiming jobs failed"),
            }
        }
        let full = claimed.len() == free;
        for job in claimed {
            metrics.observe_claim(&queue, job.waited);
            let Ok(permit) = Arc::clone(&permits).acquire_owned().await else {
                break 'claiming;
            };
            lock(&mine).insert(job.claim_token);
            let (db, registry, metrics) = (db.clone(), Arc::clone(&registry), metrics.clone());
            let (mine, shutting_down) = (Arc::clone(&mine), shutting_down.clone());
            running.spawn(async move {
                let token = job.claim_token;
                run_claimed_until(db, registry, metrics, job, shutting_down).await;
                lock(&mine).remove(&token);
                drop(permit);
            });
        }
        if full && free > 0 {
            // More may be waiting: claim again as soon as a permit is free.
            tokio::select! {
                _ = permits.acquire() => {}
                changed = stop.changed() => if changed.is_err() { break },
            }
            continue;
        }
        tokio::select! {
            () = wakeup(&mut listener) => {}
            () = tokio::time::sleep(POLL) => {}
            changed = stop.changed() => if changed.is_err() { break },
        }
    }

    shutdown.send_replace(true);
    let deadline = tokio::time::sleep(grace);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            joined = running.join_next() => if joined.is_none() { break },
            () = &mut deadline => break,
        }
    }
    running.shutdown().await;
    let unfinished: Vec<Uuid> = lock(&mine).iter().copied().collect();
    if !unfinished.is_empty() {
        match release(&db, &unfinished).await {
            Ok(n) => tracing::info!(%queue, jobs = n, "returned unfinished jobs to pending"),
            Err(error) => tracing::error!(%queue, %error, "returning unfinished jobs failed"),
        }
    }
}

/// Returns the running jobs of `tokens` to `pending`, uncounting their attempt; their
/// `vstart` keeps their place in the fair order.
async fn release(db: &Db, tokens: &[Uuid]) -> Result<u64, stube_db::DbError> {
    let mut tx = db.instance_tx().await?;
    let released = sqlx::query(
        "UPDATE core.jobs SET state = 'pending', attempt = attempt - 1, claim_token = NULL, \
                lease_expires_at = NULL, updated_at = now() \
         WHERE claim_token = ANY($1) AND state = 'running'",
    )
    .bind(tokens)
    .execute(tx.conn())
    .await?;
    tx.commit().await?;
    Ok(released.rows_affected())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

async fn next_batch(
    db: &Db,
    registry: &KindRegistry,
    queue: &str,
    free: usize,
) -> Result<Vec<Claimed>, stube_db::DbError> {
    let mut tx = db.instance_tx().await?;
    promote_due(&mut tx).await?;
    tx.commit().await?;
    let mut tx = db.instance_tx().await?;
    let jobs = claim(
        &mut tx,
        queue,
        registry,
        i64::try_from(free).unwrap_or(i64::MAX),
    )
    .await?;
    tx.commit().await?;
    Ok(jobs)
}

/// A listener on a connection of its own, so it never holds one of the pool's.
async fn listen(db: &Db) -> Option<PgListener> {
    let connect = async {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy_with((*db.pool().connect_options()).clone());
        let mut listener = PgListener::connect_with(&pool).await?;
        listener.listen("core_jobs").await?;
        Ok::<_, sqlx::Error>(listener)
    };
    match connect.await {
        Ok(listener) => Some(listener),
        Err(error) => {
            tracing::warn!(%error, "LISTEN core_jobs failed; polling instead");
            None
        }
    }
}

/// Resolves on the next `core_jobs` notification; never when there is no listener (the
/// poll takes over). A broken listener is dropped; the claim loop re-establishes it.
async fn wakeup(listener: &mut Option<PgListener>) {
    match listener {
        Some(l) => {
            if l.recv().await.is_err() {
                *listener = None;
                std::future::pending::<()>().await;
            }
        }
        None => std::future::pending().await,
    }
}

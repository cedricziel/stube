//! Running claimed jobs (D5): one claim loop per queue with `concurrency` permits, a
//! heartbeat per running job every `lease / 3`, and every write after the claim fenced on
//! `(id, claim_token)`, so a stale attempt can never complete or fail a job another claim
//! owns, even in the same process.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use sqlx::PgConnection;
use sqlx::postgres::{PgListener, PgPoolOptions};
use stube_db::{Db, ModuleTxSource};
use stube_sdk::BoxFuture;
use stube_sdk::CORE_ID;
use stube_sdk::HouseholdId;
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

/// Serializes keyed enqueues and retries for a deduplication key across runners and REST.
///
/// # Errors
///
/// The database failed to acquire the transaction-scoped lock.
pub async fn lock_retry_dedup(
    conn: &mut PgConnection,
    household: Option<HouseholdId>,
    kind: &str,
    dedup_key: &str,
) -> Result<(), sqlx::Error> {
    lock_retry_lineage(conn, household, kind, dedup_key, None).await
}

/// Serializes keyed enqueues and retries for one automation lineage; ordinary work
/// (`None`) keeps the original three-field lock key.
///
/// # Errors
///
/// The database failed to acquire the transaction-scoped lock.
pub async fn lock_retry_lineage(
    conn: &mut PgConnection,
    household: Option<HouseholdId>,
    kind: &str,
    dedup_key: &str,
    automation_parent: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let lock_key = match automation_parent {
        Some(parent) => serde_json::json!([household, kind, dedup_key, parent]).to_string(),
        None => serde_json::json!([household, kind, dedup_key]).to_string(),
    };
    sqlx::query(
        "SELECT pg_advisory_xact_lock( \
           hashtextextended('stube/jobs/retry/' || $1, 0))",
    )
    .bind(lock_key)
    .execute(conn)
    .await?;
    Ok(())
}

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
    if state == "scheduled" {
        // Finalizers for duplicate keys can otherwise lock their own rows first and
        // then deadlock while cancelling one another. Serialize those retries before
        // taking any job-row lock.
        let waiting: Option<(Option<String>, Option<Uuid>)> = sqlx::query_as(
            "SELECT dedup_key, automation_parent FROM core.jobs \
             WHERE id = $1 AND claim_token = $2 AND state = 'running' \
               AND NOT cancel_requested",
        )
        .bind(job.id)
        .bind(job.claim_token)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some((Some(dedup_key), automation_parent)) = waiting {
            lock_retry_lineage(
                conn,
                job.household,
                &job.kind,
                &dedup_key,
                automation_parent,
            )
            .await?;
        }
        let current: Option<(Option<String>, Option<Uuid>)> = sqlx::query_as(
            "SELECT dedup_key, automation_parent FROM core.jobs \
             WHERE id = $1 AND claim_token = $2 AND state = 'running' \
               AND NOT cancel_requested FOR UPDATE",
        )
        .bind(job.id)
        .bind(job.claim_token)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some((Some(dedup_key), automation_parent)) = current {
            // Running duplicates stay leased, but their next non-success outcome must not
            // schedule after this retry claims the key.
            sqlx::query(
                "UPDATE core.jobs SET \
                     state = CASE WHEN state = 'running' THEN state ELSE 'cancelled' END, \
                     error_code = CASE WHEN state = 'running' THEN error_code ELSE 'superseded' END, \
                     cancel_requested = CASE WHEN state = 'running' THEN true ELSE cancel_requested END, \
                     updated_at = now(), \
                     finished_at = CASE WHEN state = 'running' THEN finished_at ELSE now() END \
                 WHERE household_id IS NOT DISTINCT FROM $1 AND kind = $2 \
                   AND dedup_key = $3 AND automation_parent IS NOT DISTINCT FROM $4 \
                   AND id < $5 \
                   AND state IN ('scheduled', 'pending', 'running')",
            )
            .bind(job.household)
            .bind(&job.kind)
            .bind(dedup_key)
            .bind(automation_parent)
            .bind(job.id)
            .execute(&mut *conn)
            .await?;
        }
    }
    // A retry whose dedup key was enqueued again while it ran is superseded by that
    // newer job because it would collide on `jobs_dedup`. A job whose
    // cancellation was requested ends `cancelled` unless it succeeded: a `Done` that
    // raced the cancel stays `succeeded` (D5).
    sqlx::query_scalar(
        "WITH s AS (SELECT $3 = 'scheduled' AND EXISTS ( \
                       SELECT 1 FROM core.jobs j, core.jobs d \
                       WHERE j.id = $1 AND j.dedup_key IS NOT NULL \
                         AND d.household_id IS NOT DISTINCT FROM j.household_id \
                         AND d.kind = j.kind AND d.dedup_key = j.dedup_key \
                         AND d.automation_parent IS NOT DISTINCT FROM j.automation_parent \
                         AND d.state IN ('scheduled', 'pending') AND d.id > j.id) \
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
/// for a household job, in which a job that goes `dead` publishes
/// `dev.stube.core.job.dead-lettered` (D5, D9), and an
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
        if mine.as_deref() == Some("dead") {
            crate::events::dead_lettered(tx.conn(), household, job.id)
                .await
                .map_err(|error| {
                    tracing::error!(job.id = %job.id, %error, "dead-letter event not published");
                    RecordError::DeadLetter
                })?;
        }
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
    /// Publishing `job.dead-lettered` failed; the transaction rolled back, so the job
    /// stays `running` until its lease expires and the claim loop recovers it.
    #[error("publishing the dead-letter event failed")]
    DeadLetter,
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

/// The attempts one process runs, so its shutdown can cancel them and hand what is still
/// running back to `pending` (D5).
#[derive(Debug)]
pub struct Running {
    state: Mutex<State>,
    /// The attempts still running, so a shutdown can wait for them.
    live: watch::Sender<usize>,
}

#[derive(Debug, Default)]
struct State {
    /// The cancellation channel of every attempt this process claimed, by claim token.
    /// Entries stay after their attempt ends: the shutdown's update is fenced on the
    /// token and `state = 'running'`, so a finished attempt is simply not matched.
    claims: BTreeMap<Uuid, watch::Sender<bool>>,
    /// The subset of `claims` still running.
    live: BTreeSet<Uuid>,
    shutting_down: bool,
}

impl Default for Running {
    fn default() -> Self {
        let (live, _) = watch::channel(0);
        Self {
            state: Mutex::default(),
            live,
        }
    }
}

impl Running {
    /// Registers attempt `token` and returns the channel its `cancelled()` fires on. A
    /// claim made while shutting down is cancelled at once. Call this before spawning the
    /// attempt, so a shutdown that runs meanwhile already knows about it.
    pub fn begin(&self, token: Uuid) -> watch::Receiver<bool> {
        let (cancel, cancelled) = watch::channel(false);
        let live = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if state.shutting_down {
                cancel.send_replace(true);
            }
            state.claims.insert(token, cancel);
            state.live.insert(token);
            state.live.len()
        };
        let _ = self.live.send_replace(live);
        cancelled
    }

    /// Attempt `token` ended.
    pub fn finish(&self, token: Uuid) {
        let live = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.live.remove(&token);
            state.live.len()
        };
        let _ = self.live.send_replace(live);
    }

    /// Fires `cancelled()` for attempt `token`, so its handler stops early.
    pub fn cancel(&self, token: Uuid) {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cancel) = state.claims.get(&token) {
            cancel.send_replace(true);
        }
    }

    /// Fires `cancelled()` for every running attempt and for every attempt this process
    /// claims from now on.
    pub fn cancel_all(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.shutting_down = true;
        for cancel in state.claims.values() {
            cancel.send_replace(true);
        }
    }

    /// Every claim token this process made, running or not.
    #[must_use]
    pub fn tokens(&self) -> Vec<Uuid> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.claims.keys().copied().collect()
    }

    /// Resolves once no attempt is running. A new attempt starts the wait again.
    pub async fn wait_idle(&self) {
        let mut live = self.live.subscribe();
        let _ = live.wait_for(|live| *live == 0).await;
    }
}

/// Returns the attempts `tokens` to `pending`, undoing the claim's attempt increment and
/// clearing the claim token, so a stale attempt cannot complete the job (D5). Attempts
/// that ended or moved on meanwhile do not match.
///
/// # Errors
///
/// The database failed.
pub async fn return_unfinished(db: &Db, tokens: &[Uuid]) -> Result<u64, stube_db::DbError> {
    if tokens.is_empty() {
        return Ok(0);
    }
    let mut tx = db.instance_tx().await?;
    let returned = sqlx::query(
        "UPDATE core.jobs SET state = 'pending', attempt = greatest(attempt - 1, 0), \
                claim_token = NULL, lease_expires_at = NULL, updated_at = now() \
         WHERE claim_token = ANY($1) AND state = 'running'",
    )
    .bind(tokens)
    .execute(tx.conn())
    .await?;
    tx.commit().await?;
    Ok(returned.rows_affected())
}

/// Deregisters an attempt when its task ends, however it ends, so a shutdown never waits
/// for a finished handler.
struct Claim {
    running: Arc<Running>,
    token: Uuid,
}

impl Claim {
    fn tracked(running: Arc<Running>, token: Uuid) -> Self {
        Self { running, token }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.running.finish(self.token);
    }
}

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
                 WHERE id = $1 AND claim_token = $2 AND state = 'running' \
                   AND NOT cancel_requested",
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

/// Waits until no transaction that was told this keyed job is still waiting is open, so
/// the handler sees what that transaction changed. Such a transaction holds the key's
/// lock until it ends; one that takes the lock later finds the job running and enqueues
/// another. The lock is queued for in turn, so steady enqueues cannot keep the job back.
async fn wait_for_enqueuers(db: &Db, job: &Claimed, dedup_key: &str) {
    loop {
        let wait = async {
            let mut tx = db.instance_tx().await?;
            lock_retry_lineage(
                tx.conn(),
                job.household,
                &job.kind,
                dedup_key,
                job.automation_parent,
            )
            .await?;
            tx.commit().await
        };
        match wait.await {
            Ok(()) => return,
            // Usually the statement timeout, behind a long transaction.
            Err(error) => {
                tracing::debug!(job.id = %job.id, %error, "still waiting for the job's enqueuers");
            }
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Runs one claimed attempt to its end: waits for the transactions that asked for the job
/// again, calls the handler, heartbeats every `lease / 3`, and records the outcome fenced
/// on the claim token. When a heartbeat finds the claim lost, `cancelled()` fires and the
/// outcome is dropped.
pub async fn run_claimed(
    db: Db,
    registry: Arc<KindRegistry>,
    metrics: JobMetrics,
    job: Claimed,
    cancelled: watch::Receiver<bool>,
    running: Arc<Running>,
) {
    let _claim = Claim::tracked(Arc::clone(&running), job.claim_token);
    let Some(info) = registry.get(&job.kind) else {
        // The claim only takes known kinds.
        tracing::error!(job.id = %job.id, kind = %job.kind, "claimed a job without a handler");
        return;
    };
    let lease = info.kind.lease;
    let completed = Arc::new(AtomicBool::new(false));
    let control = Arc::new(Control {
        id: job.id,
        token: job.claim_token,
        cancelled: cancelled.clone(),
        completed: Arc::clone(&completed),
    });
    let attempt = u32::try_from(job.attempt).unwrap_or(0);
    let mut ctx = JobCtx::new(job.id, &job.kind, job.household, attempt, control)
        .with_automation_parent(job.automation_parent);
    if let Some(dispatcher) = crate::dispatch::dispatcher(&registry, &job) {
        ctx = ctx.with_action_dispatcher(dispatcher);
    }
    let run = info.kind.handler.clone();
    let (waiting_db, waiting_job, mut stop) = (db.clone(), job.clone(), cancelled);
    let mut handler = tokio::spawn(async move {
        if let Some(key) = &waiting_job.dedup_key {
            tokio::select! {
                () = wait_for_enqueuers(&waiting_db, &waiting_job, key) => {}
                _ = stop.wait_for(|stop| *stop) => {
                    return JobOutcome::Retry { after: None, code: ErrorCode::CANCELLED };
                }
            }
        }
        run.run(ctx, waiting_job.payload).await
    });
    let mut ticker = tokio::time::interval(lease / 3);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ticker.tick().await;
    let mut last_beat = tokio::time::Instant::now();
    let outcome = loop {
        tokio::select! {
            result = &mut handler => {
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
                            running.cancel(job.claim_token);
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
                    running.cancel(job.claim_token);
                    handler.abort();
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

/// Runs queue `queue` with `concurrency` permits until `stop` turns true: waits for a free
/// permit and a wakeup (`LISTEN core_jobs`, or a [`POLL`]), promotes due jobs, claims up
/// to the free permits and runs each claimed job in its own task.
pub async fn run_queue(
    db: Db,
    registry: Arc<KindRegistry>,
    metrics: JobMetrics,
    queue: String,
    concurrency: usize,
    running: Arc<Running>,
    mut stop: watch::Receiver<bool>,
) {
    let permits = Arc::new(Semaphore::new(concurrency));
    let mut listener = None;
    let mut listen_after = tokio::time::Instant::now();
    while !*stop.borrow() {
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
                return;
            };
            let db = db.clone();
            let registry = Arc::clone(&registry);
            let metrics = metrics.clone();
            // Before spawning: a shutdown that runs meanwhile must know the attempt.
            let cancelled = running.begin(job.claim_token);
            let running = Arc::clone(&running);
            tokio::spawn(async move {
                run_claimed(db, registry, metrics, job, cancelled, running).await;
                drop(permit);
            });
        }
        if full && free > 0 {
            // More may be waiting: claim again as soon as a permit is free.
            tokio::select! {
                _ = permits.acquire() => {}
                changed = stop.changed() => if changed.is_err() { return },
            }
            continue;
        }
        tokio::select! {
            () = wakeup(&mut listener) => {}
            () = tokio::time::sleep(POLL) => {}
            changed = stop.changed() => if changed.is_err() { return },
        }
    }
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

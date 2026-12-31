//! Promotion and claiming, both in instance scope (D4, D5).
//!
//! Promotion turns due `scheduled` jobs into `pending` ones and gives each its fair
//! `vstart`: start-time fair queuing per bucket `(queue, household, priority)`, without a
//! clock table. A bucket's next job starts at `greatest(tail + 1, head)`, where `head` is
//! the queue's lowest pending `vstart` and `tail` the bucket's highest; both are single
//! index probes. The claim takes the lowest `vstart` first.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use stube_db::InstanceTx;
use stube_sdk::HouseholdId;
use stube_sdk::jobs::JobId;

use crate::registry::KindRegistry;
use uuid::Uuid;

/// Jobs promoted per transaction.
pub const PROMOTE_BATCH: i64 = 500;

/// The promotion statement; `$1` is the batch size. Public for plan tests.
pub const PROMOTE_SQL: &str = "WITH due AS ( \
           SELECT id, queue, household_id, priority, run_at FROM core.jobs \
           WHERE state = 'scheduled' AND run_at <= now() \
           ORDER BY run_at, id LIMIT $1 FOR UPDATE SKIP LOCKED \
         ), buckets AS ( \
           SELECT DISTINCT queue, household_id, priority FROM due \
         ), starts AS ( \
           SELECT b.queue, b.household_id, b.priority, coalesce(greatest( \
             CASE WHEN b.household_id IS NULL THEN \
               (SELECT j.vstart FROM core.jobs j \
                WHERE j.state = 'pending' AND j.queue = b.queue AND j.household_id IS NULL \
                  AND j.priority = b.priority ORDER BY j.vstart DESC NULLS LAST LIMIT 1) \
             ELSE \
               (SELECT j.vstart FROM core.jobs j \
                WHERE j.state = 'pending' AND j.queue = b.queue \
                  AND j.household_id = b.household_id AND j.priority = b.priority \
                ORDER BY j.vstart DESC NULLS LAST LIMIT 1) \
             END + 1, \
             (SELECT j.vstart FROM core.jobs j \
              WHERE j.state = 'pending' AND j.queue = b.queue ORDER BY j.vstart LIMIT 1) \
           ), 0) AS start \
           FROM buckets b \
         ), numbered AS ( \
           SELECT d.id, s.start + row_number() OVER ( \
             PARTITION BY d.queue, d.household_id, d.priority ORDER BY d.run_at, d.id) - 1 \
             AS vstart \
           FROM due d JOIN starts s ON s.queue = d.queue AND s.priority = d.priority \
             AND s.household_id IS NOT DISTINCT FROM d.household_id \
         ) \
         UPDATE core.jobs j SET state = 'pending', vstart = n.vstart, updated_at = now() \
         FROM numbered n WHERE j.id = n.id \
         RETURNING j.queue";

/// Makes up to [`PROMOTE_BATCH`] due `scheduled` jobs `pending` with a fair `vstart`
/// and wakes the claim loops of their queues. Only one promoter works at a time, so two
/// processes never hand out the same `vstart` twice; the others return 0.
///
/// # Errors
///
/// The database failed.
pub async fn promote_due(tx: &mut InstanceTx) -> Result<u64, sqlx::Error> {
    let leader: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtext('core.jobs.promote'))")
            .fetch_one(tx.conn())
            .await?;
    if !leader {
        return Ok(0);
    }
    let queues: Vec<String> = sqlx::query_scalar(PROMOTE_SQL)
        .bind(PROMOTE_BATCH)
        .fetch_all(tx.conn())
        .await?;
    let promoted = queues.len() as u64;
    let mut woken = queues;
    woken.sort_unstable();
    woken.dedup();
    sqlx::query("SELECT pg_notify('core_jobs', q) FROM unnest($1::text[]) AS q")
        .bind(&woken)
        .execute(tx.conn())
        .await?;
    Ok(promoted)
}

/// Gives the waiting jobs whose kind now runs on another queue to that queue. An older
/// server wrote them; no claim loop would find them, and a keyed one would swallow every
/// later enqueue. They turn `scheduled`, so promotion gives them a place in the new queue.
/// Returns how many moved.
///
/// # Errors
///
/// The database failed.
pub async fn move_to_current_queues(
    tx: &mut InstanceTx,
    registry: &KindRegistry,
) -> Result<u64, sqlx::Error> {
    let (kinds, queues): (Vec<&str>, Vec<&str>) = registry
        .queues()
        .flat_map(|queue| {
            registry
                .on_queue(queue)
                .map(move |info| (info.kind.kind.as_str(), queue))
        })
        .unzip();
    let moved = sqlx::query(
        "WITH misplaced AS MATERIALIZED ( \
           SELECT j.id, k.queue FROM core.jobs j \
           JOIN unnest($1::text[], $2::text[]) AS k(kind, queue) ON k.kind = j.kind \
           WHERE j.state IN ('scheduled', 'pending') AND j.queue <> k.queue \
           FOR UPDATE OF j SKIP LOCKED) \
         UPDATE core.jobs j SET queue = m.queue, state = 'scheduled', updated_at = now() \
         FROM misplaced m WHERE j.id = m.id",
    )
    .bind(&kinds)
    .bind(&queues)
    .execute(tx.conn())
    .await?;
    Ok(moved.rows_affected())
}

/// A job this process now runs, fenced by its claim token.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Claimed {
    /// The job.
    pub id: JobId,
    /// Its household; `None` for instance jobs.
    pub household: Option<HouseholdId>,
    /// The kind.
    pub kind: String,
    /// The payload, as JSON.
    pub payload: String,
    /// The deduplication key, if the job was enqueued with one.
    pub dedup_key: Option<String>,
    /// This attempt's number, starting at 1.
    pub attempt: i32,
    /// The attempt limit.
    pub max_attempts: i32,
    /// The host-stamped automation parent, if this job carries one.
    pub automation_parent: Option<Uuid>,
    /// Fences every later write of this attempt.
    pub claim_token: Uuid,
    /// How long the job waited between being due and this claim.
    pub waited: Duration,
}

impl fmt::Debug for Claimed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Claimed")
            .field("id", &self.id)
            .field("household", &self.household)
            .field("kind", &self.kind)
            .field("attempt", &self.attempt)
            .field("max_attempts", &self.max_attempts)
            .field("waited", &self.waited)
            .finish_non_exhaustive()
    }
}

type ClaimedRow = (
    JobId,
    Option<HouseholdId>,
    String,
    String,
    Option<String>,
    i32,
    i32,
    Option<Uuid>,
    Uuid,
    f64,
);

/// Claims up to `limit` pending jobs of `queue` in fair order, each with its kind's
/// lease. Only kinds this process has a handler for (`registry`) are claimed. Jobs of a
/// module the household turned off, and jobs of a household being deleted, stay
/// `pending` (R51, D9).
///
/// # Errors
///
/// The database failed.
pub async fn claim(
    tx: &mut InstanceTx,
    queue: &str,
    registry: &KindRegistry,
    limit: i64,
) -> Result<Vec<Claimed>, sqlx::Error> {
    // A map: every kind once, each with exactly one lease.
    let kinds: BTreeMap<String, Duration> = registry.kinds_on(queue);
    let default_off: Vec<&str> = registry.default_off_modules().collect();
    let (names, lease_secs): (Vec<&str>, Vec<f64>) = kinds
        .iter()
        .map(|(kind, lease)| (kind.as_str(), lease.as_secs_f64()))
        .unzip();
    let rows: Vec<ClaimedRow> = sqlx::query_as(
        // A MATERIALIZED CTE runs the locking subquery once; inside `WHERE id IN (…)` the
        // planner may run it again per row and claim more than `limit` jobs.
        "WITH c AS MATERIALIZED ( \
           SELECT c.id FROM core.jobs c \
           WHERE c.state = 'pending' AND c.queue = $1 AND c.kind = ANY($2) \
             AND (c.household_id IS NULL OR coalesce( \
                   (SELECT m.enabled FROM core.household_modules m \
                    WHERE m.household_id = c.household_id AND m.module_id = c.module), \
                   c.module <> ALL($5))) \
             AND (c.household_id IS NULL OR NOT EXISTS ( \
                   SELECT 1 FROM core.households h \
                   WHERE h.id = c.household_id AND h.deleted_at IS NOT NULL)) \
           ORDER BY c.vstart, c.priority DESC, c.id \
           LIMIT $4 FOR UPDATE SKIP LOCKED) \
         UPDATE core.jobs j SET state = 'running', attempt = attempt + 1, \
                claim_token = gen_random_uuid(), updated_at = now(), \
                lease_expires_at = now() + make_interval(secs => ( \
                  SELECT l.secs FROM unnest($2::text[], $3::float8[]) AS l(kind, secs) \
                  WHERE l.kind = j.kind)) \
         FROM c WHERE j.id = c.id \
         RETURNING j.id, j.household_id, j.kind, j.payload::text, j.dedup_key, j.attempt, \
                   j.max_attempts, j.automation_parent, j.claim_token, \
                   greatest(extract(epoch FROM now() - j.run_at), 0)::float8",
    )
    .bind(queue)
    .bind(&names)
    .bind(&lease_secs)
    .bind(limit)
    .bind(&default_off)
    .fetch_all(tx.conn())
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                id,
                household,
                kind,
                payload,
                dedup_key,
                attempt,
                max_attempts,
                automation_parent,
                claim_token,
                waited,
            )| Claimed {
                id,
                household,
                kind,
                payload,
                dedup_key,
                attempt,
                max_attempts,
                automation_parent,
                claim_token,
                waited: Duration::from_secs_f64(waited),
            },
        )
        .collect())
}

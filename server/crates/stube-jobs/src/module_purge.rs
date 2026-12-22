//! Removing a purged module's jobs, schedules and lanes (D9, task 15.2).
//!
//! The delivery of `dev.stube.core.module.purged` only enqueues; the instance job does the
//! work. It touches what was written up to the purge, since the owner may turn the module
//! on again before it runs, and only rows of that module, so the core's own jobs, the
//! other cleanups among them, stay.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_db::{Db, DbError};
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventSubscriber, SubscriberScope,
};
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::{BoxFuture, CORE_ID, Contributions, HouseholdId, ModuleError};
use time::OffsetDateTime;

use crate::{KindRegistry, enqueue_instance_in};

/// The instance job that removes them.
pub const KIND: &str = "core.jobs-module-purge";
/// The subscriber that enqueues it.
pub const SUBSCRIBER: &str = "core.jobs-module-purge";

/// Jobs deleted per transaction.
const BATCH: i64 = 1000;

/// The core database, or `None` until startup migrated it.
type Database = Arc<dyn Fn() -> Option<Db> + Send + Sync>;

#[derive(Serialize, Deserialize)]
struct Payload {
    household: HouseholdId,
    module: String,
    #[serde(with = "time::serde::rfc3339")]
    before: OffsetDateTime,
    /// The purge event's place in the log, once sequenced.
    position: Option<i64>,
}

/// The job kind and the subscriber, over the database `db` returns.
pub fn parts(db: impl Fn() -> Option<Db> + Send + Sync + 'static) -> (JobKind, EventSubscriber) {
    // Never dead-lettered: what it leaves behind would run on a module turned on again.
    let job = JobKind::new(KIND, Arc::new(Purge(Arc::new(db))))
        .lease(Duration::from_secs(300))
        .max_attempts(i32::MAX.unsigned_abs());
    let mut kinds = KindRegistry::default();
    kinds.register(CORE_ID, job.clone());
    let subscriber = EventSubscriber::new(
        SUBSCRIBER,
        ["dev.stube.core.module.purged"],
        Arc::new(Enqueue(kinds)),
    )
    .scope(SubscriberScope::Instance);
    (job, subscriber)
}

/// Contributes [`parts`].
pub fn contribute(
    db: impl Fn() -> Option<Db> + Clone + Send + Sync + 'static,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    move |contributions| {
        let (job, subscriber) = parts(db.clone());
        contributions.add(job);
        contributions.add(subscriber);
        Ok(())
    }
}

struct Enqueue(KindRegistry);

impl std::fmt::Debug for Enqueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Enqueue").finish_non_exhaustive()
    }
}

impl EventHandler for Enqueue {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(module) = event.data.get("module").and_then(|module| module.as_str()) else {
                return Err(code("payload-invalid"));
            };
            // The database's time of the purge, the clock that stamps jobs and schedules.
            let (before, position): (OffsetDateTime, Option<i64>) =
                sqlx::query_as("SELECT created_at, position FROM core.events WHERE id = $1")
                    .bind(event.id.uuid())
                    .fetch_one(tx.conn())
                    .await
                    .map_err(|_| code("database-error"))?;
            let payload = serde_json::to_string(&Payload {
                household: event.household,
                module: module.to_owned(),
                before,
                position,
            })
            .map_err(|_| code("payload-invalid"))?;
            // Per event: a later purge has a later cutoff and needs its own job.
            let key = format!("module:{module}:{}:{}", event.household, event.id.uuid());
            enqueue_instance_in(
                tx.conn(),
                &self.0,
                EnqueueRequest::new(KIND, payload).dedup_key(key),
            )
            .await
            .map(|_| ())
            .map_err(|_| code("enqueue-failed"))
        })
    }
}

/// One batch: asks the module's running jobs to stop, deletes up to [`BATCH`] of its other
/// jobs, its schedules, and moves its subscribers' lanes past the purge. Returns how many
/// jobs it deleted and whether one is still running.
async fn purge_batch(db: &Db, purge: &Payload) -> Result<(u64, bool), DbError> {
    let mut tx = db.instance_tx().await?;
    sqlx::query(
        "UPDATE core.jobs SET cancel_requested = true, updated_at = now() \
         WHERE household_id = $1 AND module = $2 AND created_at <= $3 \
           AND state = 'running' AND NOT cancel_requested",
    )
    .bind(purge.household)
    .bind(&purge.module)
    .bind(purge.before)
    .execute(tx.conn())
    .await?;
    let deleted = sqlx::query(
        "DELETE FROM core.jobs WHERE id IN ( \
           SELECT id FROM core.jobs \
            WHERE household_id = $1 AND module = $2 AND created_at <= $3 \
              AND state <> 'running' \
            LIMIT $4) \
           AND state <> 'running'",
    )
    .bind(purge.household)
    .bind(&purge.module)
    .bind(purge.before)
    .bind(BATCH)
    .execute(tx.conn())
    .await?
    .rows_affected();
    sqlx::query(
        "DELETE FROM core.job_schedules \
         WHERE household_id = $1 AND module = $2 AND updated_at <= $3",
    )
    .bind(purge.household)
    .bind(&purge.module)
    .bind(purge.before)
    .execute(tx.conn())
    .await?;
    // Advanced, not deleted: a lane also holds what came after the purge. The purge event
    // itself stays ahead of the cursor.
    if let Some(position) = purge.position {
        sqlx::query(
            "UPDATE core.event_lanes SET position = $3, attempt = 0, first_failed_at = NULL, \
                    error_code = NULL, next_attempt_at = now() \
             WHERE household_id = $1 AND starts_with(subscriber, $2 || '.') AND position < $3",
        )
        .bind(purge.household)
        .bind(&purge.module)
        .bind(position - 1)
        .execute(tx.conn())
        .await?;
    }
    let running: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.jobs \
          WHERE household_id = $1 AND module = $2 AND created_at <= $3 AND state = 'running')",
    )
    .bind(purge.household)
    .bind(&purge.module)
    .bind(purge.before)
    .fetch_one(tx.conn())
    .await?;
    tx.commit().await?;
    Ok((deleted, running))
}

struct Purge(Database);

impl std::fmt::Debug for Purge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Purge").finish_non_exhaustive()
    }
}

impl JobHandler for Purge {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let db = (self.0)();
        Box::pin(async move {
            // Only the core's delivery enqueues this, as an instance job.
            let purge = serde_json::from_str::<Payload>(&payload);
            let (Ok(purge), None) = (purge, job.scope()) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let retry = |name| JobOutcome::Retry {
                after: Some(Duration::from_secs(5)),
                code: code(name),
            };
            let Some(db) = db else {
                return retry("not-ready");
            };
            loop {
                match purge_batch(&db, &purge).await {
                    Ok((deleted, _)) if deleted == BATCH.unsigned_abs() => {}
                    // The next attempt deletes it once it has stopped.
                    Ok((_, true)) => return retry("jobs-running"),
                    Ok((_, false)) => return JobOutcome::Done,
                    Err(error) => {
                        tracing::warn!(
                            module = purge.module,
                            %error,
                            "removing a purged module's jobs failed"
                        );
                        return retry("database-error");
                    }
                }
            }
        })
    }
}

fn code(name: &'static str) -> ErrorCode {
    ErrorCode::new(name).unwrap_or(ErrorCode::PANICKED)
}

//! Snapshot backfill (D12): a subscriber that declares `backfill` receives the household's
//! current objects as `<prefix>.snapshot` events before the live events that follow, so a
//! subscriber added late — or re-enabled after having its data purged — still converges.
//!
//! A run is one instance job per (subscriber, household). It pages each source the
//! subscriber backfills in the subscriber's household transaction, delivers every record
//! to its handler, and stores the source's cursor, so a crash resumes at the stored page.
//! While the lane's `backfill_state` is not `none`, the lane loop delivers nothing live;
//! when the run finishes the lane resumes from `backfill_from`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use stube_db::{Db, InstanceTx, ModuleTxSource};
use stube_sdk::events::{DeliveryTx, EventEnvelope};
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::scope::{TxScope, TxSource};
use stube_sdk::{BoxFuture, HouseholdId, SnapshotPage};
use uuid::Uuid;

use crate::enqueue::{enqueue_instance, lock_shared};
use crate::registry::KindRegistry;
use crate::subscriptions::{SubscriberInfo, module_enabled};

/// Host adapter that invokes a module's snapshot contribution with its host-minted
/// `ModuleCtx` while using the supplied household transaction.
pub trait SnapshotPager: Send + Sync {
    /// Reads one stable page from the module source.
    fn page<'a>(
        &'a self,
        module: &'a str,
        prefix: &'a str,
        tx: &'a mut stube_sdk::HouseholdTx,
        after: Option<&'a str>,
        limit: u32,
    ) -> BoxFuture<'a, Result<SnapshotPage, stube_sdk::Problem>>;
}

/// The payload of one backfill queue job.
#[derive(Debug, Deserialize)]
struct Payload {
    subscriber: String,
    household: HouseholdId,
    #[serde(default)]
    generation: i64,
}

/// The runtime adapter for `core.event-backfill`.
pub struct BackfillWorker {
    db: Db,
    subscribers: BTreeMap<String, SubscriberInfo>,
    sources: BTreeMap<String, Vec<(String, String)>>,
    default_off: Vec<String>,
    pager: Arc<dyn SnapshotPager>,
}

/// Outcome of processing a subscriber-household snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackfillResult {
    /// The lane completed or was already complete.
    Complete,
    /// The module is disabled; the queue job should retry after re-enable.
    Disabled,
    /// The job was cancelled before it completed.
    Cancelled,
}

impl std::fmt::Debug for BackfillWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackfillWorker")
            .field("subscribers", &self.subscribers.keys().collect::<Vec<_>>())
            .field("sources", &self.sources)
            .finish_non_exhaustive()
    }
}

impl BackfillWorker {
    /// Creates a worker with host-provided snapshot paging.
    #[must_use]
    pub fn new(
        db: Db,
        subscribers: impl IntoIterator<Item = SubscriberInfo>,
        sources: impl IntoIterator<Item = (String, String)>,
        default_off: impl IntoIterator<Item = String>,
        pager: Arc<dyn SnapshotPager>,
    ) -> Self {
        let subscribers: BTreeMap<_, _> = subscribers
            .into_iter()
            .map(|subscriber| (subscriber.subscriber.name.clone(), subscriber))
            .collect();
        let mut by_subscriber: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for (module, prefix) in sources {
            for subscriber in subscribers.values().filter(|info| {
                info.subscriber.backfill && info.matches(&format!("{prefix}.snapshot"))
            }) {
                by_subscriber
                    .entry(subscriber.subscriber.name.clone())
                    .or_default()
                    .push((module.clone(), prefix.clone()));
            }
        }
        for sources in by_subscriber.values_mut() {
            sources.sort_by(|left, right| left.1.cmp(&right.1));
        }
        Self {
            db,
            subscribers,
            sources: by_subscriber,
            default_off: default_off.into_iter().collect(),
            pager,
        }
    }

    /// Creates the core job kind.
    #[must_use]
    pub fn kind(self) -> JobKind {
        JobKind::new(KIND, Arc::new(self)).queue(QUEUE)
    }

    /// Runs one subscriber-household backfill to completion.
    ///
    /// # Errors
    ///
    /// The database failed, the household transaction could not be opened, or a source
    /// or handler failed.
    pub async fn run(
        &self,
        subscriber: &str,
        household: HouseholdId,
    ) -> Result<BackfillResult, stube_db::DbError> {
        let mut tx = self.db.instance_tx().await?;
        let generation: Option<i64> = sqlx::query_scalar(
            "SELECT backfill_generation FROM core.event_lanes \
             WHERE subscriber = $1 AND household_id = $2",
        )
        .bind(subscriber)
        .bind(household)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        let Some(generation) = generation else {
            return Ok(BackfillResult::Complete);
        };
        self.run_payload(
            Payload {
                subscriber: subscriber.to_owned(),
                household,
                generation,
            },
            std::future::pending(),
        )
        .await
    }

    async fn run_payload(
        &self,
        payload: Payload,
        cancelled: impl Future<Output = ()>,
    ) -> Result<BackfillResult, stube_db::DbError> {
        let Some(subscriber) = self.subscribers.get(&payload.subscriber) else {
            tracing::warn!(subscriber = %payload.subscriber, "backfill subscriber is missing");
            return Ok(BackfillResult::Complete);
        };
        let sources = self
            .sources
            .get(&payload.subscriber)
            .map_or(&[][..], Vec::as_slice);
        let mut cancelled = std::pin::pin!(cancelled);
        loop {
            let mut state_tx = self.db.instance_tx().await?;
            let row: Option<(String, i64, Option<String>, i64)> = sqlx::query_as(
                "SELECT backfill_state, backfill_from, backfill_cursor, backfill_generation \
                 FROM core.event_lanes WHERE subscriber = $1 AND household_id = $2",
            )
            .bind(&payload.subscriber)
            .bind(payload.household)
            .fetch_optional(state_tx.conn())
            .await?;
            state_tx.commit().await?;
            let Some((state, backfill_from, cursor, generation)) = row else {
                return Ok(BackfillResult::Complete);
            };
            if generation != payload.generation {
                return Ok(BackfillResult::Complete);
            }
            if state == "none" {
                return Ok(BackfillResult::Complete);
            }
            let (source_index, after): (usize, Option<String>) = cursor
                .as_deref()
                .and_then(|cursor| serde_json::from_str(cursor).ok())
                .unwrap_or((0, None));
            if source_index >= sources.len() {
                let mut tx = self.db.instance_tx().await?;
                sqlx::query(
                    "UPDATE core.event_lanes SET backfill_state = 'none', backfill_cursor = NULL, \
                       position = $3, target = greatest(target, $3) \
                     WHERE subscriber = $1 AND household_id = $2 \
                       AND backfill_generation = $4 AND backfill_state <> 'none'",
                )
                .bind(&payload.subscriber)
                .bind(payload.household)
                .bind(backfill_from)
                .bind(payload.generation)
                .execute(tx.conn())
                .await?;
                tx.commit().await?;
                return Ok(BackfillResult::Complete);
            }
            let defaults: Vec<&str> = self.default_off.iter().map(String::as_str).collect();
            let mut check = self.db.instance_tx().await?;
            let enabled = module_enabled(
                check.conn(),
                payload.household,
                &subscriber.module,
                &defaults,
            )
            .await?;
            check.commit().await?;
            if !enabled {
                return Ok(BackfillResult::Disabled);
            }
            tokio::select! {
                biased;
                () = &mut cancelled => return Ok(BackfillResult::Cancelled),
                result = self.process_page(&payload, subscriber, source_index, after, backfill_from) => {
                    if !result? {
                        return Ok(BackfillResult::Complete);
                    }
                }
            }
        }
    }

    /// Fences the page on the lane's generation and holds off a purge of the module
    /// until the page's transaction ends. `Some` is what [`Self::process_page`] returns
    /// without delivering: `false` for a superseded backfill, `true` for a module that
    /// is off, which the next round of the loop reports.
    async fn page_refused(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        payload: &Payload,
        module: &str,
    ) -> Result<Option<bool>, stube_db::DbError> {
        let lane: Option<(String, i64)> = sqlx::query_as(
            "SELECT backfill_state, backfill_generation FROM core.event_lanes \
             WHERE subscriber = $1 AND household_id = $2 FOR UPDATE",
        )
        .bind(&payload.subscriber)
        .bind(payload.household)
        .fetch_optional(tx.conn())
        .await?;
        if !lane
            .is_some_and(|(state, generation)| generation == payload.generation && state != "none")
        {
            return Ok(Some(false));
        }
        lock_shared(tx.conn(), payload.household, module).await?;
        let defaults: Vec<&str> = self.default_off.iter().map(String::as_str).collect();
        let enabled = module_enabled(tx.conn(), payload.household, module, &defaults).await?;
        Ok((!enabled).then_some(true))
    }

    async fn process_page(
        &self,
        payload: &Payload,
        subscriber: &SubscriberInfo,
        source_index: usize,
        after: Option<String>,
        backfill_from: i64,
    ) -> Result<bool, stube_db::DbError> {
        let sources = self
            .sources
            .get(&payload.subscriber)
            .map_or(&[][..], Vec::as_slice);
        let (module, prefix) = &sources[source_index];
        let source = ModuleTxSource::new(self.db.clone(), module)?;
        let scope = TxScope::for_event(payload.household, format!("snapshot:{prefix}"));
        let mut tx = source.begin(&scope).await.map_err(|problem| {
            tracing::warn!(problem = %problem.type_uri(), "opening snapshot household transaction failed");
            stube_db::DbError::from(sqlx::Error::Protocol(problem.type_uri().to_owned()))
        })?;
        if let Some(more) = self
            .page_refused(&mut tx, payload, &subscriber.module)
            .await?
        {
            tx.rollback().await.map_err(protocol)?;
            return Ok(more);
        }
        let page = self
            .pager
            .page(module, prefix, &mut tx, after.as_deref(), PAGE)
            .await
            .map_err(|problem| {
                tracing::warn!(problem = %problem.type_uri(), "reading snapshot page failed");
                stube_db::DbError::from(sqlx::Error::Protocol(problem.type_uri().to_owned()))
            })?;
        let mut delivery = DeliveryTx::household(tx, scope);
        for record in &page.records {
            let id = Uuid::new_v5(
                &Uuid::NAMESPACE_URL,
                format!(
                    "{}:{}:{}:{}",
                    record.subject, payload.subscriber, payload.household, backfill_from
                )
                .as_bytes(),
            );
            let envelope = EventEnvelope::new(
                stube_sdk::events::EventId::from_uuid(id).map_err(|error| {
                    stube_db::DbError::from(sqlx::Error::Protocol(error.to_string()))
                })?,
                payload.household,
                module,
                format!("{prefix}.snapshot"),
                record.subject.clone(),
                record.data.clone(),
                record.time,
            )
            .with_snapshot()
            .with_subject_version(record.subject_version);
            let handled = subscriber
                .subscriber
                .handler
                .handle(&mut delivery, &envelope)
                .await;
            if handled == Err(ErrorCode::NOT_SETTLED) {
                if let Some(tx) = delivery.into_household() {
                    tx.rollback().await.map_err(protocol)?;
                }
                // Without the lane and module locks, so the module can be turned off meanwhile.
                tokio::time::sleep(UNSETTLED_PAUSE).await;
                return Ok(true);
            }
            handled.map_err(|error| {
                tracing::warn!(%error, "snapshot handler failed");
                stube_db::DbError::from(sqlx::Error::Protocol(error.to_string()))
            })?;
        }
        let (next_index, next_cursor) = match page.next {
            Some(next) => (source_index, Some(next)),
            None => (source_index + 1, None),
        };
        let cursor = serde_json::to_string(&(next_index, next_cursor)).unwrap_or_default();
        let Some(mut tx) = delivery.into_household() else {
            return Ok(false);
        };
        let updated = sqlx::query(
            "UPDATE core.event_lanes SET backfill_state = 'running', backfill_cursor = $3 \
             WHERE subscriber = $1 AND household_id = $2 \
               AND backfill_generation = $4 AND backfill_state <> 'none'",
        )
        .bind(&payload.subscriber)
        .bind(payload.household)
        .bind(cursor)
        .bind(payload.generation)
        .execute(tx.conn())
        .await?;
        if updated.rows_affected() == 0 {
            tx.rollback().await.map_err(protocol)?;
            return Ok(false);
        }
        tx.commit().await.map_err(protocol)?;
        Ok(true)
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the signature `map_err` calls"
)]
fn protocol(problem: stube_sdk::Problem) -> stube_db::DbError {
    sqlx::Error::Protocol(problem.type_uri().to_owned()).into()
}

impl JobHandler for BackfillWorker {
    fn run(&self, ctx: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let worker = self.clone();
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<Payload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            match worker.run_payload(payload, ctx.cancelled()).await {
                Ok(BackfillResult::Complete) => JobOutcome::Done,
                Ok(BackfillResult::Disabled) => JobOutcome::Retry {
                    after: None,
                    code: ErrorCode::new("module-disabled").unwrap_or(ErrorCode::PANICKED),
                },
                Ok(BackfillResult::Cancelled) => JobOutcome::Retry {
                    after: None,
                    code: ErrorCode::CANCELLED,
                },
                Err(error) => {
                    tracing::warn!(job.id = %ctx.job_id(), %error, "snapshot backfill failed");
                    JobOutcome::Retry {
                        after: None,
                        code: ErrorCode::new("backfill-failed").unwrap_or(ErrorCode::PANICKED),
                    }
                }
            }
        })
    }
}

impl Clone for BackfillWorker {
    fn clone(&self) -> Self {
        Self {
            db: self.db.clone(),
            subscribers: self.subscribers.clone(),
            sources: self.sources.clone(),
            default_off: self.default_off.clone(),
            pager: Arc::clone(&self.pager),
        }
    }
}

/// The core job kind that runs one household's backfill.
pub const KIND: &str = "core.event-backfill";

/// The server-only queue that runs snapshot backfills with module contexts available.
pub const QUEUE: &str = "core-events";

/// The dedup key of one (subscriber, household) backfill run.
#[must_use]
pub fn dedup_key(subscriber: &str, household: HouseholdId) -> String {
    format!("backfill:{subscriber}:{household}")
}

/// The pause before a page is read again that a handler refused as
/// [`ErrorCode::NOT_SETTLED`].
const UNSETTLED_PAUSE: Duration = Duration::from_millis(500);

/// Records delivered per page.
pub const PAGE: u32 = 500;

/// The core lifecycle events that start a backfill (D12, cases 2 and 3).
const ENABLED: &str = "dev.stube.core.module.enabled";
const PURGED: &str = "dev.stube.core.module.purged";

/// Why a backfill could not be started.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BackfillError {
    /// The database failed.
    #[error(transparent)]
    Db(#[from] stube_db::DbError),
    /// The backfill's job kind is not registered in this process.
    #[error("the backfill job kind is not registered")]
    Unregistered,
    /// No queued backfill job could adopt the new lane generation.
    #[error("no queued backfill job accepted the new generation")]
    GenerationNotQueued,
    /// A household transaction failed; the cause is logged.
    #[error("household transaction failed: {}", .0.type_uri())]
    Household(stube_sdk::problem::Problem),
}

impl From<stube_sdk::problem::Problem> for BackfillError {
    fn from(problem: stube_sdk::problem::Problem) -> Self {
        Self::Household(problem)
    }
}

impl From<sqlx::Error> for BackfillError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

/// Starts (or restarts) `subscriber`'s backfill of `household` (D12): the lane snapshots
/// from the household's current head, and one deduplicated instance job pages the sources.
/// Returns `false`, leaving the lane alone, when the subscriber's module is disabled for
/// the household.
///
/// # Errors
///
/// The database failed, the backfill kind is registered nowhere, or no queued job
/// accepted the new generation.
pub async fn start(
    tx: &mut InstanceTx,
    registry: &KindRegistry,
    subscriber: &SubscriberInfo,
    household: HouseholdId,
    default_off: &[&str],
) -> Result<bool, BackfillError> {
    if !module_enabled(tx.conn(), household, &subscriber.module, default_off).await? {
        return Ok(false);
    }
    let generation: i64 = sqlx::query_scalar(
        "WITH head AS ( \
           SELECT coalesce(max(position), 0) AS position FROM core.events \
           WHERE household_id = $2) \
         INSERT INTO core.event_lanes \
           (subscriber, household_id, position, target, backfill_state, backfill_from, backfill_generation) \
         SELECT $1, $2, head.position, head.position, 'pending', head.position, 1 FROM head \
         ON CONFLICT (subscriber, household_id) DO UPDATE SET \
           backfill_state = 'pending', \
           backfill_from = EXCLUDED.backfill_from, \
           backfill_generation = core.event_lanes.backfill_generation + 1, \
           position = EXCLUDED.position, \
           target = greatest(core.event_lanes.target, EXCLUDED.target), \
           backfill_cursor = NULL, claim_token = NULL, lease_expires_at = NULL \
         RETURNING backfill_generation",
    )
    .bind(&subscriber.subscriber.name)
    .bind(household)
    .fetch_one(tx.conn())
    .await?;
    enqueue(tx, registry, subscriber, household, generation).await?;
    Ok(true)
}

/// Creates a backfill lane only when one does not exist, so concurrent server startups
/// cannot reset an in-progress or completed snapshot.
///
/// # Errors
///
/// The database failed, the backfill kind is not registered, or no queued job accepted
/// the new generation.
pub async fn start_if_missing(
    tx: &mut InstanceTx,
    registry: &KindRegistry,
    subscriber: &SubscriberInfo,
    household: HouseholdId,
    default_off: &[&str],
) -> Result<bool, BackfillError> {
    if !module_enabled(tx.conn(), household, &subscriber.module, default_off).await? {
        return Ok(false);
    }
    let generation: Option<i64> = sqlx::query_scalar(
        "WITH head AS ( \
           SELECT coalesce(max(position), 0) AS position FROM core.events \
           WHERE household_id = $2) \
         INSERT INTO core.event_lanes \
           (subscriber, household_id, position, target, backfill_state, backfill_from, backfill_generation) \
         SELECT $1, $2, head.position, head.position, 'pending', head.position, 1 FROM head \
         ON CONFLICT (subscriber, household_id) DO NOTHING \
         RETURNING backfill_generation",
    )
    .bind(&subscriber.subscriber.name)
    .bind(household)
    .fetch_optional(tx.conn())
    .await?;
    let Some(generation) = generation else {
        return Ok(false);
    };
    enqueue(tx, registry, subscriber, household, generation).await?;
    Ok(true)
}

async fn enqueue(
    tx: &mut InstanceTx,
    registry: &KindRegistry,
    subscriber: &SubscriberInfo,
    household: HouseholdId,
    generation: i64,
) -> Result<(), BackfillError> {
    let payload = serde_json::json!({
        "subscriber": subscriber.subscriber.name,
        "household": household,
        "generation": generation,
    })
    .to_string();
    let request = EnqueueRequest::new(KIND, payload)
        .dedup_key(dedup_key(&subscriber.subscriber.name, household));
    let id = enqueue_instance(tx, registry, request.clone())
        .await
        .map_err(|error| {
            tracing::warn!(%error, "enqueuing the backfill job failed");
            BackfillError::Unregistered
        })?;
    let updated = sqlx::query(
        "UPDATE core.jobs SET payload = jsonb_set(payload, '{generation}', to_jsonb($2::bigint), true), \
           attempt = 0, run_at = now(), error_code = NULL, updated_at = now() \
         WHERE id = $1 AND state IN ('scheduled', 'pending')",
    )
    .bind(id)
    .bind(generation)
    .execute(tx.conn())
    .await?;
    if updated.rows_affected() == 0 {
        let replacement = enqueue_instance(tx, registry, request)
            .await
            .map_err(|error| {
                tracing::warn!(%error, "enqueuing a replacement backfill job failed");
                BackfillError::Unregistered
            })?;
        let replacement_updated = sqlx::query(
            "UPDATE core.jobs SET payload = jsonb_set(payload, '{generation}', to_jsonb($2::bigint), true), \
               attempt = 0, run_at = now(), error_code = NULL, updated_at = now() \
             WHERE id = $1 AND state IN ('scheduled', 'pending')",
        )
        .bind(replacement)
        .bind(generation)
        .execute(tx.conn())
        .await?;
        if replacement_updated.rows_affected() == 0 {
            return Err(BackfillError::GenerationNotQueued);
        }
    }
    sqlx::query("SELECT pg_notify('core_jobs', $1)")
        .bind(QUEUE)
        .execute(tx.conn())
        .await?;
    Ok(())
}

/// Creates a lane for every active household that has `subscriber`'s module enabled and
/// starts its backfill (D12, case 1: registration). Households that already have a lane
/// are left alone, so a restart never restarts a finished backfill.
///
/// # Errors
///
/// The database failed, the backfill kind is registered nowhere, or no queued job
/// accepted the new generation.
pub async fn start_for_new_lanes(
    tx: &mut InstanceTx,
    registry: &KindRegistry,
    subscriber: &SubscriberInfo,
    default_off: &[&str],
) -> Result<u64, BackfillError> {
    let households: Vec<HouseholdId> = sqlx::query_scalar(
        "SELECT h.id FROM core.households h \
         WHERE h.deleted_at IS NULL \
           AND coalesce((SELECT m.enabled FROM core.household_modules m \
                         WHERE m.household_id = h.id AND m.module_id = $1), \
                        $1 <> ALL($2)) \
           AND NOT EXISTS (SELECT 1 FROM core.event_lanes l \
                           WHERE l.subscriber = $3 AND l.household_id = h.id)",
    )
    .bind(&subscriber.module)
    .bind(default_off)
    .bind(&subscriber.subscriber.name)
    .fetch_all(tx.conn())
    .await?;
    let mut started = 0;
    for household in households {
        if start_if_missing(tx, registry, subscriber, household, default_off).await? {
            started += 1;
        }
    }
    Ok(started)
}

/// Reacts to a lifecycle event the router scanned (D12, cases 2 and 3): the household
/// enabled the subscriber's module, or purged that module's data while it stays enabled.
///
/// # Errors
///
/// The database failed, the backfill kind is registered nowhere, or no queued job
/// accepted the new generation.
pub async fn on_lifecycle(
    db: &Db,
    registry: &KindRegistry,
    subscriber: &SubscriberInfo,
    event_type: &str,
    event_module: Option<&str>,
    household: HouseholdId,
    default_off: &[&str],
) -> Result<bool, BackfillError> {
    let starts = matches!(event_type, ENABLED | PURGED)
        && subscriber.subscriber.backfill
        && event_module == Some(subscriber.module.as_str());
    if !starts {
        return Ok(false);
    }
    let mut tx = db.instance_tx().await?;
    let started = on_lifecycle_in_tx(
        &mut tx,
        registry,
        subscriber,
        event_type,
        event_module,
        household,
        default_off,
    )
    .await?;
    tx.commit().await?;
    Ok(started)
}

/// Schedules a lifecycle backfill in the transaction that advances the event router.
///
/// # Errors
///
/// The database failed, the backfill kind is not registered, or no queued job accepted
/// the new generation.
pub async fn on_lifecycle_in_tx(
    tx: &mut InstanceTx,
    registry: &KindRegistry,
    subscriber: &SubscriberInfo,
    event_type: &str,
    event_module: Option<&str>,
    household: HouseholdId,
    default_off: &[&str],
) -> Result<bool, BackfillError> {
    let starts = matches!(event_type, ENABLED | PURGED)
        && subscriber.subscriber.backfill
        && event_module == Some(subscriber.module.as_str());
    if !starts {
        return Ok(false);
    }
    start(tx, registry, subscriber, household, default_off).await
}

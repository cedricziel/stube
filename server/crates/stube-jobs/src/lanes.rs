//! Delivery lanes (D7): one cursor per (subscriber, household). A lane is claimed with a
//! lease and a claim token, its events are delivered in the handler's own household
//! transaction, and the cursor advances in that transaction fenced on the token, so a
//! lost lease or a concurrent runner rolls the handler's writes back with it.

use std::sync::Arc;
use std::time::Duration;

use stube_db::{Db, InstanceTx, ModuleTxSource};
use stube_sdk::HouseholdId;
use stube_sdk::events::{DeliveryTx, RecordMatch, SubscriberScope};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::problem::Problem;
use stube_sdk::scope::{TxScope, TxSource};
use tokio::sync::watch;
use uuid::Uuid;

use crate::enqueue::lock_shared;
use crate::events::{StoredEvent, next_after};
use crate::subscriptions::{SubscriberInfo, Subscriptions, module_enabled};

/// The event type a live comparison subscriber is allowed to consume.
const COMPARISON_EVENT: &str = "dev.stube.records.record.updated";

/// How long a claim holds a lane before another runner may take it.
pub const LEASE: Duration = Duration::from_secs(60);

/// How long the lane loop sleeps between rounds.
pub const POLL: Duration = Duration::from_millis(250);

/// The backoff cap of a household delivery, in seconds.
const HOUSEHOLD_BACKOFF_CAP: i32 = 300;

/// The backoff cap of an instance delivery, in seconds; it never dead-letters.
const INSTANCE_BACKOFF_CAP: i32 = 900;

/// A lane this runner may advance, fenced by its claim token.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Lane {
    /// The subscriber.
    pub subscriber: String,
    /// The household.
    pub household: HouseholdId,
    /// The last handled position.
    pub position: i64,
    /// The highest matching position routed.
    pub target: i64,
    /// Fences this claim's advance.
    pub claim_token: Uuid,
}

/// What one delivery pass did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Delivered {
    /// The lane reached its target and its claim was released, or no deliverable event was
    /// left before the target and the claim is kept until the lease expires.
    Advanced,
    /// The claim was lost (or another runner advanced the lane); nothing was committed.
    LeaseLost,
    /// A handler failed; the lane backs off and retries.
    Failed,
}

/// Why delivering a lane failed.
#[derive(Debug, thiserror::Error)]
pub enum DeliverError {
    /// The database failed.
    #[error(transparent)]
    Db(#[from] stube_db::DbError),
    /// A household transaction could not be opened; the cause is logged.
    #[error("household transaction failed: {}", .0.type_uri())]
    Household(Problem),
    /// The delivery transaction was not the subscriber's scope, which only a bug produces.
    #[error("delivery transaction is not the subscriber's scope")]
    Scope,
    /// The lane does not match the registered subscriber or its module prefix.
    #[error("delivery lane does not match the subscriber")]
    Mismatch,
}

impl From<Problem> for DeliverError {
    fn from(problem: Problem) -> Self {
        Self::Household(problem)
    }
}

impl From<sqlx::Error> for DeliverError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

/// Claims up to `limit` due lanes of `subscriber` with a lease, skipping lanes another
/// runner holds.
///
/// # Errors
///
/// The database failed.
pub async fn claim_lanes(
    tx: &mut InstanceTx,
    subscriber: &str,
    limit: i64,
) -> Result<Vec<Lane>, sqlx::Error> {
    let rows: Vec<(String, HouseholdId, i64, i64, Uuid)> = sqlx::query_as(
        "WITH due AS ( \
           SELECT subscriber, household_id FROM core.event_lanes \
           WHERE subscriber = $1 AND position < target AND backfill_state = 'none' \
             AND next_attempt_at <= now() \
             AND (lease_expires_at IS NULL OR lease_expires_at < now()) \
           ORDER BY next_attempt_at LIMIT $2 FOR UPDATE SKIP LOCKED) \
         UPDATE core.event_lanes l \
         SET claim_token = gen_random_uuid(), \
             lease_expires_at = now() + make_interval(secs => $3) \
         FROM due WHERE l.subscriber = due.subscriber AND l.household_id = due.household_id \
         RETURNING l.subscriber, l.household_id, l.position, l.target, l.claim_token",
    )
    .bind(subscriber)
    .bind(limit)
    .bind(LEASE.as_secs_f64())
    .fetch_all(tx.conn())
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(subscriber, household, position, target, claim_token)| Lane {
                subscriber,
                household,
                position,
                target,
                claim_token,
            },
        )
        .collect())
}

/// Delivers every event of `lane` up to its target, one transaction per event: reads the
/// next matching event, calls the handler, and advances the cursor fenced on the claim
/// token. A handler failure rolls the transaction back and records the failure with a
/// backoff, so the lane retries it; another runner advancing the lane first rolls the
/// handler's writes back too.
///
/// # Errors
///
/// The database failed.
///
/// # Panics
///
/// Never in practice: a household subscriber's delivery transaction is always a
/// household transaction.
pub async fn deliver_lane(
    db: &Db,
    sub: &SubscriberInfo,
    default_off: &[&str],
    lane: &Lane,
) -> Result<Delivered, DeliverError> {
    match sub.subscriber.scope {
        SubscriberScope::Household => deliver_household_lane(db, sub, default_off, lane).await,
        SubscriberScope::Instance => deliver_instance_lane(db, sub, lane).await,
        _ => Err(DeliverError::Scope),
    }
}

/// Delivers a household subscriber's lane in the household's own transaction.
async fn deliver_household_lane(
    db: &Db,
    sub: &SubscriberInfo,
    default_off: &[&str],
    lane: &Lane,
) -> Result<Delivered, DeliverError> {
    if lane.subscriber != sub.subscriber.name
        || !has_module_prefix(&sub.module, &sub.subscriber.name)
    {
        return Err(DeliverError::Mismatch);
    }
    let source = ModuleTxSource::new(db.clone(), &sub.module)?;
    let mut position = lane.position;
    while position < lane.target {
        let Some(candidate) = read_next(db, lane.household, position, sub, lane.target).await?
        else {
            return Ok(Delivered::Advanced);
        };
        let scope = TxScope::for_event(lane.household, candidate.id.to_string());
        let mut tx = source.begin(&scope).await?;
        // Re-read under the household's row-level security: only that household's events
        // are visible, and an event cannot change after it is stored.
        let Some(event) = next_after(
            tx.conn(),
            lane.household,
            position,
            &sub.patterns,
            lane.target,
        )
        .await?
        else {
            tx.rollback().await?;
            return Ok(Delivered::Advanced);
        };
        let mut delivery = DeliveryTx::household(tx, scope);
        // A disabled module gets no deliveries, except the core's lifecycle events, so a
        // module's own subscriber learns that it was re-enabled (R51).
        let mut enabled =
            module_enabled(delivery.conn(), lane.household, &sub.module, default_off).await?;
        if enabled {
            // A module purge waits for this delivery; one that waited for a purge reads
            // the module as off.
            lock_shared(delivery.conn(), lane.household, &sub.module).await?;
            enabled =
                module_enabled(delivery.conn(), lane.household, &sub.module, default_off).await?;
        }
        let deliver = enabled || event.type_.starts_with("dev.stube.core.");
        let comparison = trusted_comparison(sub, &event);
        let suppress = comparison && event.automation_parent.is_some();
        if deliver && !suppress {
            let parent = if comparison {
                Some(event.id.uuid())
            } else {
                event.automation_parent
            };
            delivery.set_automation_parent(parent);
            if comparison {
                if event.household != lane.household {
                    return Err(DeliverError::Mismatch);
                }
                let matches = consume_record_matches(&mut delivery, &event, lane).await?;
                if !delivery.attach_record_matches(matches) {
                    return Err(DeliverError::Mismatch);
                }
            }
            let envelope = event.envelope();
            if let Err(code) = sub
                .subscriber
                .handler
                .handle(&mut delivery, &envelope)
                .await
            {
                // Undoes the handler's writes: the transaction never advanced the cursor.
                drop(delivery);
                record_failure(db, lane, &code, HOUSEHOLD_BACKOFF_CAP).await?;
                return Ok(Delivered::Failed);
            }
        }
        let Some(mut tx) = delivery.into_household() else {
            return Ok(Delivered::LeaseLost);
        };
        let advanced = sqlx::query(
            "UPDATE core.event_lanes SET position = $4, attempt = 0, \
                    first_failed_at = NULL, error_code = NULL, next_attempt_at = now(), \
                    lease_expires_at = now() + make_interval(secs => $5) \
             WHERE subscriber = $1 AND household_id = $2 AND claim_token = $3 \
               AND position = $6",
        )
        .bind(&lane.subscriber)
        .bind(lane.household)
        .bind(lane.claim_token)
        .bind(event.position)
        .bind(LEASE.as_secs_f64())
        .bind(position)
        .execute(tx.conn())
        .await?
        .rows_affected();
        if advanced != 1 {
            tx.rollback().await?;
            return Ok(Delivered::LeaseLost);
        }
        tx.commit().await?;
        position = event.position;
    }
    // Release the claim, so the next matching event, or one routed past this claim's
    // target meanwhile, is claimable at once instead of after the lease.
    release(db, lane).await?;
    Ok(Delivered::Advanced)
}

/// Whether this is a trusted live opt-in comparison delivery.
fn trusted_comparison(sub: &SubscriberInfo, event: &StoredEvent) -> bool {
    sub.subscriber.record_matches
        && !sub.subscriber.backfill
        && sub.subscriber.scope == SubscriberScope::Household
        && sub.subscriber.patterns.len() == 1
        && sub.subscriber.patterns[0] == COMPARISON_EVENT
        && event.type_ == COMPARISON_EVENT
        && event.module == "records"
}

/// Whether `name` is a subscriber name under the registered `module` prefix.
fn has_module_prefix(module: &str, name: &str) -> bool {
    name.strip_prefix(module)
        .and_then(|rest| rest.strip_prefix('.'))
        .is_some_and(|rest| {
            !rest.is_empty()
                && rest.split('.').all(|segment| {
                    segment
                        .as_bytes()
                        .first()
                        .is_some_and(u8::is_ascii_lowercase)
                        && segment.bytes().all(|byte| {
                            byte.is_ascii_lowercase()
                                || byte.is_ascii_digit()
                                || matches!(byte, b'_' | b'-')
                        })
                })
        })
}

/// The positive revision of a well-formed Records row update, matching both its
/// subject version and its payload.
fn record_update_revision(event: &StoredEvent) -> Option<i64> {
    if event.type_ != COMPARISON_EVENT
        || event.module != "records"
        || event.subject.type_name() != "record"
    {
        return None;
    }
    if let Some(collection) = event
        .data
        .get("collection_id")
        .and_then(serde_json::Value::as_str)
    {
        let collection: stube_sdk::GlobalId = collection.parse().ok()?;
        if collection.module() != event.subject.module() || collection.type_name() != "collection" {
            return None;
        }
    }
    let revision = event
        .data
        .get("revision")
        .and_then(serde_json::Value::as_i64)?;
    (revision > 0 && event.subject_version == Some(revision)).then_some(revision)
}

/// Consume this delivery's private receipts for its registered consumer, returning
/// only host-minted matches; no cells, fields or collection identifiers are exposed.
async fn consume_record_matches(
    delivery: &mut DeliveryTx,
    event: &StoredEvent,
    lane: &Lane,
) -> Result<Vec<RecordMatch>, DeliverError> {
    let Some(revision) = record_update_revision(event) else {
        return Ok(Vec::new());
    };
    let rows: Vec<(Uuid, i64, i64)> = sqlx::query_as(
        "DELETE FROM core.record_crossings AS crossing \
         USING core.record_comparisons AS comparison \
         WHERE crossing.household_id = $1 \
           AND comparison.household_id = $1 \
           AND crossing.binding_id = comparison.binding_id \
           AND crossing.event_id = $2 \
           AND crossing.module = $3 \
           AND comparison.module = $3 \
           AND crossing.row_id = $4 \
           AND comparison.row_id = $4 \
           AND crossing.generation = comparison.generation \
           AND crossing.generation > 0 \
           AND comparison.generation > 0 \
           AND crossing.revision = $5 \
           AND crossing.revision > 0 \
           AND comparison.collection_id IS NOT NULL \
           AND comparison.row_id IS NOT NULL \
           AND comparison.stock_field_id IS NOT NULL \
           AND comparison.minimum_field_id IS NOT NULL \
           AND comparison.consumer = $6 \
         RETURNING comparison.binding_id, crossing.generation, crossing.revision",
    )
    .bind(lane.household)
    .bind(event.id.uuid())
    .bind(event.subject.module())
    .bind(event.subject.uuid())
    .bind(revision)
    .bind(&lane.subscriber)
    .fetch_all(delivery.conn())
    .await?;
    Ok(rows
        .into_iter()
        .map(|(binding, generation, revision)| {
            RecordMatch::mint(binding, generation, event.subject.clone(), revision)
        })
        .collect())
}

/// Delivers an instance-scope subscriber's lane in an instance transaction, so a purge
/// sees every household's rows. Such a delivery never dead-letters: it retries with a
/// longer cap, because a skipped purge would leave data behind (R69).
async fn deliver_instance_lane(
    db: &Db,
    sub: &SubscriberInfo,
    lane: &Lane,
) -> Result<Delivered, DeliverError> {
    let mut position = lane.position;
    while position < lane.target {
        let tx = db.instance_tx().await?;
        let mut delivery = DeliveryTx::instance(tx.into_transaction());
        let Some(event) = next_after(
            delivery.conn(),
            lane.household,
            position,
            &sub.patterns,
            lane.target,
        )
        .await?
        else {
            return Ok(Delivered::Advanced);
        };
        if let Err(code) = sub
            .subscriber
            .handler
            .handle(&mut delivery, &event.envelope())
            .await
        {
            drop(delivery);
            record_failure(db, lane, &code, INSTANCE_BACKOFF_CAP).await?;
            return Ok(Delivered::Failed);
        }
        let Some(mut tx) = delivery.into_instance() else {
            return Ok(Delivered::LeaseLost);
        };
        let advanced = sqlx::query(
            "UPDATE core.event_lanes SET position = $4, attempt = 0, \
                    first_failed_at = NULL, error_code = NULL, next_attempt_at = now(), \
                    lease_expires_at = now() + make_interval(secs => $5) \
             WHERE subscriber = $1 AND household_id = $2 AND claim_token = $3 \
               AND position = $6",
        )
        .bind(&lane.subscriber)
        .bind(lane.household)
        .bind(lane.claim_token)
        .bind(event.position)
        .bind(LEASE.as_secs_f64())
        .bind(position)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if advanced != 1 {
            tx.rollback().await?;
            return Ok(Delivered::LeaseLost);
        }
        tx.commit().await?;
        position = event.position;
    }
    release(db, lane).await?;
    Ok(Delivered::Advanced)
}

/// Releases the claim of `lane`, at its target or short of one the router moved after the
/// claim, so the next round can claim it. Fenced on the claim token: a lane another runner
/// took over stays theirs.
async fn release(db: &Db, lane: &Lane) -> Result<(), stube_db::DbError> {
    let mut tx = db.instance_tx().await?;
    sqlx::query(
        "UPDATE core.event_lanes SET claim_token = NULL, lease_expires_at = NULL \
         WHERE subscriber = $1 AND household_id = $2 AND claim_token = $3",
    )
    .bind(&lane.subscriber)
    .bind(lane.household)
    .bind(lane.claim_token)
    .execute(tx.conn())
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The next matching event of `household` after `position`, read in instance scope before
/// the delivery transaction opens (events are immutable, so it is only used for the id).
async fn read_next(
    db: &Db,
    household: HouseholdId,
    position: i64,
    sub: &SubscriberInfo,
    target: i64,
) -> Result<Option<StoredEvent>, stube_db::DbError> {
    let mut tx = db.instance_tx().await?;
    let event = next_after(tx.conn(), household, position, &sub.patterns, target).await?;
    tx.commit().await?;
    Ok(event)
}

/// Records that attempt of `lane` failed: the lane backs off (1 s doubling, capped at
/// 5 min, jittered) and releases its lease.
async fn record_failure(
    db: &Db,
    lane: &Lane,
    code: &ErrorCode,
    cap_seconds: i32,
) -> Result<(), stube_db::DbError> {
    let mut tx = db.instance_tx().await?;
    sqlx::query(
        "UPDATE core.event_lanes SET attempt = attempt + 1, \
                first_failed_at = coalesce(first_failed_at, now()), error_code = $3, \
                next_attempt_at = now() + make_interval(secs => \
                  least($5, power(2, attempt + 1)) * (0.5 + random() / 2)), \
                claim_token = NULL, lease_expires_at = NULL \
         WHERE subscriber = $1 AND household_id = $2 AND claim_token = $4",
    )
    .bind(&lane.subscriber)
    .bind(lane.household)
    .bind(code.as_str())
    .bind(lane.claim_token)
    .bind(cap_seconds)
    .execute(tx.conn())
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Runs the delivery loop until `stop` turns true: claims up to `concurrency` lanes per
/// household subscriber, delivers them up to `concurrency` at a time, and sleeps `poll`
/// between rounds.
pub async fn run_lanes(
    db: Db,
    subscriptions: Arc<Subscriptions>,
    concurrency: usize,
    poll: Duration,
    mut stop: watch::Receiver<bool>,
) {
    let default_off: Arc<Vec<String>> = Arc::new(
        subscriptions
            .default_off_modules()
            .map(str::to_owned)
            .collect(),
    );
    loop {
        if *stop.borrow() {
            return;
        }
        let batch = i64::try_from(concurrency).unwrap_or(i64::MAX);
        let mut lanes = tokio::task::JoinSet::new();
        for (sub, lane) in claim_all(&db, &subscriptions, batch).await {
            let db = db.clone();
            let default_off = Arc::clone(&default_off);
            lanes.spawn(async move {
                let off: Vec<&str> = default_off.iter().map(String::as_str).collect();
                match deliver_lane(&db, &sub, &off, &lane).await {
                    Ok(Delivered::Failed) => tracing::warn!(
                        subscriber = %lane.subscriber,
                        household = %lane.household,
                        "event delivery failed; the lane backs off"
                    ),
                    Ok(_) => {}
                    Err(error) => tracing::warn!(
                        subscriber = %lane.subscriber,
                        household = %lane.household,
                        %error,
                        "delivering a lane failed"
                    ),
                }
            });
        }
        while lanes.join_next().await.is_some() {}
        tokio::select! {
            () = tokio::time::sleep(poll) => {}
            changed = stop.changed() => if changed.is_err() || *stop.borrow() { return },
        }
    }
}

/// Claims lanes of every household subscriber, in one instance transaction.
async fn claim_all(
    db: &Db,
    subscriptions: &Subscriptions,
    concurrency: i64,
) -> Vec<(SubscriberInfo, Lane)> {
    let mut claimed = Vec::new();
    let Ok(mut tx) = db.instance_tx().await else {
        return claimed;
    };
    for sub in subscriptions.iter() {
        match claim_lanes(&mut tx, &sub.subscriber.name, concurrency).await {
            Ok(lanes) => claimed.extend(lanes.into_iter().map(|lane| (sub.clone(), lane))),
            Err(error) => tracing::warn!(%error, "claiming lanes failed"),
        }
    }
    if let Err(error) = tx.commit().await {
        tracing::warn!(%error, "committing claimed lanes failed");
        return Vec::new();
    }
    claimed
}

//! Snapshot backfill (D12): a subscriber that declares `backfill` receives the household's
//! current objects as `<prefix>.snapshot` events before the live events that follow, so a
//! subscriber added late — or re-enabled after having its data purged — still converges.
//!
//! A run is one instance job per (subscriber, household). It pages each source the
//! subscriber backfills in the subscriber's household transaction, delivers every record
//! to its handler, and stores the source's cursor, so a crash resumes at the stored page.
//! While the lane's `backfill_state` is not `none`, the lane loop delivers nothing live;
//! when the run finishes the lane resumes from `backfill_from`.

use stube_db::{Db, InstanceTx};
use stube_sdk::HouseholdId;
use stube_sdk::jobs::EnqueueRequest;

use crate::enqueue::enqueue_instance;
use crate::registry::KindRegistry;
use crate::subscriptions::{SubscriberInfo, module_enabled};

/// The core job kind that runs one household's backfill.
pub const KIND: &str = "core.event-backfill";

/// The dedup key of one (subscriber, household) backfill run.
#[must_use]
pub fn dedup_key(subscriber: &str, household: HouseholdId) -> String {
    format!("backfill:{subscriber}:{household}")
}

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
/// The database failed, or the backfill kind is registered nowhere.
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
    sqlx::query(
        "WITH head AS ( \
           SELECT coalesce(max(position), 0) AS position FROM core.events \
           WHERE household_id = $2) \
         INSERT INTO core.event_lanes \
           (subscriber, household_id, position, target, backfill_state, backfill_from) \
         SELECT $1, $2, head.position, head.position, 'pending', head.position FROM head \
         ON CONFLICT (subscriber, household_id) DO UPDATE SET \
           backfill_state = 'pending', \
           backfill_from = EXCLUDED.backfill_from, \
           position = EXCLUDED.position, \
           target = greatest(core.event_lanes.target, EXCLUDED.target), \
           backfill_cursor = NULL, claim_token = NULL, lease_expires_at = NULL",
    )
    .bind(&subscriber.subscriber.name)
    .bind(household)
    .execute(tx.conn())
    .await?;
    let payload = serde_json::json!({
        "subscriber": subscriber.subscriber.name,
        "household": household,
    })
    .to_string();
    enqueue_instance(
        tx,
        registry,
        EnqueueRequest::new(KIND, payload)
            .dedup_key(dedup_key(&subscriber.subscriber.name, household)),
    )
    .await
    .map_err(|error| {
        tracing::warn!(%error, "enqueuing the backfill job failed");
        BackfillError::Unregistered
    })?;
    Ok(true)
}

/// Creates a lane for every active household that has `subscriber`'s module enabled and
/// starts its backfill (D12, case 1: registration). Households that already have a lane
/// are left alone, so a restart never restarts a finished backfill.
///
/// # Errors
///
/// The database failed, or the backfill kind is registered nowhere.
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
        if start(tx, registry, subscriber, household, default_off).await? {
            started += 1;
        }
    }
    Ok(started)
}

/// Reacts to a lifecycle event a lane just delivered (D12, cases 2 and 3): the household
/// enabled the subscriber's module, or purged that module's data while it stays enabled.
///
/// # Errors
///
/// The database failed, or the backfill kind is registered nowhere.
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
    let started = start(&mut tx, registry, subscriber, household, default_off).await?;
    tx.commit().await?;
    Ok(started)
}

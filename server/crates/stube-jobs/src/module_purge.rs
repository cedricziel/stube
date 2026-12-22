//! What a module purge removes from the job and event tables (D9, task 15.2).
//!
//! Jobs and schedules go before the data does: the purge calls [`remove_module_jobs`]
//! until none of the module's jobs runs, so no job writes data behind it. The lanes of
//! the module's subscribers move past the purge once its event arrives.

use std::sync::Arc;

use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventSubscriber, SubscriberScope,
};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{BoxFuture, Contributions, ModuleError};

/// The subscriber that moves a purged module's lanes.
pub const SUBSCRIBER: &str = "core.jobs-module-purge";

/// Deletes `module`'s jobs, finished ones included, and schedules in `tx`'s household.
/// A running job stays and is asked to stop; returns the kinds of those, so the caller
/// calls again until none is left.
///
/// The caller holds the module's lock (`HouseholdModulesStore::lock`) and has checked
/// that the module is off, so nothing new can be enqueued.
///
/// # Errors
///
/// The database failed.
pub async fn remove_module_jobs(
    tx: &mut HouseholdTx,
    module: &str,
) -> Result<Vec<String>, sqlx::Error> {
    let household = tx.household();
    // Locking every row first waits for a claim or a finish in flight, so no job changes
    // state between the next statements. Newest first: a retrying finish holds its own
    // row and then updates older ones with its dedup key.
    sqlx::query(
        "SELECT id FROM core.jobs WHERE household_id = $1 AND module = $2 \
         ORDER BY id DESC FOR UPDATE",
    )
    .bind(household)
    .bind(module)
    .execute(tx.conn())
    .await?;
    sqlx::query(
        "DELETE FROM core.jobs WHERE household_id = $1 AND module = $2 AND state <> 'running'",
    )
    .bind(household)
    .bind(module)
    .execute(tx.conn())
    .await?;
    sqlx::query("DELETE FROM core.job_schedules WHERE household_id = $1 AND module = $2")
        .bind(household)
        .bind(module)
        .execute(tx.conn())
        .await?;
    let mut running: Vec<String> = sqlx::query_scalar(
        "UPDATE core.jobs SET cancel_requested = true, updated_at = now() \
         WHERE household_id = $1 AND module = $2 AND state = 'running' \
         RETURNING kind",
    )
    .bind(household)
    .bind(module)
    .fetch_all(tx.conn())
    .await?;
    running.sort_unstable();
    running.dedup();
    Ok(running)
}

/// The subscriber: on `dev.stube.core.module.purged` it moves the lanes of the module's
/// subscribers in that household up to just before the event.
#[must_use]
pub fn subscriber() -> EventSubscriber {
    EventSubscriber::new(
        SUBSCRIBER,
        ["dev.stube.core.module.purged"],
        Arc::new(AdvanceLanes),
    )
    .scope(SubscriberScope::Instance)
}

/// Contributes [`subscriber`].
///
/// # Errors
///
/// Never; the signature is that of a contribution.
pub fn contribute(contributions: &mut Contributions) -> Result<(), ModuleError> {
    contributions.add(subscriber());
    Ok(())
}

#[derive(Debug)]
struct AdvanceLanes;

impl EventHandler for AdvanceLanes {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(module) = event.data.get("module").and_then(|module| module.as_str()) else {
                return Err(code("payload-invalid"));
            };
            // Advanced, not deleted: a lane also holds what came after the purge. The
            // purge event itself stays ahead of the cursor. Lanes carry no module, so
            // they are matched by the subscriber's `<module>.` prefix.
            sqlx::query(
                "UPDATE core.event_lanes l SET position = e.position - 1, attempt = 0, \
                        first_failed_at = NULL, error_code = NULL, next_attempt_at = now() \
                   FROM core.events e \
                  WHERE e.id = $1 AND l.household_id = e.household_id \
                    AND starts_with(l.subscriber, $2 || '.') AND l.position < e.position - 1",
            )
            .bind(event.id.uuid())
            .bind(module)
            .execute(tx.conn())
            .await
            .map(|_| ())
            .map_err(|_| code("database-error"))
        })
    }
}

fn code(name: &'static str) -> ErrorCode {
    ErrorCode::new(name).unwrap_or(ErrorCode::PANICKED)
}

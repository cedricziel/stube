//! Publishing (D7): an event is written to `core.events` in the producer's transaction,
//! so it exists only if that transaction commits, and `pg_notify('core_events')` wakes
//! the sequencer only on commit.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;
use sqlx::PgConnection;
use stube_sdk::contributions::AllContributions;
use stube_sdk::events::{EventEnvelope, EventError, EventId, EventType, Events, NewEvent};
use stube_sdk::jobs::JobId;
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{BoxFuture, CORE_ID, Contributions, HouseholdId, ModuleError};
use time::OffsetDateTime;

/// Published when a household job goes `dead` (D9); admin-only, never sent to clients.
pub const DEAD_LETTERED: &str = "dev.stube.core.job.dead-lettered";

/// The event types the core declares through `CoreModule`.
///
/// # Errors
///
/// Never; the signature matches a `CoreModule` part.
pub fn contribute(contributions: &mut Contributions) -> Result<(), ModuleError> {
    contributions.add(EventType::new(DEAD_LETTERED));
    Ok(())
}

/// A declared event type and the module that declared it.
#[derive(Debug, Clone)]
pub struct TypeInfo {
    /// The declaring module.
    pub module: &'static str,
    /// The contribution.
    pub event_type: EventType,
}

/// Every declared event type, by type name.
#[derive(Debug, Clone, Default)]
pub struct EventTypes {
    types: BTreeMap<String, TypeInfo>,
}

impl EventTypes {
    /// The `EventType` contributions of every module.
    #[must_use]
    pub fn from_contributions(all: &AllContributions) -> Self {
        let mut types = Self::default();
        for (module, event_type) in all.get::<EventType>() {
            types.register(module, event_type.clone());
        }
        types
    }

    /// Registers `event_type` for `module`; startup validation has already refused
    /// duplicates and foreign prefixes.
    pub fn register(&mut self, module: &'static str, event_type: EventType) {
        self.types
            .insert(event_type.type_.clone(), TypeInfo { module, event_type });
    }

    /// The type `name`, if declared.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&TypeInfo> {
        self.types.get(name)
    }
}

/// The [`Events`] service of one module: it publishes that module's declared types only.
#[derive(Debug, Clone)]
pub struct ModuleEvents {
    module: &'static str,
    types: Arc<EventTypes>,
}

impl ModuleEvents {
    /// The service for `module`.
    #[must_use]
    pub const fn new(module: &'static str, types: Arc<EventTypes>) -> Self {
        Self { module, types }
    }
}

impl Events for ModuleEvents {
    fn publish<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        ev: NewEvent,
    ) -> BoxFuture<'a, Result<EventId, EventError>> {
        Box::pin(async move {
            let household = tx.household();
            let declared = ev
                .type_
                .strip_prefix("dev.stube.")
                .and_then(|rest| rest.strip_prefix(self.module))
                .is_some_and(|rest| rest.starts_with('.'))
                && self
                    .types
                    .get(&ev.type_)
                    .is_some_and(|info| info.module == self.module);
            if !declared {
                return Err(EventError::Invalid(format!(
                    "`{}` is not an event type declared by `{}`",
                    ev.type_, self.module
                )));
            }
            let collection_ok = match (&ev.collection, &ev.collection_state) {
                (None, None) => true,
                (Some(collection), Some(_)) => collection
                    .strip_prefix(self.module)
                    .and_then(|rest| rest.strip_prefix('/'))
                    .is_some_and(stube_sdk::ids::is_valid_segment),
                _ => false,
            };
            if !collection_ok {
                return Err(EventError::Invalid(format!(
                    "a collection is `{}/<type>` and comes with its state",
                    self.module
                )));
            }
            write(tx.conn(), household, self.module, ev).await
        })
    }

    fn lanes_passed<'a>(
        &'a self,
        _scope: &'a TxScope,
        _event_id: EventId,
    ) -> BoxFuture<'a, Result<bool, EventError>> {
        // Answered once lanes exist (task 15.3); until then nothing can claim a pass.
        Box::pin(async { Err(EventError::Internal) })
    }
}

/// Writes `ev` of `module` in `household` without checking the type: for the core's own
/// events, whose types it declares itself. Fails only when `data` is not a JSON object or
/// the database fails.
pub(crate) async fn write(
    conn: &mut PgConnection,
    household: HouseholdId,
    module: &str,
    ev: NewEvent,
) -> Result<EventId, EventError> {
    let data: Value = serde_json::from_str(&ev.data)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| EventError::Invalid("data is not a JSON object".to_owned()))?;
    let id = EventId::new();
    let envelope = EventEnvelope::new(
        id,
        household,
        module,
        ev.type_.clone(),
        ev.subject.clone(),
        data,
        OffsetDateTime::now_utc(),
    )
    .with_subject_version(ev.subject_version)
    .to_cloudevent_json();
    sqlx::query(
        "INSERT INTO core.events (id, household_id, type, module, subject, collection, \
                                  coll_state, envelope) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id.uuid())
    .bind(household)
    .bind(&ev.type_)
    .bind(module)
    .bind(ev.subject.to_string())
    .bind(&ev.collection)
    .bind(&ev.collection_state)
    .bind(envelope)
    .execute(&mut *conn)
    .await
    .map_err(internal)?;
    // Delivered only on commit; wakes the sequencer.
    sqlx::query("SELECT pg_notify('core_events', '')")
        .execute(&mut *conn)
        .await
        .map_err(internal)?;
    Ok(id)
}

/// Publishes [`DEAD_LETTERED`] for job `id`, which went `dead` in this transaction, with
/// the job's kind, queue, attempt and error code as data.
pub(crate) async fn dead_lettered(
    conn: &mut PgConnection,
    household: HouseholdId,
    id: JobId,
) -> Result<EventId, EventError> {
    let data: Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('kind', kind, 'queue', queue, 'attempt', attempt, \
                                   'error_code', error_code) \
         FROM core.jobs WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&mut *conn)
    .await
    .map_err(internal)?;
    let ev = NewEvent::new(DEAD_LETTERED, id.into(), data.to_string());
    write(conn, household, CORE_ID, ev).await
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(internal)`, which passes the error by value"
)]
fn internal(error: sqlx::Error) -> EventError {
    tracing::error!(%error, "event query failed");
    EventError::Internal
}

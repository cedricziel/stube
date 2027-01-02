//! Publishing (D7): an event is written to `core.events` in the producer's transaction,
//! so it exists only if that transaction commits, and `pg_notify('core_events')` wakes
//! the sequencer only on commit.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use serde_json::Value;
use sqlx::PgConnection;
use stube_db::InstanceTx;
use stube_sdk::contributions::AllContributions;
use stube_sdk::events::{EventEnvelope, EventError, EventId, EventType, Events, NewEvent};
use stube_sdk::jobs::JobId;
use stube_sdk::pattern::TypePattern;
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{BoxFuture, CORE_ID, Contributions, GlobalId, HouseholdId, ModuleError};
use time::OffsetDateTime;
use uuid::Uuid;

/// Published when a household job goes `dead` (D9); admin-only, never sent to clients.
pub const DEAD_LETTERED: &str = "dev.stube.core.job.dead-lettered";

/// The channel the producer notifies on commit and the sequencer listens on (D7).
pub(crate) const NOTIFY_CHANNEL: &str = "core_events";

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
    /// Host-only Records publisher. No consuming module receives this registry.
    #[must_use]
    pub fn records() -> Self {
        let mut types = EventTypes::default();
        for name in ["created", "updated", "deleted"] {
            types.register(
                "records",
                EventType::new(format!("dev.stube.records.record.{name}")),
            );
        }
        Self::new("records", Arc::new(types))
    }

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
            let automation_parent = crate::automation::parent(tx);
            let declared = self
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
                (Some(collection), Some(_)) => is_collection(self.module, collection),
                _ => false,
            };
            if !collection_ok {
                return Err(EventError::Invalid(format!(
                    "collection {:?} with state {:?} is not `{}/<type>` plus its state",
                    ev.collection, ev.collection_state, self.module
                )));
            }
            write(tx.conn(), household, self.module, ev, automation_parent).await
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

/// Whether `collection` is the module's own `<module>/<name>` or `<module>/<type>:<uuid>`
/// (api-gateway D11).
fn is_collection(module: &str, collection: &str) -> bool {
    let Some(rest) = collection
        .strip_prefix(module)
        .and_then(|rest| rest.strip_prefix('/'))
    else {
        return false;
    };
    match rest.split_once(':') {
        Some((type_, id)) => stube_sdk::ids::is_valid_segment(type_) && Uuid::parse_str(id).is_ok(),
        None => stube_sdk::ids::is_valid_segment(rest),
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
    automation_parent: Option<Uuid>,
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
                                  coll_state, envelope, automation_parent) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(id.uuid())
    .bind(household)
    .bind(&ev.type_)
    .bind(module)
    .bind(ev.subject.to_string())
    .bind(&ev.collection)
    .bind(&ev.collection_state)
    .bind(envelope)
    .bind(automation_parent)
    .execute(&mut *conn)
    .await
    .map_err(internal)?;
    // Delivered only on commit; wakes the sequencer.
    sqlx::query("SELECT pg_notify($1, '')")
        .bind(NOTIFY_CHANNEL)
        .execute(&mut *conn)
        .await
        .map_err(internal)?;
    Ok(id)
}

/// Publishes a core event in `household` from a core crate's instance transaction, which
/// changes what may span households. The event commits with `tx`. The household is bound
/// for the insert only: instance scope may not write the outbox.
///
/// # Errors
///
/// [`EventError::Invalid`] when `data` is not a JSON object, [`EventError::Internal`] when
/// the database fails; `tx` must not be committed then.
pub async fn publish_instance(
    tx: &mut InstanceTx,
    household: HouseholdId,
    ev: NewEvent,
) -> Result<EventId, EventError> {
    bind_scope(tx.conn(), &household.uuid().to_string(), "").await?;
    let id = write(tx.conn(), household, CORE_ID, ev, None).await?;
    bind_scope(tx.conn(), "", "instance").await?;
    Ok(id)
}

/// The transaction-local settings row-level security reads.
async fn bind_scope(
    conn: &mut PgConnection,
    household: &str,
    scope: &str,
) -> Result<(), EventError> {
    sqlx::query(
        "SELECT set_config('stube.household_id', $1, true), set_config('stube.scope', $2, true)",
    )
    .bind(household)
    .bind(scope)
    .execute(conn)
    .await
    .map_err(internal)?;
    Ok(())
}

/// Publishes [`DEAD_LETTERED`] for job `id`, which went `dead` in this transaction, with
/// the job's kind, queue, attempt and error code as data.
pub(crate) async fn dead_lettered(
    conn: &mut PgConnection,
    household: HouseholdId,
    id: JobId,
) -> Result<EventId, EventError> {
    let (data, automation_parent): (Value, Option<Uuid>) = sqlx::query_as(
        "SELECT jsonb_build_object('kind', kind, 'queue', queue, 'attempt', attempt, \
                                   'error_code', error_code), automation_parent \
         FROM core.jobs WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&mut *conn)
    .await
    .map_err(internal)?;
    let ev = NewEvent::new(DEAD_LETTERED, id.into(), data.to_string());
    write(conn, household, CORE_ID, ev, automation_parent).await
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(internal)`, which passes the error by value"
)]
fn internal(error: sqlx::Error) -> EventError {
    stube_sdk::database::note(&error);
    tracing::error!(%error, "event query failed");
    EventError::Internal
}

/// A stored event, as the router and the delivery lanes read it (D7).
#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub struct StoredEvent {
    /// The event.
    pub id: EventId,
    /// The household it happened in.
    pub household: HouseholdId,
    /// Its instance-wide position; never sent to clients.
    pub position: i64,
    /// Its dense position inside the household: the SSE id (D8).
    pub household_position: i64,
    /// The type.
    pub type_: String,
    /// The publishing module.
    pub module: String,
    /// The object it is about.
    pub subject: GlobalId,
    /// When it was published.
    pub time: OffsetDateTime,
    /// The subject's version, if the producer set one.
    pub subject_version: Option<i64>,
    /// The data.
    pub data: Value,
    /// The host-stamped automation root event this event derives from, if any.
    pub(crate) automation_parent: Option<Uuid>,
}

impl fmt::Debug for StoredEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredEvent")
            .field("id", &self.id)
            .field("household", &self.household)
            .field("position", &self.position)
            .field("household_position", &self.household_position)
            .field("type_", &self.type_)
            .field("module", &self.module)
            .field("subject", &self.subject)
            .field("time", &self.time)
            .field("subject_version", &self.subject_version)
            .finish_non_exhaustive()
    }
}

impl StoredEvent {
    /// The envelope a subscriber receives.
    #[must_use]
    pub fn envelope(&self) -> EventEnvelope {
        EventEnvelope::new(
            self.id,
            self.household,
            self.module.clone(),
            self.type_.clone(),
            self.subject.clone(),
            self.data.clone(),
            self.time,
        )
        .with_subject_version(self.subject_version)
    }
}

/// Events read per query in [`next_after`].
const PAGE: i64 = 100;

/// The first stored event of `household` after `after` and at most `up_to` whose type
/// matches one of `patterns`, read on `conn` (D7). Consumers ask for the next existing
/// position rather than `position + 1`, so the gaps a rolled-back sequencing transaction
/// leaves behind never stall them.
///
/// # Errors
///
/// The database failed, or a stored event is malformed.
pub async fn next_after(
    conn: &mut PgConnection,
    household: HouseholdId,
    after: i64,
    patterns: &[TypePattern],
    up_to: i64,
) -> Result<Option<StoredEvent>, sqlx::Error> {
    let mut after = after;
    loop {
        let rows: Vec<StoredRow> = sqlx::query_as(
            "SELECT id, position, household_position, type, module, subject, created_at, \
                    envelope -> 'data', (envelope ->> 'subjectversion')::bigint, \
                    automation_parent \
             FROM core.events \
             WHERE household_id = $1 AND position > $2 AND position <= $4 \
             ORDER BY position LIMIT $3",
        )
        .bind(household)
        .bind(after)
        .bind(PAGE)
        .bind(up_to)
        .fetch_all(&mut *conn)
        .await?;
        let Some(last) = rows.last() else {
            return Ok(None);
        };
        for row in &rows {
            if patterns.iter().any(|pattern| pattern.matches(&row.3)) {
                let subject = row
                    .5
                    .parse()
                    .map_err(|error| sqlx::Error::Decode(Box::new(error)))?;
                return Ok(Some(StoredEvent {
                    id: row.0,
                    household,
                    position: row.1,
                    household_position: row.2,
                    type_: row.3.clone(),
                    module: row.4.clone(),
                    subject,
                    time: row.6,
                    subject_version: row.8,
                    data: row.7.clone(),
                    automation_parent: row.9,
                }));
            }
        }
        after = last.1;
    }
}

/// A row of the stored-event query, in its select order.
type StoredRow = (
    EventId,
    i64,
    i64,
    String,
    String,
    String,
    OffsetDateTime,
    Value,
    Option<i64>,
    Option<Uuid>,
);

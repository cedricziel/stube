//! Events (jobs-and-events D2): the event types and subscribers a module contributes, the
//! [`Events`] service it publishes with, and the `CloudEvents` 1.0 [`EventEnvelope`]
//! subscribers receive.

use std::fmt;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use sqlx::{PgConnection, Postgres, Transaction};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::BoxFuture;
use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};
use crate::ctx::CapabilityError;
use crate::ids::{GlobalId, HouseholdId};
use crate::jobs::{ErrorCode, has_module_prefix};
use crate::module::Capability;
use crate::pattern::TypePattern;
use crate::registry::CORE_ID;
use crate::scope::{HouseholdTx, TxScope};

crate::id_kind!(Event, "core", "event");
/// `stube:core:event:<uuid>`; the bare UUID is the `CloudEvents` `id`.
pub type EventId = crate::Id<Event>;

/// An event type a module publishes, built with [`EventType::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct EventType {
    /// `dev.stube.<module>.<type>.<verb-past-tense>`.
    pub type_: String,
    /// Clients may opt in to receive it as a `CloudEvent` over SSE.
    pub client_visible: bool,
    /// The permission on the subject a client needs to receive it, e.g. `view`.
    pub read_permission: Option<String>,
}

impl EventType {
    /// A server-only event type.
    #[must_use]
    pub fn new(type_: impl Into<String>) -> Self {
        Self {
            type_: type_.into(),
            client_visible: false,
            read_permission: None,
        }
    }

    /// Lets clients that can `permission` the subject receive it.
    #[must_use]
    pub fn client_visible(mut self, permission: impl Into<String>) -> Self {
        self.client_visible = true;
        self.read_permission = Some(permission.into());
        self
    }
}

impl Contribution for EventType {
    const KIND: &'static str = "event-type";

    fn key(&self) -> Option<String> {
        Some(self.type_.clone())
    }

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Events)
    }
}

/// Which transactions a subscriber's deliveries run in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum SubscriberScope {
    /// One household transaction per event, in the event's household.
    #[default]
    Household,
    /// An instance transaction; core only (such as purges). Never dead-letters.
    Instance,
}

/// A durable subscription, built with [`EventSubscriber::new`].
#[derive(Clone)]
#[non_exhaustive]
pub struct EventSubscriber {
    /// `<module>.<name>`.
    pub name: String,
    /// Type patterns; see [`crate::TypePattern`].
    pub patterns: Vec<String>,
    /// The delivery transaction.
    pub scope: SubscriberScope,
    /// Receives snapshot records before live events (R67); needs a snapshot source for
    /// each matched type.
    pub backfill: bool,
    /// Handles deliveries.
    pub handler: Arc<dyn EventHandler>,
    /// Opts in to private Records comparison matches for the accepted record event.
    pub record_matches: bool,
}

impl EventSubscriber {
    /// A household subscriber `name` for the events matching `patterns`.
    #[must_use]
    pub fn new<P: Into<String>>(
        name: impl Into<String>,
        patterns: impl IntoIterator<Item = P>,
        handler: Arc<dyn EventHandler>,
    ) -> Self {
        Self {
            name: name.into(),
            patterns: patterns.into_iter().map(Into::into).collect(),
            scope: SubscriberScope::Household,
            backfill: false,
            handler,
            record_matches: false,
        }
    }

    /// Sets the delivery scope.
    #[must_use]
    pub const fn scope(mut self, scope: SubscriberScope) -> Self {
        self.scope = scope;
        self
    }

    /// Requests snapshot backfill.
    #[must_use]
    pub const fn backfill(mut self) -> Self {
        self.backfill = true;
        self
    }

    /// Opts in to host-minted private comparison matches on household deliveries.
    ///
    /// Needs `events` and `record-comparisons`, subscribes only to
    /// `dev.stube.records.record.updated`, uses household scope and never backfills.
    #[must_use]
    pub const fn record_matches(mut self) -> Self {
        self.record_matches = true;
        self
    }
}

impl fmt::Debug for EventSubscriber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventSubscriber")
            .field("name", &self.name)
            .field("patterns", &self.patterns)
            .field("scope", &self.scope)
            .field("backfill", &self.backfill)
            .field("record_matches", &self.record_matches)
            .finish_non_exhaustive()
    }
}

impl Contribution for EventSubscriber {
    const KIND: &'static str = "event-subscriber";

    fn key(&self) -> Option<String> {
        Some(self.name.clone())
    }

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Events)
    }
}

/// A host-minted private comparison match attached to a household delivery.
#[derive(Clone, Eq)]
pub struct RecordMatch {
    binding: uuid::Uuid,
    generation: i64,
    row: GlobalId,
    revision: i64,
    /// Host-only identity shared by clones of the same mint.
    #[cfg(any(test, feature = "core-mint"))]
    identity: Arc<()>,
    /// Host-only trusted delivery origin; absent for legacy mints.
    #[cfg(any(test, feature = "core-mint"))]
    origin: Option<(HouseholdId, uuid::Uuid, String, Option<uuid::Uuid>)>,
}

impl PartialEq for RecordMatch {
    fn eq(&self, other: &Self) -> bool {
        self.binding == other.binding
            && self.generation == other.generation
            && self.row == other.row
            && self.revision == other.revision
    }
}

impl RecordMatch {
    /// A match for `binding` at `generation`, `row` and `revision`; only the host mints
    /// these.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn mint(binding: uuid::Uuid, generation: i64, row: GlobalId, revision: i64) -> Self {
        Self {
            binding,
            generation,
            row,
            revision,
            identity: Arc::new(()),
            origin: None,
        }
    }

    /// A match for `binding` at `generation`, `row` and `revision`, carrying the trusted
    /// delivery origin that minted it; only the host mints these.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn mint_with_origin(
        binding: uuid::Uuid,
        generation: i64,
        row: GlobalId,
        revision: i64,
        origin: (HouseholdId, uuid::Uuid, &str, Option<uuid::Uuid>),
    ) -> Self {
        Self {
            binding,
            generation,
            row,
            revision,
            identity: Arc::new(()),
            origin: Some((origin.0, origin.1, origin.2.to_owned(), origin.3)),
        }
    }

    /// The trusted delivery origin as `(household, event, subscriber, approval)`; `None`
    /// for legacy mints.
    #[must_use]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn origin(&self) -> Option<(HouseholdId, uuid::Uuid, &str, Option<uuid::Uuid>)> {
        self.origin
            .as_ref()
            .map(|(household, event, subscriber, approval)| {
                (*household, *event, subscriber.as_str(), *approval)
            })
    }

    /// Whether both values came from the same host mint; clones keep it.
    #[must_use]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn same_mint(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.identity, &other.identity)
    }

    /// The comparison binding UUID.
    #[must_use]
    pub const fn binding(&self) -> uuid::Uuid {
        self.binding
    }

    /// The binding generation.
    #[must_use]
    pub const fn generation(&self) -> i64 {
        self.generation
    }

    /// The global row ID.
    #[must_use]
    pub const fn row(&self) -> &GlobalId {
        &self.row
    }

    /// The row revision.
    #[must_use]
    pub const fn revision(&self) -> i64 {
        self.revision
    }
}

impl fmt::Debug for RecordMatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecordMatch").finish_non_exhaustive()
    }
}

/// The transaction a delivery runs in: a [`HouseholdTx`] for household subscribers, an
/// instance transaction for the core's instance subscribers.
#[derive(Debug)]
pub struct DeliveryTx {
    delivery: Delivery,
    record_matches: Vec<RecordMatch>,
}

#[derive(Debug)]
enum Delivery {
    Household { tx: HouseholdTx, scope: TxScope },
    Instance(Transaction<'static, Postgres>),
}

impl DeliveryTx {
    /// A household delivery.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub const fn household(tx: HouseholdTx, scope: TxScope) -> Self {
        Self {
            delivery: Delivery::Household { tx, scope },
            record_matches: Vec::new(),
        }
    }

    /// An instance delivery, in a transaction the host bound to instance scope.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub const fn instance(tx: Transaction<'static, Postgres>) -> Self {
        Self {
            delivery: Delivery::Instance(tx),
            record_matches: Vec::new(),
        }
    }

    /// The household transaction; `None` for instance deliveries.
    pub const fn household_tx(&mut self) -> Option<&mut HouseholdTx> {
        match &mut self.delivery {
            Delivery::Household { tx, .. } => Some(tx),
            Delivery::Instance(_) => None,
        }
    }

    /// The host-minted scope of this household delivery; `None` for instance delivery.
    #[must_use]
    pub const fn household_scope(&self) -> Option<&TxScope> {
        match &self.delivery {
            Delivery::Household { scope, .. } => Some(scope),
            Delivery::Instance(_) => None,
        }
    }

    /// Stamps the host automation parent on this household delivery's scope and
    /// transaction before its handler runs; host code only.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn set_automation_parent(&mut self, parent: Option<uuid::Uuid>) {
        if let Delivery::Household { tx, scope } = &mut self.delivery {
            scope.set_automation_parent(parent);
            tx.set_automation_parent(parent);
        }
    }

    /// Host-minted comparison matches for this delivery; empty by default.
    #[must_use]
    pub fn record_matches(&self) -> &[RecordMatch] {
        &self.record_matches
    }

    /// Attaches host-minted comparison matches to a household delivery; refuses instance
    /// deliveries.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn attach_record_matches(&mut self, matches: Vec<RecordMatch>) -> bool {
        if matches!(self.delivery, Delivery::Household { .. }) {
            self.record_matches = matches;
            true
        } else {
            false
        }
    }

    /// The connection to run queries on.
    pub fn conn(&mut self) -> &mut PgConnection {
        match &mut self.delivery {
            Delivery::Household { tx, .. } => tx.conn(),
            Delivery::Instance(tx) => tx,
        }
    }

    /// The household transaction, for the host to advance the cursor and commit.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn into_household(self) -> Option<HouseholdTx> {
        match self.delivery {
            Delivery::Household { tx, .. } => Some(tx),
            Delivery::Instance(_) => None,
        }
    }

    /// The instance transaction, for the host to advance the cursor and commit.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn into_instance(self) -> Option<Transaction<'static, Postgres>> {
        match self.delivery {
            Delivery::Household { .. } => None,
            Delivery::Instance(tx) => Some(tx),
        }
    }
}

/// Handles one subscriber's deliveries. At-least-once: a handler may see an event again
/// after a crash, so it must be idempotent.
pub trait EventHandler: Send + Sync {
    /// Handles `ev` inside `tx`; the cursor advances in the same transaction.
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        ev: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>>;
}

/// An event to publish, built with [`NewEvent::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct NewEvent {
    /// A type the publishing module declared.
    pub type_: String,
    /// The object the event is about.
    pub subject: GlobalId,
    /// The data, as JSON.
    pub data: String,
    /// The subject's version after the change, for per-subject ordering.
    pub subject_version: Option<i64>,
    /// `<module>/<type>` of the client collection that changed, for `StateChange`.
    pub collection: Option<String>,
    /// That collection's new state token.
    pub collection_state: Option<String>,
}

impl NewEvent {
    /// An event of `type_` about `subject` with JSON `data`.
    #[must_use]
    pub fn new(type_: impl Into<String>, subject: GlobalId, data: impl Into<String>) -> Self {
        Self {
            type_: type_.into(),
            subject,
            data: data.into(),
            subject_version: None,
            collection: None,
            collection_state: None,
        }
    }

    /// Sets the subject's version.
    #[must_use]
    pub const fn subject_version(mut self, version: i64) -> Self {
        self.subject_version = Some(version);
        self
    }

    /// Names the client collection that changed and its new state.
    #[must_use]
    pub fn collection(mut self, collection: impl Into<String>, state: impl Into<String>) -> Self {
        self.collection = Some(collection.into());
        self.collection_state = Some(state.into());
        self
    }
}

/// Why an [`Events`] call failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EventError {
    /// The type is outside the module's `dev.stube.<module>.` prefix or not declared, or
    /// the data is not a JSON object.
    #[error("invalid event: {0}")]
    Invalid(String),
    /// No such event in the caller's household.
    #[error("not-found")]
    NotFound,
    /// The module did not declare the `events` capability.
    #[error(transparent)]
    Capability(#[from] CapabilityError),
    /// The database failed; the cause is logged.
    #[error("internal")]
    Internal,
}

/// The events service, bound to the calling module; from `ModuleCtx::events()`.
pub trait Events: Send + Sync {
    /// Writes `ev` in `tx`; it exists only if `tx` commits.
    fn publish<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        ev: NewEvent,
    ) -> BoxFuture<'a, Result<EventId, EventError>>;

    /// Whether every lane of every subscriber matching the event's type has passed it
    /// (R68).
    fn lanes_passed<'a>(
        &'a self,
        scope: &'a TxScope,
        event_id: EventId,
    ) -> BoxFuture<'a, Result<bool, EventError>>;
}

/// A stored event, as subscribers receive it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct EventEnvelope {
    /// The id.
    pub id: EventId,
    /// The type.
    pub type_: String,
    /// The household it happened in.
    pub household: HouseholdId,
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
    /// Marks a synthetic snapshot record delivered during backfill.
    pub snapshot: bool,
}

impl EventEnvelope {
    /// An envelope; the host builds them from stored events.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn new(
        id: EventId,
        household: HouseholdId,
        module: impl Into<String>,
        type_: impl Into<String>,
        subject: GlobalId,
        data: Value,
        time: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            type_: type_.into(),
            household,
            module: module.into(),
            subject,
            time,
            subject_version: None,
            data,
            snapshot: false,
        }
    }

    /// Sets the subject's version.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub const fn with_subject_version(mut self, version: Option<i64>) -> Self {
        self.subject_version = version;
        self
    }

    /// Marks the envelope as a snapshot record.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub const fn with_snapshot(mut self) -> Self {
        self.snapshot = true;
        self
    }

    /// The `CloudEvents` `source`: `/households/<household uuid>/<module>`.
    #[must_use]
    pub fn source(&self) -> String {
        format!("/households/{}/{}", self.household.uuid(), self.module)
    }

    /// The `CloudEvents` 1.0 JSON form, with the `household` and (when set)
    /// `subjectversion` extensions.
    #[must_use]
    pub fn to_cloudevent_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("specversion".into(), json!("1.0"));
        out.insert("id".into(), json!(self.id.uuid().to_string()));
        out.insert("type".into(), json!(self.type_));
        out.insert("source".into(), json!(self.source()));
        out.insert("subject".into(), json!(self.subject.to_string()));
        // RFC 3339 has no form for years outside 0..=9999; `time` is optional in
        // CloudEvents, so such an event goes without it rather than with a bad value.
        match self.time.format(&Rfc3339) {
            Ok(time) => {
                out.insert("time".into(), json!(time));
            }
            Err(error) => tracing::warn!(event.id = %self.id, %error, "event time not RFC 3339"),
        }
        out.insert("datacontenttype".into(), json!("application/json"));
        out.insert("household".into(), json!(self.household.uuid().to_string()));
        if let Some(version) = self.subject_version {
            out.insert("subjectversion".into(), json!(version));
        }
        if self.snapshot {
            out.insert("snapshot".into(), json!(true));
        }
        out.insert("data".into(), self.data.clone());
        Value::Object(out)
    }
}

fn refuse(
    module: &'static str,
    kind: &'static str,
    item: &str,
    reason: String,
) -> ContributionError {
    ContributionError {
        modules: vec![module],
        kind,
        item: item.to_owned(),
        reason,
    }
}

/// Checks event types: `dev.stube.<module>.<type>.<verb>` for the contributing module,
/// and a read permission exactly when the type is client-visible.
pub(crate) struct EventTypeValidator;

impl ContributionValidator for EventTypeValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        for (module, ty) in all.get::<EventType>() {
            let mut fail = |reason: String| {
                errors.push(refuse(module, EventType::KIND, &ty.type_, reason));
            };
            let own = ty
                .type_
                .strip_prefix("dev.stube.")
                .filter(|rest| has_module_prefix(module, rest));
            if own.is_none_or(|rest| rest.split('.').count() < 3) {
                fail(format!(
                    "the type must be `dev.stube.{module}.<type>.<verb-past-tense>`"
                ));
            }
            let permission_ok = ty
                .read_permission
                .as_deref()
                .is_some_and(crate::pattern::is_segment);
            if ty.client_visible != permission_ok
                || (ty.read_permission.is_some() && !permission_ok)
            {
                fail(
                    "a client-visible type needs a read permission matching `[a-z][a-z0-9_-]*`, \
                     and only a client-visible type has one"
                        .to_owned(),
                );
            }
        }
        into_result(errors)
    }
}

const RECORD_MATCH_EVENT: &str = "dev.stube.records.record.updated";

/// Checks subscribers: the module's prefix, at least one pattern, patterns that parse,
/// instance scope only for the core, and opt-in comparison delivery constraints.
pub(crate) struct EventSubscriberValidator;

impl ContributionValidator for EventSubscriberValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        for (module, sub) in all.get::<EventSubscriber>() {
            let mut fail = |reason: String| {
                errors.push(refuse(module, EventSubscriber::KIND, &sub.name, reason));
            };
            if !has_module_prefix(module, &sub.name) {
                fail(format!("the name must be `{module}.<name>`"));
            }
            if sub.patterns.is_empty() {
                fail("at least one type pattern is required".to_owned());
            }
            for pattern in &sub.patterns {
                if let Err(error) = TypePattern::parse(pattern) {
                    fail(error.to_string());
                }
            }
            if sub.scope == SubscriberScope::Instance && module != CORE_ID {
                fail("only the core may subscribe in instance scope".to_owned());
            }
            if sub.record_matches {
                let missing: Vec<&'static str> =
                    [Capability::Events, Capability::RecordComparisons]
                        .into_iter()
                        .filter(|capability| !all.declares(module, *capability))
                        .map(|capability| capability.name())
                        .collect();
                if !missing.is_empty() {
                    fail(format!(
                        "a comparison subscriber must declare the capabilities {}",
                        missing.join(" and ")
                    ));
                }
                if sub.patterns.len() != 1 || sub.patterns[0] != RECORD_MATCH_EVENT {
                    fail(format!(
                        "a comparison subscriber must subscribe only to `{RECORD_MATCH_EVENT}`"
                    ));
                }
                if sub.backfill {
                    fail("a comparison subscriber cannot backfill".to_owned());
                }
                if sub.scope != SubscriberScope::Household {
                    fail("a comparison subscriber must use household scope".to_owned());
                }
            }
        }
        into_result(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_serializes_to_cloudevents_1_0_with_household_extension() {
        let household = HouseholdId::new();
        let subject: GlobalId = format!("stube:files:file:{}", uuid::Uuid::now_v7())
            .parse()
            .unwrap();
        let id = EventId::new();
        let time = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let envelope = EventEnvelope::new(
            id,
            household,
            "files",
            "dev.stube.files.file.created",
            subject.clone(),
            json!({"name": "a"}),
            time,
        )
        .with_subject_version(Some(7));
        let json = envelope.to_cloudevent_json();

        let hh = household.uuid().to_string();
        assert_eq!(
            json,
            json!({
                "specversion": "1.0",
                "id": id.uuid().to_string(),
                "type": "dev.stube.files.file.created",
                "source": format!("/households/{hh}/files"),
                "subject": subject.to_string(),
                "time": "2023-11-14T22:13:20Z",
                "datacontenttype": "application/json",
                "household": hh,
                "subjectversion": 7,
                "data": {"name": "a"},
            })
        );
        assert_eq!(id.uuid().get_version_num(), 7);

        let mut unversioned = envelope;
        unversioned.subject_version = None;
        assert!(
            unversioned
                .to_cloudevent_json()
                .get("subjectversion")
                .is_none()
        );
    }
}

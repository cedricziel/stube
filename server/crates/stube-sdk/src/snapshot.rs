//! Snapshot backfill (R67): a module whose objects others derive data from pages through
//! a household's current objects, so a subscriber that starts late still sees them.

use time::OffsetDateTime;

use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};
use crate::ctx::ModuleCtx;
use crate::problem::Problem;
use crate::scope::HouseholdTx;
use crate::{BoxFuture, GlobalId};

/// Serves snapshot records for one event type prefix, e.g. `dev.stube.contacts.contact`.
/// Contributed as `Box<dyn SnapshotSource>`; one source per prefix.
pub trait SnapshotSource: Send + Sync {
    /// The event type prefix this source serves.
    fn event_type_prefix(&self) -> &'static str;

    /// Up to `limit` records of the transaction's household in a stable order, starting
    /// after the opaque cursor `after` (from a previous page's `next`).
    fn page<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        tx: &'a mut HouseholdTx,
        after: Option<&'a str>,
        limit: u32,
    ) -> BoxFuture<'a, Result<SnapshotPage, Problem>>;

    /// The `CloudEvents` type of its records: `<prefix>.snapshot`.
    fn event_type(&self) -> String {
        format!("{}.snapshot", self.event_type_prefix())
    }
}

impl Contribution for Box<dyn SnapshotSource> {
    const KIND: &'static str = "snapshot-source";

    fn key(&self) -> Option<String> {
        Some(self.event_type_prefix().to_owned())
    }
}

/// One page of snapshot records.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SnapshotPage {
    /// The records, in the source's stable order.
    pub records: Vec<SnapshotRecord>,
    /// The cursor for the next page; `None` after the last one.
    pub next: Option<String>,
}

impl SnapshotPage {
    /// A page.
    #[must_use]
    pub const fn new(records: Vec<SnapshotRecord>, next: Option<String>) -> Self {
        Self { records, next }
    }
}

/// One object as of the snapshot, emitted as an event of type `<prefix>.snapshot`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SnapshotRecord {
    /// The object.
    pub subject: GlobalId,
    /// The same data a live event for the object carries.
    pub data: serde_json::Value,
    /// When the object last changed.
    pub time: OffsetDateTime,
}

impl SnapshotRecord {
    /// A record for `subject`.
    #[must_use]
    pub const fn new(subject: GlobalId, data: serde_json::Value, time: OffsetDateTime) -> Self {
        Self {
            subject,
            data,
            time,
        }
    }
}

/// A subscriber's request to receive snapshot records for a prefix before live events.
/// Carried by the event subscriber declaration of jobs-and-events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct BackfillDecl {
    /// The subscriber's name.
    pub subscriber: &'static str,
    /// The event type prefix it backfills.
    pub event_type_prefix: &'static str,
}

impl BackfillDecl {
    /// Declares that `subscriber` backfills `event_type_prefix`.
    #[must_use]
    pub const fn new(subscriber: &'static str, event_type_prefix: &'static str) -> Self {
        Self {
            subscriber,
            event_type_prefix,
        }
    }
}

impl Contribution for BackfillDecl {
    const KIND: &'static str = "backfill";

    fn key(&self) -> Option<String> {
        Some(format!("{} {}", self.subscriber, self.event_type_prefix))
    }
}

/// Refuses a prefix outside the contributing module's own `dev.stube.<module>.` events:
/// a module publishes, and therefore snapshots, only its own event types.
pub(crate) struct SnapshotSourceValidator;

impl ContributionValidator for SnapshotSourceValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let errors = all
            .get::<Box<dyn SnapshotSource>>()
            .filter(|(module, source)| !is_own_prefix(module, source.event_type_prefix()))
            .map(|(module, source)| ContributionError {
                modules: vec![module],
                kind: <Box<dyn SnapshotSource>>::KIND,
                item: source.event_type_prefix().to_owned(),
                reason: format!(
                    "the prefix must be `dev.stube.{module}.<type>` with segments matching `[a-z][a-z0-9_-]*`"
                ),
            })
            .collect();
        into_result(errors)
    }
}

fn is_own_prefix(module: &str, prefix: &str) -> bool {
    prefix
        .strip_prefix("dev.stube.")
        .and_then(|rest| rest.strip_prefix(module))
        .and_then(|rest| rest.strip_prefix('.'))
        .is_some_and(|types| {
            types.split('.').all(|segment| {
                segment
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_lowercase)
                    && segment.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
                    })
            })
        })
}

/// Refuses a backfill for a prefix no enabled module serves.
pub(crate) struct BackfillValidator;

impl ContributionValidator for BackfillValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let served: Vec<&str> = all
            .get::<Box<dyn SnapshotSource>>()
            .map(|(_, source)| source.event_type_prefix())
            .collect();
        let errors: Vec<ContributionError> = all
            .get::<BackfillDecl>()
            .filter(|(_, decl)| !served.contains(&decl.event_type_prefix))
            .map(|(module, decl)| ContributionError {
                modules: vec![module],
                kind: BackfillDecl::KIND,
                item: decl.event_type_prefix.to_owned(),
                reason: format!(
                    "subscriber `{}` backfills a prefix no enabled module serves with a snapshot source",
                    decl.subscriber
                ),
            })
            .collect();
        into_result(errors)
    }
}

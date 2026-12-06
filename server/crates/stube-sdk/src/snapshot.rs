//! Snapshot backfill (R67): a module whose objects others derive data from pages through
//! a household's current objects, so a subscriber that starts late still sees them.

use time::OffsetDateTime;

use crate::GlobalId;
use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator,
};

/// Serves snapshot records for one event type prefix, e.g. `dev.stube.contacts.contact`.
/// Contributed as `Box<dyn SnapshotSource>`; one source per prefix.
///
/// Paging through a household's objects (`page`) arrives with `ModuleCtx` and
/// `HouseholdTx` (task 6.3).
pub trait SnapshotSource: Send + Sync {
    /// The event type prefix this source serves.
    fn event_type_prefix(&self) -> &'static str;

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
}

/// Duplicates per prefix are refused by key; nothing else to check.
pub(crate) struct SnapshotSourceValidator;

impl ContributionValidator for SnapshotSourceValidator {
    fn validate(&self, _all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        Ok(())
    }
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
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

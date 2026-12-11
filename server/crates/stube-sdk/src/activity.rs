//! Activity contracts (search-and-activity design D1 and D7): the `ActivityStreams 2.0`
//! activities modules record in their own transactions, and the household feed the core
//! serves from them.

use std::sync::Arc;

use time::OffsetDateTime;
use uuid::Uuid;

use crate::BoxFuture;
use crate::ids::GlobalId;
use crate::principal::Principal;
use crate::problem::Problem;
use crate::scope::HouseholdTx;

/// The `ActivityStreams 2.0` activity types a module may record (D1: `Join`, `Leave`,
/// `Invite`, `Accept`, `Reject` and `Undo` are not part of v1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ActivityType {
    /// The object came into existence.
    Create,
    /// The object changed.
    Update,
    /// The object was removed.
    Delete,
    /// The object was added to `target`.
    Add,
    /// The object was taken out of `origin`.
    Remove,
    /// The object moved from `origin` to `target`.
    Move,
}

impl ActivityType {
    /// The `ActivityStreams 2.0` name, e.g. `Create`.
    #[must_use]
    pub const fn as2_name(self) -> &'static str {
        match self {
            Self::Create => "Create",
            Self::Update => "Update",
            Self::Delete => "Delete",
            Self::Add => "Add",
            Self::Remove => "Remove",
            Self::Move => "Move",
        }
    }

    /// The type named `name`, as `ActivityStreams 2.0` spells it.
    #[must_use]
    pub fn from_as2_name(name: &str) -> Option<Self> {
        match name {
            "Create" => Some(Self::Create),
            "Update" => Some(Self::Update),
            "Delete" => Some(Self::Delete),
            "Add" => Some(Self::Add),
            "Remove" => Some(Self::Remove),
            "Move" => Some(Self::Move),
            _ => None,
        }
    }

    /// Whether recording it requires `target` (D1: `Add` and `Move`).
    #[must_use]
    pub const fn requires_target(self) -> bool {
        matches!(self, Self::Add | Self::Move)
    }

    /// Whether recording it requires `origin` (D1: `Remove` and `Move`).
    #[must_use]
    pub const fn requires_origin(self) -> bool {
        matches!(self, Self::Remove | Self::Move)
    }
}

impl serde::Serialize for ActivityType {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as2_name())
    }
}

impl<'de> serde::Deserialize<'de> for ActivityType {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_as2_name(&name).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "`{name}` is not an `ActivityStreams 2.0` activity type a module may record"
            ))
        })
    }
}

/// One activity a module records in the transaction that makes the change.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct NewActivity {
    /// Create, Update, Delete, Add, Remove or Move.
    pub kind: ActivityType,
    /// The account, group or service that acted.
    pub actor: GlobalId,
    /// The object, owned by the recording module.
    pub object: GlobalId,
    /// Where it was added or moved to; required for `Add` and `Move`.
    pub target: Option<GlobalId>,
    /// Where it was removed or moved from; required for `Remove` and `Move`,
    /// optional for `Delete`.
    pub origin: Option<GlobalId>,
    /// When it happened; the core clamps it to the commit time. `None` uses the
    /// transaction's clock.
    pub published: Option<OffsetDateTime>,
}

impl NewActivity {
    /// A `kind` activity of `actor` on `object`.
    #[must_use]
    pub fn new(kind: ActivityType, actor: GlobalId, object: GlobalId) -> Self {
        Self {
            kind,
            actor,
            object,
            target: None,
            origin: None,
            published: None,
        }
    }

    /// Sets `target`.
    #[must_use]
    pub fn target(mut self, target: GlobalId) -> Self {
        self.target = Some(target);
        self
    }

    /// Sets `origin`.
    #[must_use]
    pub fn origin(mut self, origin: GlobalId) -> Self {
        self.origin = Some(origin);
        self
    }

    /// Sets when it happened; the core clamps it to the commit time.
    #[must_use]
    pub const fn published(mut self, published: OffsetDateTime) -> Self {
        self.published = Some(published);
        self
    }

    /// Checks the activity against the `ActivityStreams 2.0` vocabulary for `module`.
    ///
    /// # Errors
    ///
    /// [`ActivityError::InvalidActivity`] when `object` belongs to another module,
    /// when `Add` or `Move` lacks a target, or when `Remove` or `Move` lacks an origin.
    pub fn validate(&self, module: &str) -> Result<(), ActivityError> {
        if self.object.module() != module {
            return Err(ActivityError::InvalidActivity(format!(
                "`{}` belongs to module `{}`, not `{module}`",
                self.object,
                self.object.module()
            )));
        }
        if self.kind.requires_target() && self.target.is_none() {
            return Err(ActivityError::InvalidActivity(format!(
                "a `{}` activity needs a target",
                self.kind.as2_name()
            )));
        }
        if self.kind.requires_origin() && self.origin.is_none() {
            return Err(ActivityError::InvalidActivity(format!(
                "a `{}` activity needs an origin",
                self.kind.as2_name()
            )));
        }
        Ok(())
    }
}

/// One stored activity, as the feed returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ActivityRecord {
    /// The activity's id (`UUIDv7`, newest last).
    pub id: Uuid,
    /// Its kind.
    pub kind: ActivityType,
    /// The account, group or service that acted.
    pub actor: GlobalId,
    /// The object.
    pub object: GlobalId,
    /// Where it was added or moved to.
    pub target: Option<GlobalId>,
    /// Where it was removed or moved from.
    pub origin: Option<GlobalId>,
    /// When it happened, clamped to its commit time.
    pub published: OffsetDateTime,
    /// The current name for the actor, omitted when it is no longer a household member.
    pub actor_name: Option<String>,
    /// The current object summary, omitted for a deleted object or resolver omission.
    pub object_summary: Option<crate::objects::ObjectSummary>,
    /// The current target summary when the activity has a resolvable target.
    pub target_summary: Option<crate::objects::ObjectSummary>,
    /// The current origin summary when the activity has a resolvable origin.
    pub origin_summary: Option<crate::objects::ObjectSummary>,
    /// True when this entry represents deletion of an object that no longer exists.
    pub object_tombstone: bool,
    /// Present when this entry combines adjacent visible activities.
    pub aggregate: Option<ActivityAggregate>,
}

/// The visible members represented by one aggregated feed entry.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ActivityAggregate {
    /// Number of visible underlying activities.
    pub total_items: u32,
    /// Time of the oldest underlying activity.
    pub start_time: OffsetDateTime,
    /// Up to ten sample object IDs, newest first.
    pub items: Vec<GlobalId>,
    /// Resolved current summaries for the sample IDs.
    pub item_summaries: Vec<crate::objects::ObjectSummary>,
    /// UUID and time of the oldest underlying activity, used as the feed keyset.
    pub last_activity_id: Uuid,
    /// Publication time of the oldest underlying activity, used as the feed keyset.
    pub last_published: OffsetDateTime,
}

impl ActivityAggregate {
    /// A visible aggregate with its bounded `ActivityStreams` sample.
    #[must_use]
    pub fn new(total_items: u32, start_time: OffsetDateTime, items: Vec<GlobalId>) -> Self {
        Self {
            total_items,
            start_time,
            items,
            item_summaries: Vec::new(),
            last_activity_id: Uuid::nil(),
            last_published: start_time,
        }
    }

    /// Sets the keyset position of its oldest underlying activity.
    #[must_use]
    pub const fn keyset(mut self, id: Uuid, published: OffsetDateTime) -> Self {
        self.last_activity_id = id;
        self.last_published = published;
        self
    }

    /// Sets the resolved summaries corresponding to `items`.
    #[must_use]
    pub fn item_summaries(mut self, summaries: Vec<crate::objects::ObjectSummary>) -> Self {
        self.item_summaries = summaries;
        self
    }
}

impl ActivityRecord {
    /// A stored activity.
    #[must_use]
    pub fn new(
        id: Uuid,
        kind: ActivityType,
        actor: GlobalId,
        object: GlobalId,
        published: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            kind,
            actor,
            object,
            target: None,
            origin: None,
            published,
            actor_name: None,
            object_summary: None,
            target_summary: None,
            origin_summary: None,
            object_tombstone: false,
            aggregate: None,
        }
    }

    /// Sets `target`.
    #[must_use]
    pub fn target(mut self, target: GlobalId) -> Self {
        self.target = Some(target);
        self
    }

    /// Sets `origin`.
    #[must_use]
    pub fn origin(mut self, origin: GlobalId) -> Self {
        self.origin = Some(origin);
        self
    }

    /// Sets the actor's current household-visible name.
    #[must_use]
    pub fn actor_name(mut self, name: impl Into<String>) -> Self {
        self.actor_name = Some(name.into());
        self
    }

    /// Sets the resolved object summary.
    #[must_use]
    pub fn object_summary(mut self, summary: crate::objects::ObjectSummary) -> Self {
        self.object_summary = Some(summary);
        self
    }

    /// Sets the resolved target summary.
    #[must_use]
    pub fn target_summary(mut self, summary: crate::objects::ObjectSummary) -> Self {
        self.target_summary = Some(summary);
        self
    }

    /// Sets the resolved origin summary.
    #[must_use]
    pub fn origin_summary(mut self, summary: crate::objects::ObjectSummary) -> Self {
        self.origin_summary = Some(summary);
        self
    }

    /// Marks a Delete whose object was destroyed.
    #[must_use]
    pub const fn tombstone(mut self) -> Self {
        self.object_tombstone = true;
        self
    }

    /// Sets the aggregation details.
    #[must_use]
    pub fn aggregate(mut self, aggregate: ActivityAggregate) -> Self {
        self.aggregate = Some(aggregate);
        self
    }
}

/// A household feed request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct FeedQuery {
    /// Only activities about this object (the caller must be able to view it).
    pub object: Option<GlobalId>,
    /// The page size; `None` uses the server's default.
    pub limit: Option<u32>,
    /// The sealed cursor of the previous page.
    pub cursor: Option<String>,
}

impl FeedQuery {
    /// An unfiltered feed request.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Only activities about `object`.
    #[must_use]
    pub fn object(mut self, object: GlobalId) -> Self {
        self.object = Some(object);
        self
    }

    /// Limits this page to at most `limit` entries; the service clamps it to 1–100.
    #[must_use]
    pub const fn limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Continues after a previous page's sealed cursor.
    #[must_use]
    pub fn cursor(mut self, cursor: impl Into<String>) -> Self {
        self.cursor = Some(cursor.into());
        self
    }
}

/// One page of the household feed, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FeedPage {
    /// The activities the caller may see.
    pub items: Vec<ActivityRecord>,
    /// The cursor of the next page; `None` after the last one.
    pub next_cursor: Option<String>,
}

impl FeedPage {
    /// A page.
    #[must_use]
    pub fn new(items: Vec<ActivityRecord>, next_cursor: Option<String>) -> Self {
        Self { items, next_cursor }
    }
}

/// Why recording an activity failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ActivityError {
    /// The manifest does not declare the `activity` capability.
    #[error("the module does not declare the activity capability")]
    Capability,
    /// The activity breaks the `ActivityStreams 2.0` vocabulary or is another module's.
    #[error("invalid activity: {0}")]
    InvalidActivity(String),
    /// The activity could not be stored.
    #[error("activity storage failed: {0}")]
    Storage(String),
}

/// The activity service of the core, as a module reaches it through `ctx.activity()`.
pub trait Activity: Send + Sync {
    /// Records `activity` in the caller's transaction; it exists only if the transaction
    /// commits, and `published` is clamped to the commit time.
    ///
    /// # Errors
    ///
    /// [`ActivityError::InvalidActivity`] for an activity outside the vocabulary, and
    /// [`ActivityError::Storage`] when it cannot be stored.
    fn record<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        activity: NewActivity,
    ) -> BoxFuture<'a, Result<Uuid, ActivityError>>;

    /// The household feed `p` may see, newest first (D7: read-time visibility on the
    /// object, target and origin).
    ///
    /// # Errors
    ///
    /// The problem of an unusable cursor or a missing household.
    fn feed<'a>(
        &'a self,
        p: &'a Principal,
        query: FeedQuery,
    ) -> BoxFuture<'a, Result<FeedPage, Problem>>;
}

/// [`Activity`] bound to the module that asked for it: it refuses an activity about
/// another module's object before the service sees it, so ownership is checked once, in
/// the core, for every module (D1).
pub struct ModuleActivity {
    module: &'static str,
    activity: Arc<dyn Activity>,
}

impl ModuleActivity {
    /// The activity service as `module` sees it.
    #[must_use]
    pub fn new(module: &'static str, activity: Arc<dyn Activity>) -> Self {
        Self { module, activity }
    }
}

impl std::fmt::Debug for ModuleActivity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModuleActivity")
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

impl Activity for ModuleActivity {
    fn record<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        activity: NewActivity,
    ) -> BoxFuture<'a, Result<Uuid, ActivityError>> {
        match activity.validate(self.module) {
            Ok(()) => self.activity.record(tx, activity),
            Err(error) => Box::pin(async { Err(error) }),
        }
    }

    fn feed<'a>(
        &'a self,
        p: &'a Principal,
        query: FeedQuery,
    ) -> BoxFuture<'a, Result<FeedPage, Problem>> {
        self.activity.feed(p, query)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A global ID of `module`.
    fn id(module: &str, ty: &str) -> GlobalId {
        GlobalId::from_parts(module, ty, Uuid::now_v7()).unwrap()
    }

    #[test]
    fn move_without_origin_is_invalid() {
        let activity = NewActivity::new(
            ActivityType::Move,
            id("core", "account"),
            id("files", "file"),
        )
        .target(id("files", "folder"));
        let error = activity.validate("files").unwrap_err();
        assert!(matches!(error, ActivityError::InvalidActivity(_)));
        assert!(
            activity
                .origin(id("files", "folder"))
                .validate("files")
                .is_ok()
        );
    }

    #[test]
    fn add_without_target_is_invalid() {
        let activity = NewActivity::new(
            ActivityType::Add,
            id("core", "account"),
            id("photos", "photo"),
        );
        let error = activity.validate("photos").unwrap_err();
        assert!(matches!(error, ActivityError::InvalidActivity(_)));
        assert!(
            activity
                .target(id("photos", "album"))
                .validate("photos")
                .is_ok()
        );
    }

    #[test]
    fn remove_without_origin_is_invalid() {
        let activity = NewActivity::new(
            ActivityType::Remove,
            id("core", "account"),
            id("photos", "photo"),
        );
        let error = activity.validate("photos").unwrap_err();
        assert!(matches!(error, ActivityError::InvalidActivity(_)));
    }

    #[test]
    fn rejects_foreign_object() {
        let activity = NewActivity::new(
            ActivityType::Update,
            id("core", "account"),
            id("files", "file"),
        );
        let error = activity.validate("photos").unwrap_err();
        assert!(matches!(error, ActivityError::InvalidActivity(_)));
        assert!(activity.validate("files").is_ok());
    }

    #[test]
    fn delete_may_carry_an_origin_but_needs_none() {
        let activity = NewActivity::new(
            ActivityType::Delete,
            id("core", "account"),
            id("files", "file"),
        );
        assert!(activity.validate("files").is_ok());
        assert!(
            activity
                .origin(id("files", "folder"))
                .validate("files")
                .is_ok()
        );
    }

    #[test]
    fn activity_type_serialises_as_as2_name() {
        for (kind, name) in [
            (ActivityType::Create, "Create"),
            (ActivityType::Update, "Update"),
            (ActivityType::Delete, "Delete"),
            (ActivityType::Add, "Add"),
            (ActivityType::Remove, "Remove"),
            (ActivityType::Move, "Move"),
        ] {
            assert_eq!(kind.as2_name(), name);
            assert_eq!(serde_json::to_string(&kind).unwrap(), format!("\"{name}\""));
            assert_eq!(
                serde_json::from_str::<ActivityType>(&format!("\"{name}\"")).unwrap(),
                kind
            );
        }
        assert!(serde_json::from_str::<ActivityType>("\"Join\"").is_err());
    }
}

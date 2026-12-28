//! User notifications (change `notifications-and-outbound`, design D4 and D13).
//!
//! A module contributes [`NotificationKind`]s and sends through `ctx.notify()`; the core
//! keeps each account's inbox.

use std::sync::Arc;

use crate::BoxFuture;
use crate::contributions::{AllContributions, into_result};
use crate::contributions::{Contribution, ContributionError, ContributionValidator};
use crate::ids::{AccountId, GlobalId, Id};
use crate::jobs::has_module_prefix;
use crate::module::Capability;
use crate::problem::{CoreProblem, Problem};
use crate::scope::HouseholdTx;

crate::id_kind!(Notification, "core", "notification");
/// `stube:core:notification:<uuid>`.
pub type NotificationId = Id<Notification>;

/// Longest title, in characters.
pub const MAX_TITLE_CHARS: usize = 120;
/// Longest body, in characters.
pub const MAX_BODY_CHARS: usize = 500;
/// Longest `dedup_key`, in characters.
pub const MAX_DEDUP_KEY_CHARS: usize = 128;

/// Where a notification reaches its recipient. New channels arrive as new fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Channels {
    /// The inbox the clients show.
    pub in_app: bool,
}

impl Channels {
    /// Only the inbox.
    #[must_use]
    pub const fn in_app() -> Self {
        Self { in_app: true }
    }

    /// No channel: people turn this kind on themselves.
    #[must_use]
    pub const fn none() -> Self {
        Self { in_app: false }
    }
}

/// A kind of notification a module sends. Its key is the kind.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct NotificationKind {
    /// `<module>.<name>`, with the contributing module's id as prefix.
    pub kind: String,
    /// The preference category, `[a-z][a-z0-9-]*`. A person switches per category.
    pub category: String,
    /// Shown in preferences; all kinds of one category must agree.
    pub category_title: String,
    /// The channels without a person's choice; all kinds of one category must agree.
    pub default_channels: Channels,
}

impl NotificationKind {
    /// A kind that reaches the inbox unless the person turns its category off.
    #[must_use]
    pub fn new(
        kind: impl Into<String>,
        category: impl Into<String>,
        category_title: impl Into<String>,
    ) -> Self {
        Self {
            kind: kind.into(),
            category: category.into(),
            category_title: category_title.into(),
            default_channels: Channels::in_app(),
        }
    }

    /// Sets the channels used without a person's choice.
    #[must_use]
    pub const fn default_channels(mut self, channels: Channels) -> Self {
        self.default_channels = channels;
        self
    }
}

impl Contribution for NotificationKind {
    const KIND: &'static str = "notification-kind";

    fn key(&self) -> Option<String> {
        Some(self.kind.clone())
    }

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Notify)
    }
}

/// Checks each kind's prefix and category, and that one category has one title and one
/// default, because a person sees and switches it once.
pub(crate) struct NotificationKindValidator;

impl ContributionValidator for NotificationKindValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        let kinds: Vec<_> = all.get::<NotificationKind>().collect();
        for (index, (module, kind)) in kinds.iter().enumerate() {
            let mut fail = |reason: String| {
                errors.push(ContributionError {
                    modules: vec![module],
                    kind: NotificationKind::KIND,
                    item: kind.kind.clone(),
                    reason,
                });
            };
            if !has_module_prefix(module, &kind.kind) {
                fail(format!("the kind must be `{module}.<name>`"));
            }
            if !crate::ids::is_valid_segment(&kind.category) {
                fail(format!(
                    "category `{}` must match `[a-z][a-z0-9-]*`",
                    kind.category
                ));
            }
            if kind.category_title.trim().is_empty() {
                fail("the category needs a title".to_owned());
            }
            if let Some((_, first)) = kinds[..index]
                .iter()
                .find(|(_, other)| other.category == kind.category)
                && (first.category_title != kind.category_title
                    || first.default_channels != kind.default_channels)
            {
                fail(format!(
                    "category `{}` has another title or default in `{}`",
                    kind.category, first.kind
                ));
            }
        }
        into_result(errors)
    }
}

/// A notification to send. Title and body name no object and no person: a stored name
/// outlives the access to it. Readers see names from `subject` and `actor`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct NewNotification {
    /// The member who receives it.
    pub recipient: AccountId,
    /// A kind the sending module contributes.
    pub kind: String,
    /// Plain text, 1 to [`MAX_TITLE_CHARS`] characters.
    pub title: String,
    /// Plain text, at most [`MAX_BODY_CHARS`] characters.
    pub body: String,
    /// What it is about. The notification is shown only while the recipient can view it.
    pub subject: Option<GlobalId>,
    /// Who caused it.
    pub actor: Option<AccountId>,
    /// At most one notification per recipient and kind carries this key.
    pub dedup_key: Option<String>,
}

impl NewNotification {
    /// A notification with a title only.
    #[must_use]
    pub fn new(recipient: AccountId, kind: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            recipient,
            kind: kind.into(),
            title: title.into(),
            body: String::new(),
            subject: None,
            actor: None,
            dedup_key: None,
        }
    }

    /// Sets the body.
    #[must_use]
    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = body.into();
        self
    }

    /// Sets what the notification is about.
    #[must_use]
    pub fn subject(mut self, subject: GlobalId) -> Self {
        self.subject = Some(subject);
        self
    }

    /// Sets who caused it.
    #[must_use]
    pub const fn actor(mut self, actor: AccountId) -> Self {
        self.actor = Some(actor);
        self
    }

    /// Sets the deduplication key.
    #[must_use]
    pub fn dedup_key(mut self, key: impl Into<String>) -> Self {
        self.dedup_key = Some(key.into());
        self
    }

    /// Checks the lengths.
    ///
    /// # Errors
    ///
    /// [`NotifyError::Invalid`] names the field.
    pub fn validate(&self) -> Result<(), NotifyError> {
        let invalid = |reason: &str| Err(NotifyError::Invalid(reason.to_owned()));
        if self.title.trim().is_empty() || self.title.chars().count() > MAX_TITLE_CHARS {
            return invalid("the title needs 1 to 120 characters");
        }
        if self.body.chars().count() > MAX_BODY_CHARS {
            return invalid("the body takes at most 500 characters");
        }
        if let Some(key) = &self.dedup_key
            && (key.is_empty() || key.chars().count() > MAX_DEDUP_KEY_CHARS)
        {
            return invalid("the dedup key needs 1 to 128 characters");
        }
        Ok(())
    }
}

/// What [`Notify::send`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SendOutcome {
    /// Stored as a new notification.
    Stored(NotificationId),
    /// The recipient already has this one.
    Deduplicated(NotificationId),
    /// The recipient turned every channel off; nothing was written.
    Suppressed,
}

/// Why a notification was not sent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum NotifyError {
    /// The module contributes no such kind.
    #[error("unknown notification kind")]
    UnknownKind,
    /// A field is empty or too long.
    #[error("invalid notification: {0}")]
    Invalid(String),
    /// The recipient is not a member of the household.
    #[error("the recipient is not a member of the household")]
    RecipientNotMember,
    /// The module is off for the household.
    #[error("the module is disabled for the household")]
    ModuleDisabled,
    /// The notification could not be stored.
    #[error("notification storage failed: {0}")]
    Storage(String),
}

impl From<NotifyError> for Problem {
    fn from(error: NotifyError) -> Self {
        let core = match &error {
            NotifyError::Invalid(_) | NotifyError::RecipientNotMember => CoreProblem::Validation,
            NotifyError::ModuleDisabled => CoreProblem::NotFound,
            NotifyError::UnknownKind | NotifyError::Storage(_) => {
                tracing::error!(%error, "notification not sent");
                CoreProblem::Internal
            }
        };
        Self::core(core)
    }
}

/// Somebody looked at `subject`: their notifications about it are done with.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SubjectRead {
    /// Whose notifications.
    pub recipient: AccountId,
    /// What they looked at.
    pub subject: GlobalId,
    /// The calling module, whose kinds alone change. `ctx.notify()` sets it.
    pub module: String,
}

impl SubjectRead {
    /// `recipient` looked at `subject`.
    #[must_use]
    pub const fn new(recipient: AccountId, subject: GlobalId) -> Self {
        Self {
            recipient,
            subject,
            module: String::new(),
        }
    }
}

/// The notification service, as a module reaches it through `ctx.notify()`.
pub trait Notify: Send + Sync {
    /// Sends in the caller's transaction: nothing is stored unless it commits.
    ///
    /// # Errors
    ///
    /// See [`NotifyError`].
    fn send<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        notification: NewNotification,
    ) -> BoxFuture<'a, Result<SendOutcome, NotifyError>>;

    /// Marks the recipient's unread notifications of the calling module's kinds about
    /// the subject read, in the caller's transaction. Returns how many changed.
    ///
    /// # Errors
    ///
    /// [`NotifyError::Storage`].
    fn mark_subject_read<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        read: SubjectRead,
    ) -> BoxFuture<'a, Result<u64, NotifyError>>;
}

/// [`Notify`] bound to the module that asked for it: it refuses another module's kinds
/// and over-long text before the service sees them.
pub struct ModuleNotify {
    module: &'static str,
    notify: Arc<dyn Notify>,
}

impl ModuleNotify {
    /// The notification service as `module` sees it.
    #[must_use]
    pub fn new(module: &'static str, notify: Arc<dyn Notify>) -> Self {
        Self { module, notify }
    }

    pub(crate) fn check(&self, notification: &NewNotification) -> Result<(), NotifyError> {
        if !has_module_prefix(self.module, &notification.kind) {
            return Err(NotifyError::UnknownKind);
        }
        notification.validate()
    }

    pub(crate) fn bind(&self, mut read: SubjectRead) -> SubjectRead {
        self.module.clone_into(&mut read.module);
        read
    }
}

impl std::fmt::Debug for ModuleNotify {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModuleNotify")
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

impl Notify for ModuleNotify {
    fn send<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        notification: NewNotification,
    ) -> BoxFuture<'a, Result<SendOutcome, NotifyError>> {
        match self.check(&notification) {
            Ok(()) => self.notify.send(tx, notification),
            Err(error) => Box::pin(async { Err(error) }),
        }
    }

    fn mark_subject_read<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        read: SubjectRead,
    ) -> BoxFuture<'a, Result<u64, NotifyError>> {
        self.notify.mark_subject_read(tx, self.bind(read))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titled(title: &str) -> NewNotification {
        NewNotification::new(AccountId::new(), "photos.album-photos", title)
    }

    #[test]
    fn title_over_120_chars_is_invalid() {
        assert_eq!(titled(&"ä".repeat(120)).validate(), Ok(()));
        for bad in [
            titled(&"ä".repeat(121)),
            titled(" "),
            titled("t").body("b".repeat(501)),
            titled("t").dedup_key("k".repeat(129)),
            titled("t").dedup_key(""),
        ] {
            assert!(
                matches!(bad.validate(), Err(NotifyError::Invalid(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn notify_error_maps_to_problem_type_and_status() {
        for (error, expected) in [
            (
                NotifyError::Invalid("title".into()),
                CoreProblem::Validation,
            ),
            (NotifyError::RecipientNotMember, CoreProblem::Validation),
            (NotifyError::ModuleDisabled, CoreProblem::NotFound),
            (NotifyError::UnknownKind, CoreProblem::Internal),
            (NotifyError::Storage("down".into()), CoreProblem::Internal),
        ] {
            let problem = Problem::from(error);
            let core = Problem::core(expected);
            assert_eq!(
                (problem.type_uri(), problem.status()),
                (core.type_uri(), core.status())
            );
        }
    }
}

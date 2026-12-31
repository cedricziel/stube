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

/// A title that a kind writes, in English, and the same words in other languages.
///
/// The English words are what is stored. The core reads a stored title back and says it in
/// the reader's language. When the English words change, keep the old sentence on the kind
/// after the new one: notifications written before still carry it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sentence {
    english: Words,
    translations: Vec<(&'static str, Words)>,
}

/// The words for one, and for any other count, where `{n}` stands for the count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Words {
    one: &'static str,
    other: &'static str,
}

const COUNT: &str = "{n}";

impl Sentence {
    /// A title that is always the same.
    #[must_use]
    pub const fn new(english: &'static str) -> Self {
        Self::counted(english, english)
    }

    /// A title with a count, such as "1 new photo" and "{n} new photos".
    #[must_use]
    pub const fn counted(one: &'static str, other: &'static str) -> Self {
        Self {
            english: Words { one, other },
            translations: Vec::new(),
        }
    }

    /// The words of [`Sentence::new`] in the language `tag`, such as `de`.
    #[must_use]
    pub fn in_language(self, tag: &'static str, words: &'static str) -> Self {
        self.counted_in(tag, words, words)
    }

    /// The words of [`Sentence::counted`] in the language `tag`.
    #[must_use]
    pub fn counted_in(mut self, tag: &'static str, one: &'static str, other: &'static str) -> Self {
        self.translations.push((tag, Words { one, other }));
        self
    }

    /// The English title for `count`, as a module stores it. A title that is always the
    /// same takes any count.
    #[must_use]
    pub fn write(&self, count: u64) -> String {
        match count {
            1 => self.english.one.to_owned(),
            _ => self.english.other.replace(COUNT, &count.to_string()),
        }
    }

    /// `stored` in the language `tag`, or `None` when this sentence did not write it or
    /// has no words in that language.
    #[must_use]
    pub fn say(&self, stored: &str, tag: &str) -> Option<String> {
        let count = if stored == self.english.one {
            1
        } else if let Some((before, after)) = self.english.other.split_once(COUNT) {
            let digits = stored.strip_prefix(before)?.strip_suffix(after)?;
            digits.parse().ok().filter(|count| *count != 1)?
        } else {
            return None;
        };
        let words = in_language(&self.translations, tag)?;
        Some(match count {
            1 => words.one.to_owned(),
            _ => words.other.replace(COUNT, &grouped(count, tag)),
        })
    }
}

/// The entry for `tag`, or else for its language: `de` serves `de-x-formal`.
fn in_language<'a, T>(entries: &'a [(&'static str, T)], tag: &str) -> Option<&'a T> {
    let language = tag.split('-').next().unwrap_or(tag);
    [tag, language].into_iter().find_map(|wanted| {
        entries
            .iter()
            .find(|(tag, _)| tag.eq_ignore_ascii_case(wanted))
            .map(|(_, entry)| entry)
    })
}

/// `count` with the thousands separator of the language `tag`: a point in German.
fn grouped(count: u64, tag: &str) -> String {
    let digits = count.to_string();
    if !tag.starts_with("de") {
        return digits;
    }
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push('.');
        }
        out.push(digit);
    }
    out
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
    /// `category_title` in other languages; all kinds of one category must agree.
    pub category_names: Vec<(&'static str, &'static str)>,
    /// The titles this kind writes, the current one first.
    pub sentences: Vec<Sentence>,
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
            category_names: Vec::new(),
            sentences: Vec::new(),
        }
    }

    /// Adds the category's name in the language `tag`.
    #[must_use]
    pub fn category_in(mut self, tag: &'static str, name: &'static str) -> Self {
        self.category_names.push((tag, name));
        self
    }

    /// Adds a title that the kind writes, after those it has already.
    #[must_use]
    pub fn sentence(mut self, sentence: Sentence) -> Self {
        self.sentences.push(sentence);
        self
    }

    /// The category's name for a reader of the language `tag`.
    #[must_use]
    pub fn category_title_in(&self, tag: &str) -> &str {
        in_language(&self.category_names, tag).map_or(&self.category_title, |name| name)
    }

    /// `stored` for a reader of the language `tag`: translated when one of the kind's
    /// sentences wrote it, else as it is.
    #[must_use]
    pub fn title_in(&self, stored: String, tag: &str) -> String {
        self.sentences
            .iter()
            .find_map(|sentence| sentence.say(&stored, tag))
            .unwrap_or(stored)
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
                    || first.category_names != kind.category_names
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
    fn a_stored_title_is_said_in_the_readers_language() {
        let kind = NotificationKind::new("photos.album-photos", "albums", "Albums")
            .category_in("de", "Alben")
            .sentence(
                Sentence::counted("1 new photo", "{n} new photos").counted_in(
                    "de",
                    "1 neues Foto",
                    "{n} neue Fotos",
                ),
            )
            .sentence(Sentence::new("Photos arrived").in_language("de", "Fotos sind da"));
        for (stored, tag, said) in [
            ("1 new photo", "de", "1 neues Foto"),
            ("13 new photos", "de-x-formal", "13 neue Fotos"),
            ("1234567 new photos", "de", "1.234.567 neue Fotos"),
            ("13 new photos", "en", "13 new photos"),
            // An older sentence of the kind.
            ("Photos arrived", "de", "Fotos sind da"),
            // Nothing that the kind writes stays as it is.
            ("1 new photos", "de", "1 new photos"),
            ("many new photos", "de", "many new photos"),
            (" new photos", "de", " new photos"),
            ("Something else", "de", "Something else"),
        ] {
            assert_eq!(
                kind.title_in(stored.to_owned(), tag),
                said,
                "{stored} {tag}"
            );
        }
        assert_eq!(kind.category_title_in("de-x-formal"), "Alben");
        assert_eq!(kind.category_title_in("en"), "Albums");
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

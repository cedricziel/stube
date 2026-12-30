//! Object content (files design D15): a module reads the bytes of another module's object
//! by global ID through the core, without calling that module. The owning module
//! contributes a [`ContentSource`] for its object type; readers use
//! [`ModuleCtx::content`](crate::ModuleCtx::content), which needs the `blobs` capability.
//!
//! The core authorizes every read before it calls the source, so a source never checks
//! permissions itself.
//!
//! # WIT
//!
//! `wit/content.wit` maps the [`Content`] service to the host interface `content` and
//! [`ContentSource::open`] to the guest export `open-content`, [`ContentSource::open_for`] to
//! `open-content-for`; [`Content::presence`] is `object-presence` and [`ContentSource::presence`] `source-presence`.

use std::fmt;
use std::ops::Range;

use time::OffsetDateTime;

use crate::BoxFuture;
use crate::authz::is_valid_type_name;
use crate::blobs::{BlobHash, ByteRange, ByteStream};
use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};
use crate::ctx::ModuleCtx;
use crate::ids::{GlobalId, HouseholdId};
use crate::principal::PrincipalKind;
use crate::problem::Problem;
use crate::scope::{Actor, TxScope};

/// What a reader learns about an object's content.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ContentMeta {
    /// The size in bytes.
    pub size: u64,
    /// The media type, if known.
    pub media_type: Option<String>,
    /// A strong validator that changes exactly when the content changes; readers key
    /// derived data on it.
    pub etag: String,
    /// When the content last changed.
    pub modified_at: OffsetDateTime,
    /// The hash of the content, when the source names it; a reader then gets a
    /// [`ContentGrant`].
    pub hash: Option<BlobHash>,
}

impl ContentMeta {
    /// Metadata for content of `size` bytes with the strong validator `etag`.
    #[must_use]
    pub const fn new(
        size: u64,
        media_type: Option<String>,
        etag: String,
        modified_at: OffsetDateTime,
    ) -> Self {
        Self {
            size,
            media_type,
            etag,
            modified_at,
            hash: None,
        }
    }

    /// The same metadata, naming the content's `hash`.
    #[must_use]
    pub const fn with_hash(mut self, hash: BlobHash) -> Self {
        self.hash = Some(hash);
        self
    }
}

/// Proof that the host let `module` read the content `hash` of `object`. It has no public
/// constructor: the host mints it for a [`Content::read`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentGrant {
    household: HouseholdId,
    module: &'static str,
    object: GlobalId,
    hash: BlobHash,
}

impl ContentGrant {
    /// A grant for `module` over `object`'s content `hash` in `household`; only the host
    /// mints these.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub const fn mint(
        household: HouseholdId,
        module: &'static str,
        object: GlobalId,
        hash: BlobHash,
    ) -> Self {
        Self {
            household,
            module,
            object,
            hash,
        }
    }

    /// The household it was read in.
    #[must_use]
    pub const fn household(&self) -> HouseholdId {
        self.household
    }

    /// The module that read it.
    #[must_use]
    pub const fn module(&self) -> &'static str {
        self.module
    }

    /// The object read.
    #[must_use]
    pub const fn object(&self) -> &GlobalId {
        &self.object
    }

    /// The content read.
    #[must_use]
    pub const fn hash(&self) -> &BlobHash {
        &self.hash
    }
}

/// The bytes of a content read: `range` within the content, streamed as `body`.
#[non_exhaustive]
pub struct ContentRead {
    /// The whole content's metadata.
    pub meta: ContentMeta,
    /// The bytes `body` yields, as offsets into the content.
    pub range: Range<u64>,
    /// The bytes.
    pub body: ByteStream,
    /// Set by the host on [`Content::read`] when the source names the content's hash.
    pub grant: Option<ContentGrant>,
}

impl ContentRead {
    /// A read result; `range` lies within the content.
    #[must_use]
    pub fn new(meta: ContentMeta, range: Range<u64>, body: ByteStream) -> Self {
        debug_assert!(range.start <= range.end && range.end <= meta.size);
        Self {
            meta,
            range,
            body,
            grant: None,
        }
    }
}

impl fmt::Debug for ContentRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContentRead")
            .field("meta", &self.meta)
            .field("range", &self.range)
            .finish_non_exhaustive()
    }
}

/// Whether an object still exists, as its owner answers [`Content::presence`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Presence {
    /// The owner cannot tell now. Whoever keeps data about the object keeps it and asks
    /// again later.
    #[default]
    Unknown,
    /// The object exists, also when its content cannot be read at the moment.
    Present,
    /// The object is in the trash, alone or with a container, and can come back.
    Trashed,
    /// The object does not exist and never comes back. Only this answer allows a reader to
    /// delete what it keeps about the object.
    Gone,
}

/// Who a content read is for, as the host tells [`ContentSource::open_for`]. It says how to
/// serve the read, not whether: the host has already authorized it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ContentReader {
    /// A caller with an account who waits for the bytes: a person, or an agent or service
    /// that acts for one.
    Account,
    /// Someone who holds a share link.
    Link,
    /// A job or an event of a module. Nobody waits for it.
    Background,
}

impl ContentReader {
    /// The reader that `actor` is.
    #[must_use]
    pub fn of(actor: &Actor) -> Self {
        match actor {
            Actor::Principal(principal) if principal.kind() == PrincipalKind::Link => Self::Link,
            Actor::Principal(_) => Self::Account,
            Actor::Job(_) | Actor::Event(_) => Self::Background,
        }
    }
}

/// Opens the content of one object type of the contributing module, e.g. `files/file`.
/// Contributed as `Box<dyn ContentSource>`; one source per type across all modules.
pub trait ContentSource: Send + Sync {
    /// The object type, `<module>/<type>`, whose `<module>` is the contributing module.
    fn object_type(&self) -> &'static str;

    /// The bytes of `id` in `range`. Runs in the owning module's context with a scope of
    /// the reader's household; the core has already authorized the read, so this must
    /// not check permissions. A missing object is `not-found`, a range starting beyond
    /// the content `blobs:range-not-satisfiable`.
    fn open<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        id: &'a GlobalId,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>>;

    /// [`open`](Self::open) for `reader`; the host calls this one. A source that serves all
    /// readers alike keeps the default. A source that refuses some readers must refuse a
    /// reader it does not know as well, and `open`, which does not say who reads.
    fn open_for<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        id: &'a GlobalId,
        range: ByteRange,
        _reader: ContentReader,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        self.open(ctx, scope, id, range)
    }

    /// Whether each of `ids` still exists, in their order. Runs like [`open`](Self::open).
    /// Answer [`Presence::Gone`] only from the source's own records, never because
    /// something else is unavailable. A source without an answer keeps the default.
    fn presence<'a>(
        &'a self,
        _ctx: &'a ModuleCtx,
        _scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<Presence>, Problem>> {
        Box::pin(async move { Ok(vec![Presence::Unknown; ids.len()]) })
    }
}

impl Contribution for Box<dyn ContentSource> {
    const KIND: &'static str = "content-source";

    fn key(&self) -> Option<String> {
        Some(self.object_type().to_owned())
    }
}

/// Reads other modules' objects; reached through
/// [`ModuleCtx::content`](crate::ModuleCtx::content) and bound to the calling module.
pub trait Content: Send + Sync {
    /// The bytes of `object` in `range`. A principal scope needs `view` on the object; a
    /// job or event scope needs a subscriber of the calling module for the object type's
    /// events (`forbidden` otherwise). Unknown types, invisible objects and objects of
    /// modules the household turned off are `not-found`.
    fn read<'a>(
        &'a self,
        scope: &'a TxScope,
        object: &'a GlobalId,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>>;

    /// The bytes of `object` for a principal who can `view` `via`, an object of the
    /// calling module that holds a direct relation to `object` (e.g.
    /// `photos/asset#source@files/file`), without `view` on `object` itself. Job and
    /// event scopes get `forbidden`; a missing relation or `view` is `not-found`.
    fn read_for<'a>(
        &'a self,
        scope: &'a TxScope,
        object: &'a GlobalId,
        via: &'a GlobalId,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>>;

    /// Whether each of `objects`, all of one type, still exists, in their order. For a module
    /// that missed the events of another one, because the household had turned it off. Needs
    /// what [`read`](Self::read) needs of a job or event scope; a principal scope gets
    /// `forbidden`. An unknown type or an owner the household turned off answers
    /// [`Presence::Unknown`], never [`Presence::Gone`].
    fn presence<'a>(
        &'a self,
        _scope: &'a TxScope,
        objects: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<Presence>, Problem>> {
        Box::pin(async move { Ok(vec![Presence::Unknown; objects.len()]) })
    }
}

/// Refuses a type outside the contributing module: a module serves only its own objects'
/// content.
pub(crate) struct ContentSourceValidator;

impl ContributionValidator for ContentSourceValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let errors = all
            .get::<Box<dyn ContentSource>>()
            .filter(|(module, source)| !is_own_type(module, source.object_type()))
            .map(|(module, source)| ContributionError {
                modules: vec![module],
                kind: <Box<dyn ContentSource>>::KIND,
                item: source.object_type().to_owned(),
                reason: format!(
                    "the object type must be `{module}/<type>` with `<type>` matching `[a-z][a-z0-9-]*`, at most 32 characters"
                ),
            })
            .collect();
        into_result(errors)
    }
}

pub(crate) fn is_own_type(module: &str, object_type: &str) -> bool {
    object_type
        .split_once('/')
        .is_some_and(|(owner, ty)| owner == module && is_valid_type_name(ty))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contributions::{self, Contributions, Validators};
    use crate::{Manifest, Module, ModuleError, ModulesConfig, Registry};

    struct Source(&'static str);

    impl ContentSource for Source {
        fn object_type(&self) -> &'static str {
            self.0
        }

        fn open<'a>(
            &'a self,
            _: &'a ModuleCtx,
            _: &'a TxScope,
            _: &'a GlobalId,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async { Err(Problem::core(crate::CoreProblem::NotFound)) })
        }
    }

    /// A module contributing one content source per listed type.
    struct Serving(&'static str, &'static [&'static str]);

    impl Module for Serving {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, "0.1.0").contract("^1")
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            for ty in self.1 {
                c.add::<Box<dyn ContentSource>>(Box::new(Source(ty)));
            }
            Ok(())
        }
    }

    fn collect(modules: Vec<Serving>) -> Result<(), Vec<ContributionError>> {
        let mut registry = Registry::default();
        for module in modules {
            registry.register(Box::new(module)).unwrap();
        }
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        contributions::collect(&order, &Validators::new()).map(|_| ())
    }

    const AUTHZ_WIT: &str = include_str!("../wit/authz.wit");
    const CONTENT_WIT: &str = include_str!("../wit/content.wit");
    const MANIFEST_WIT: &str = include_str!("../wit/manifest.wit");

    #[test]
    fn wit_documents_contain_content_interface_at_contract_version() {
        let package = format!("package stube:core@{};", crate::MODULE_CONTRACT_VERSION);
        // One package: every document carries the same version.
        for document in [AUTHZ_WIT, CONTENT_WIT, MANIFEST_WIT] {
            assert!(
                document.lines().any(|line| line == package),
                "not `{package}`"
            );
        }
        for item in [
            "interface content {",
            "read: func(object: string, range: byte-range)",
            "read-for: func(object: string, via: string, range: byte-range)",
            "interface content-source {",
            "open-content: func(object: string, range: byte-range)",
            "record content-source { object-type: string }",
            "body: input-stream",
            "enum content-reader { account, link, background }",
            "open-content-for: func(object: string, range: byte-range, reader: content-reader)",
            "enum presence { unknown, present, trashed, gone }",
            "source-presence: func(objects: list<string>) -> result<list<presence>, problem>",
            "object-presence: func(objects: list<string>) -> result<list<presence>, problem>",
            "record content-declarations { content-reads: list<string> }",
        ] {
            let document = if item.starts_with("record content-declarations") {
                MANIFEST_WIT
            } else {
                CONTENT_WIT
            };
            assert!(document.contains(item), "a WIT document lacks `{item}`");
        }
    }

    #[test]
    fn source_key_is_object_type() {
        let source: Box<dyn ContentSource> = Box::new(Source("files/file"));

        assert_eq!(source.key().as_deref(), Some("files/file"));
        assert_eq!(<Box<dyn ContentSource>>::KIND, "content-source");
        assert!(collect(vec![Serving("files", &["files/file"])]).is_ok());
    }

    #[test]
    fn content_source_for_foreign_prefix_is_rejected() {
        let errors = collect(vec![
            Serving("files", &[]),
            Serving("photos", &["files/file", "photos", "photos/Asset"]),
        ])
        .unwrap_err();

        let items: Vec<_> = errors
            .iter()
            .map(|e| (e.modules.clone(), e.kind, e.item.as_str()))
            .collect();
        assert_eq!(
            items,
            [
                (vec!["photos"], "content-source", "files/file"),
                (vec!["photos"], "content-source", "photos"),
                (vec!["photos"], "content-source", "photos/Asset"),
            ]
        );
        assert!(errors[0].to_string().contains("`photos/<type>`"));
    }

    #[test]
    fn duplicate_content_source_fails_startup_naming_both_modules() {
        // Each module may serve only its own types, so a duplicate across modules also
        // fails the prefix rule; the duplicate error still names both.
        let errors = collect(vec![
            Serving("files", &["files/file"]),
            Serving("photos", &["files/file"]),
        ])
        .unwrap_err();

        let duplicate = errors
            .iter()
            .find(|e| e.reason == "contributed more than once")
            .unwrap();
        assert_eq!(duplicate.modules, ["files", "photos"]);
        assert_eq!(duplicate.item, "files/file");
        assert!(
            duplicate
                .to_string()
                .starts_with("module `files` and `photos`: content-source `files/file`")
        );
    }
}

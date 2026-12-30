//! Search contracts (search-and-activity design D1): the documents a module indexes, the
//! service it reaches through `ctx.search()`, and the `SearchSource` contribution the core
//! derives embeddings and reindexes from.

use std::sync::Arc;

use time::OffsetDateTime;

use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};
use crate::ctx::ModuleCtx;
use crate::ids::{GlobalId, is_valid_segment};
use crate::objects::ObjectSummary;
use crate::principal::Principal;
use crate::problem::Problem;
use crate::scope::{HouseholdTx, TxScope};
use crate::{BoxFuture, Capability};

/// The most title bytes a document may carry.
pub const MAX_TITLE_BYTES: usize = 1024;

/// The most body bytes a document may carry (UTF-8, as stored).
pub const MAX_BODY_BYTES: usize = 256 * 1024;

/// The most facet keys a document may carry.
pub const MAX_FACET_KEYS: usize = 32;

/// The most values one facet key may carry.
pub const MAX_FACET_VALUES: usize = 64;

/// The most bytes one facet value may carry.
pub const MAX_FACET_VALUE_BYTES: usize = 256;

/// The most items one search page may hold.
pub const MAX_LIMIT: u32 = 100;

/// One facet of an index document: a key and its values, e.g. `year` and `2025`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Facet {
    /// `[a-z][a-z0-9_-]*`, at most 64 bytes.
    pub key: String,
    /// The values, at most [`MAX_FACET_VALUES`], each at most
    /// [`MAX_FACET_VALUE_BYTES`] bytes.
    pub values: Vec<String>,
}

impl Facet {
    /// A facet `key` with `values`.
    #[must_use]
    pub fn new(
        key: impl Into<String>,
        values: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            key: key.into(),
            values: values.into_iter().map(Into::into).collect(),
        }
    }
}

/// One embedding vector of a document, in a declared space.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Embedding {
    /// The embedding space's name, e.g. `clip-vit-b32`.
    pub space: String,
    /// The vector; its length is the space's dimension and every component is finite.
    pub vector: Vec<f32>,
}

impl Embedding {
    /// A vector in `space`.
    #[must_use]
    pub fn new(space: impl Into<String>, vector: Vec<f32>) -> Self {
        Self {
            space: space.into(),
            vector,
        }
    }
}

/// An embedding space: a name, its dimension and the cosine distance past which a match
/// is not returned.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct EmbeddingSpace {
    /// The name, e.g. `clip-vit-b32`.
    pub name: String,
    /// The components every vector of this space has.
    pub dimension: u32,
    /// The cosine distance beyond which a vector is not a match.
    pub max_distance: f32,
}

impl EmbeddingSpace {
    /// Space `name` with `dimension` components and `max_distance`.
    #[must_use]
    pub fn new(name: impl Into<String>, dimension: u32, max_distance: f32) -> Self {
        Self {
            name: name.into(),
            dimension,
            max_distance,
        }
    }
}

/// One object as the index stores it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct IndexDocument {
    /// The object, owned by the submitting module and of a type it declares a
    /// [`SearchSource`] for.
    pub id: GlobalId,
    /// The object's revision; a lower revision never replaces a higher one.
    pub revision: i64,
    /// The title, at most [`MAX_TITLE_BYTES`].
    pub title: String,
    /// The text, at most [`MAX_BODY_BYTES`] of UTF-8.
    pub body: String,
    /// The BCP 47 language tag of title and body.
    pub language: Option<String>,
    /// The facets, at most [`MAX_FACET_KEYS`].
    pub facets: Vec<Facet>,
    /// When the object was created.
    pub created_at: OffsetDateTime,
    /// When the object last changed.
    pub updated_at: OffsetDateTime,
    /// The vectors, one per space at most.
    pub embeddings: Vec<Embedding>,
    /// The collection whose viewers find the object, for a source with an audience only.
    /// See [`SearchSource::audience`].
    pub audience: Option<GlobalId>,
}

impl IndexDocument {
    /// A document for `id` at `revision` with `title` and `body`.
    #[must_use]
    pub fn new(
        id: GlobalId,
        revision: i64,
        title: impl Into<String>,
        body: impl Into<String>,
        created_at: OffsetDateTime,
        updated_at: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            revision,
            title: title.into(),
            body: body.into(),
            language: None,
            facets: Vec::new(),
            created_at,
            updated_at,
            embeddings: Vec::new(),
            audience: None,
        }
    }

    /// Names the collection the object is in. An object that changes its collection takes a
    /// higher revision with it.
    #[must_use]
    pub fn audience(mut self, collection: GlobalId) -> Self {
        self.audience = Some(collection);
        self
    }

    /// Sets the language.
    #[must_use]
    pub fn language(mut self, language: Option<impl Into<String>>) -> Self {
        self.language = language.map(Into::into);
        self
    }

    /// Adds a facet.
    #[must_use]
    pub fn facet(mut self, facet: Facet) -> Self {
        self.facets.push(facet);
        self
    }

    /// Adds an embedding.
    #[must_use]
    pub fn embedding(mut self, embedding: Embedding) -> Self {
        self.embeddings.push(embedding);
        self
    }

    /// Checks the document against the contract and the spaces `module` declares.
    ///
    /// # Errors
    ///
    /// [`SearchError::InvalidDocument`] for a global ID of another module, a negative
    /// revision, a title, body, facet or language outside its limits, an undeclared
    /// space, a vector whose length differs from the space's dimension, and a component
    /// that is not finite.
    pub fn validate(&self, module: &str, spaces: &[EmbeddingSpace]) -> Result<(), SearchError> {
        check_owner(module, &self.id)?;
        if self.revision < 0 {
            return Err(SearchError::InvalidDocument(
                "the revision must not be negative".to_owned(),
            ));
        }
        if self.title.len() > MAX_TITLE_BYTES {
            return Err(SearchError::InvalidDocument(format!(
                "the title exceeds {MAX_TITLE_BYTES} bytes"
            )));
        }
        if self.body.len() > MAX_BODY_BYTES {
            return Err(SearchError::InvalidDocument(format!(
                "the body exceeds {MAX_BODY_BYTES} bytes"
            )));
        }
        if let Some(language) = &self.language
            && !is_bcp47(language)
        {
            return Err(SearchError::InvalidDocument(format!(
                "`{language}` is not a BCP 47 language tag"
            )));
        }
        if self.facets.len() > MAX_FACET_KEYS {
            return Err(SearchError::InvalidDocument(format!(
                "a document carries at most {MAX_FACET_KEYS} facets"
            )));
        }
        for facet in &self.facets {
            if !is_facet_key(&facet.key) {
                return Err(SearchError::InvalidDocument(format!(
                    "facet key `{}` must match `[a-z][a-z0-9_-]*`",
                    facet.key
                )));
            }
            if facet.values.len() > MAX_FACET_VALUES {
                return Err(SearchError::InvalidDocument(format!(
                    "facet `{}` carries at most {MAX_FACET_VALUES} values",
                    facet.key
                )));
            }
            if let Some(value) = facet
                .values
                .iter()
                .find(|value| value.len() > MAX_FACET_VALUE_BYTES)
            {
                return Err(SearchError::InvalidDocument(format!(
                    "facet `{}` value exceeds {MAX_FACET_VALUE_BYTES} bytes: {value}",
                    facet.key
                )));
            }
        }
        for embedding in &self.embeddings {
            let Some(space) = spaces.iter().find(|space| space.name == embedding.space) else {
                return Err(SearchError::InvalidDocument(format!(
                    "the embedding space `{}` is not declared",
                    embedding.space
                )));
            };
            if embedding.vector.len() != usize::try_from(space.dimension).unwrap_or(usize::MAX) {
                return Err(SearchError::InvalidDocument(format!(
                    "space `{}` takes {} components, the vector has {}",
                    space.name,
                    space.dimension,
                    embedding.vector.len()
                )));
            }
            if let Some(not_finite) = embedding.vector.iter().find(|c| !c.is_finite()) {
                return Err(SearchError::InvalidDocument(format!(
                    "space `{}` vector holds a non-finite component: {not_finite}",
                    space.name
                )));
            }
        }
        Ok(())
    }

    /// Checks the collection against the types that the document's source names in
    /// [`SearchSource::audience`]. `false` for a type that the source does not name: the
    /// object is then found by nobody, and saving it must not fail.
    ///
    /// # Errors
    ///
    /// [`SearchError::InvalidDocument`] when the source names types and the document no
    /// collection, or the reverse, and for a collection of another module.
    pub fn check_audience(&self, types: &[String]) -> Result<bool, SearchError> {
        match &self.audience {
            None if types.is_empty() => Ok(true),
            None => Err(SearchError::InvalidDocument(
                "the source has an audience, and the document names no collection".to_owned(),
            )),
            Some(_) if types.is_empty() => Err(SearchError::InvalidDocument(
                "the document names a collection, and its source has no audience".to_owned(),
            )),
            Some(collection) => {
                check_owner(self.id.module(), collection)?;
                let kind = format!("{}/{}", collection.module(), collection.type_name());
                Ok(types.contains(&kind))
            }
        }
    }
}

/// Refuses a global ID that belongs to another module than the caller (D1).
///
/// # Errors
///
/// [`SearchError::InvalidDocument`] when `id`'s module is not `module`.
pub fn check_owner(module: &str, id: &GlobalId) -> Result<(), SearchError> {
    if id.module() == module {
        Ok(())
    } else {
        Err(SearchError::InvalidDocument(format!(
            "`{id}` belongs to module `{}`, not `{module}`",
            id.module()
        )))
    }
}

/// A facet key: `[a-z][a-z0-9_-]*`, at most 64 bytes.
fn is_facet_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    key.len() <= 64
        && first.is_ascii_lowercase()
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// A language tag close to BCP 47's syntax: subtags of letters and digits, `-` separated.
fn is_bcp47(language: &str) -> bool {
    !language.is_empty()
        && language.len() <= 35
        && language.split('-').all(|subtag| {
            !subtag.is_empty()
                && subtag.len() <= 8
                && subtag.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

/// The order a query asks its results in, and which index it consults.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SearchMode {
    /// Full text only.
    Lexical,
    /// Embeddings only.
    Semantic,
    /// Both, fused (the server's default when an embedding provider exists).
    #[default]
    Hybrid,
}

/// One facet filter: values of `key` are OR-ed, keys are AND-ed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FacetFilter {
    /// The facet key.
    pub key: String,
    /// The values, any of which matches.
    pub values: Vec<String>,
}

impl FacetFilter {
    /// A filter on `key` accepting any of `values`.
    #[must_use]
    pub fn new(
        key: impl Into<String>,
        values: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            key: key.into(),
            values: values.into_iter().map(Into::into).collect(),
        }
    }
}

/// A search request, as REST and MCP pass it to the service.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct SearchQuery {
    /// The search text; empty lists matching documents newest first.
    pub text: String,
    /// Types to search, as `<module>/<type>`; empty searches every declared type.
    pub types: Vec<String>,
    /// Facet filters; empty applies none.
    pub facet_filters: Vec<FacetFilter>,
    /// Facet keys to count; empty counts none.
    pub facets: Vec<String>,
    /// The mode; `None` uses the server's default.
    pub mode: Option<SearchMode>,
    /// The embedding space, for semantic and hybrid queries.
    pub space: Option<String>,
    /// Only documents updated after this.
    pub updated_after: Option<OffsetDateTime>,
    /// Only documents updated before this.
    pub updated_before: Option<OffsetDateTime>,
    /// The page size; `None` uses the server's default of 20.
    pub limit: Option<u32>,
    /// The sealed cursor of the previous page.
    pub cursor: Option<String>,
}

impl SearchQuery {
    /// A query for `text`.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// The page size, with the contract's default and ceiling.
    #[must_use]
    pub fn page_size(&self) -> u32 {
        self.limit.unwrap_or(20).clamp(1, MAX_LIMIT)
    }
}

/// One hit: the object, its snippet and the rank score.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SearchHit {
    /// The object; the caller resolves it to a summary.
    pub id: GlobalId,
    /// The highlighted fragment of the body or title, untrusted text.
    pub snippet: String,
    /// The fused rank score; `0.0` for browse queries.
    pub score: f32,
    /// When the object last changed.
    pub updated_at: OffsetDateTime,
}

impl SearchHit {
    /// A hit for `id`.
    #[must_use]
    pub fn new(
        id: GlobalId,
        snippet: impl Into<String>,
        score: f32,
        updated_at: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            snippet: snippet.into(),
            score,
            updated_at,
        }
    }
}

/// One facet value and how many visible documents carry it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FacetCount {
    /// The value.
    pub value: String,
    /// The visible documents carrying it.
    pub count: u64,
}

impl FacetCount {
    /// A count for `value`.
    #[must_use]
    pub const fn new(value: String, count: u64) -> Self {
        Self { value, count }
    }
}

/// The counted values of one facet key.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FacetValues {
    /// The facet key.
    pub key: String,
    /// Up to 20 values, most frequent first.
    pub values: Vec<FacetCount>,
}

impl FacetValues {
    /// Counts for `key`.
    #[must_use]
    pub fn new(key: impl Into<String>, values: Vec<FacetCount>) -> Self {
        Self {
            key: key.into(),
            values,
        }
    }
}

/// One page of search results.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SearchPage {
    /// The visible hits, in rank order.
    pub items: Vec<SearchHit>,
    /// The cursor of the next page; `None` after the last one.
    pub next_cursor: Option<String>,
    /// The requested facet counts over visible documents.
    pub facets: Vec<FacetValues>,
    /// Whether the counts cover every visible document or only the scanned candidates.
    pub facets_exact: bool,
    /// Whether the search compared vectors; `false` when it used words only, also because
    /// the query embedder failed.
    pub semantic: bool,
}

impl SearchPage {
    /// A page of a search by words.
    #[must_use]
    pub fn new(
        items: Vec<SearchHit>,
        next_cursor: Option<String>,
        facets: Vec<FacetValues>,
        facets_exact: bool,
    ) -> Self {
        Self {
            items,
            next_cursor,
            facets,
            facets_exact,
            semantic: false,
        }
    }

    /// Says whether the search compared vectors.
    #[must_use]
    pub const fn semantic(mut self, semantic: bool) -> Self {
        self.semantic = semantic;
        self
    }
}

/// Why a search submission or query failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SearchError {
    /// The manifest does not declare the `search` capability.
    #[error("the module does not declare the search capability")]
    Capability,
    /// The document or id breaks the contract.
    #[error("invalid search document: {0}")]
    InvalidDocument(String),
    /// The embedding space is not declared.
    #[error("unknown embedding space: {0}")]
    UnknownSpace(String),
    /// The index could not be written or read.
    #[error("search storage failed: {0}")]
    Storage(String),
}

/// The search service of the core, as a module reaches it through `ctx.search()`.
pub trait Search: Send + Sync {
    /// Queues `doc` in the caller's transaction; the indexing job applies it.
    ///
    /// # Errors
    ///
    /// [`SearchError::InvalidDocument`] for a document outside the contract,
    /// [`SearchError::UnknownSpace`] for an undeclared space and
    /// [`SearchError::Storage`] when the queue cannot be written.
    fn index<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        doc: IndexDocument,
    ) -> BoxFuture<'a, Result<(), SearchError>>;

    /// Queues `doc` like [`Search::index`], and also replaces a document of the same revision.
    /// Use it when something that is not part of the object, such as a text or a vector made
    /// from it later, changed what finds it. An older revision than the indexed one is
    /// ignored, and a removed document does not come back.
    ///
    /// # Errors
    ///
    /// As [`Search::index`]; [`SearchError::Storage`] too when the service cannot do this.
    fn refresh<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        doc: IndexDocument,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        let _ = (tx, doc);
        let error = "this search service does not refresh documents";
        Box::pin(async move { Err(SearchError::Storage(error.to_owned())) })
    }

    /// Queues the removal of `id` at `revision`; later submissions at or below it stay
    /// out for the configured tombstone window. For a source with an audience the document
    /// is gone when the caller's transaction ends.
    ///
    /// # Errors
    ///
    /// As [`Search::index`].
    fn remove<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        id: &'a GlobalId,
        revision: i64,
    ) -> BoxFuture<'a, Result<(), SearchError>>;

    /// Removes every document of `collection`, with its vectors and waiting entries, when the
    /// caller's transaction ends. Documents that name it later are skipped until
    /// [`Search::restore_audience`]. Call it when a collection is deleted, also when it can
    /// still come back.
    ///
    /// # Errors
    ///
    /// As [`Search::index`]; [`SearchError::Storage`] too when the service has no audiences.
    fn remove_audience<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        collection: &'a GlobalId,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        let _ = (tx, collection);
        Box::pin(async { Err(no_audiences()) })
    }

    /// Lets documents of `collection` in again. The caller then indexes its items, at the
    /// revision they have.
    ///
    /// # Errors
    ///
    /// As [`Search::remove_audience`].
    fn restore_audience<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        collection: &'a GlobalId,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        let _ = (tx, collection);
        Box::pin(async { Err(no_audiences()) })
    }

    /// Runs `q` for `p`, returning only objects the caller may view.
    ///
    /// # Errors
    ///
    /// The problem of an unusable cursor, an unavailable mode or a missing household.
    fn query<'a>(
        &'a self,
        p: &'a Principal,
        q: SearchQuery,
    ) -> BoxFuture<'a, Result<SearchPage, Problem>>;
}

fn no_audiences() -> SearchError {
    SearchError::Storage("this search service does not support audiences".to_owned())
}

/// [`Search`] bound to the module that asked for it: it refuses documents and ids of
/// another module before the service sees them, so ownership is checked once, in the
/// core, for every module (D1).
pub struct ModuleSearch {
    module: &'static str,
    search: Arc<dyn Search>,
}

impl ModuleSearch {
    /// The search service as `module` sees it.
    #[must_use]
    pub fn new(module: &'static str, search: Arc<dyn Search>) -> Self {
        Self { module, search }
    }
}

impl std::fmt::Debug for ModuleSearch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModuleSearch")
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

impl Search for ModuleSearch {
    fn index<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        doc: IndexDocument,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        match check_owner(self.module, &doc.id) {
            Ok(()) => self.search.index(tx, doc),
            Err(error) => Box::pin(async { Err(error) }),
        }
    }

    fn refresh<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        doc: IndexDocument,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        match check_owner(self.module, &doc.id) {
            Ok(()) => self.search.refresh(tx, doc),
            Err(error) => Box::pin(async { Err(error) }),
        }
    }

    fn remove<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        id: &'a GlobalId,
        revision: i64,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        match check_owner(self.module, id) {
            Ok(()) => self.search.remove(tx, id, revision),
            Err(error) => Box::pin(async { Err(error) }),
        }
    }

    fn remove_audience<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        collection: &'a GlobalId,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        match check_owner(self.module, collection) {
            Ok(()) => self.search.remove_audience(tx, collection),
            Err(error) => Box::pin(async { Err(error) }),
        }
    }

    fn restore_audience<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        collection: &'a GlobalId,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        match check_owner(self.module, collection) {
            Ok(()) => self.search.restore_audience(tx, collection),
            Err(error) => Box::pin(async { Err(error) }),
        }
    }

    fn query<'a>(
        &'a self,
        p: &'a Principal,
        q: SearchQuery,
    ) -> BoxFuture<'a, Result<SearchPage, Problem>> {
        self.search.query(p, q)
    }
}

/// Pages every current document of one type for a reindex run.
pub trait DocumentSource: Send + Sync {
    /// Up to the source's batch of documents of the transaction's household in a stable
    /// order, starting after `cursor`.
    ///
    /// # Errors
    ///
    /// The problem of a failed read; the reindex job records it and retries.
    fn page<'a>(
        &'a self,
        scope: &'a TxScope,
        cursor: Option<String>,
    ) -> BoxFuture<'a, Result<DocumentPage, Problem>>;
}

/// One page of a [`DocumentSource`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct DocumentPage {
    /// The documents, in the source's stable order.
    pub documents: Vec<IndexDocument>,
    /// The cursor for the next page; `None` after the last one.
    pub next_cursor: Option<String>,
}

impl DocumentPage {
    /// A page.
    #[must_use]
    pub fn new(documents: Vec<IndexDocument>, next_cursor: Option<String>) -> Self {
        Self {
            documents,
            next_cursor,
        }
    }
}

/// Turns the hits of one source's type into summaries, for search rendering only.
///
/// Unlike an [`crate::ObjectResolver`], it enables nothing else: `objects/resolve`, shares,
/// share links and activity never call it. The core has already checked the source's
/// permission for every id and the provider sees the caller through `scope`, so it may
/// omit an object the caller must not see even though it is indexed.
pub trait SearchSummaries: Send + Sync {
    /// The object type, `<module>/<type>`, the provider serves: its source's own type.
    fn object_type(&self) -> &'static str;

    /// Summaries of `ids`, in any order and only for the ids given; an omitted id drops
    /// that hit. When the whole call answers `not-found`, the core retries the ids one
    /// at a time, as for a resolver.
    fn summaries<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>>;
}

/// A type a module indexes: the authz object type, the permission a caller needs, the
/// embedding spaces its documents use, and the source a reindex pages it through.
#[derive(Clone)]
#[non_exhaustive]
pub struct SearchSource {
    /// The `<module>/<type>` of the objects, equal to their authz object type.
    pub type_name: String,
    /// The permission a caller needs to see a hit; `view` unless narrowed.
    pub permission: String,
    /// The embedding spaces the type's documents use.
    pub spaces: Vec<EmbeddingSpace>,
    /// Pages every current document for a reindex.
    pub documents: Arc<dyn DocumentSource>,
    /// Renders this type's hits when present, in search only (see [`SearchSummaries`]).
    pub summaries: Option<Arc<dyn SearchSummaries>>,
    /// Which words the type's documents carry, `1` unless raised. See
    /// [`SearchSource::version`].
    pub version: u32,
    /// The collection types that decide who finds a document; empty when each object has an
    /// access rule of its own. See [`SearchSource::audience`].
    pub audience: Vec<String>,
}

impl SearchSource {
    /// A source for `type_name` paging through `documents`, with permission `view` and
    /// no embedding spaces.
    #[must_use]
    pub fn new(type_name: impl Into<String>, documents: Arc<dyn DocumentSource>) -> Self {
        Self {
            type_name: type_name.into(),
            permission: "view".to_owned(),
            spaces: Vec::new(),
            documents,
            summaries: None,
            version: 1,
            audience: Vec::new(),
        }
    }

    /// Lets collections decide who finds the type's documents, for objects without an access
    /// rule of their own, such as the events of a calendar (module contract 1.28). `types`
    /// are authz object types of this module. Every document then names its collection with
    /// [`IndexDocument::audience`], and only a caller who holds the source's permission on
    /// that collection finds it. The core applies this before it ranks, counts or cuts a page.
    ///
    /// The core checks no single object of such a type, so the source needs
    /// [`SearchSource::summaries`], which read each hit again with the caller's access.
    ///
    /// A document in a collection of a type that is not named here is skipped without an
    /// error. Name the type and raise [`SearchSource::version`] to have it indexed.
    #[must_use]
    pub fn audience(mut self, types: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.audience = types.into_iter().map(Into::into).collect();
        self
    }

    /// Narrows the permission a caller needs below `view`.
    #[must_use]
    pub fn permission(mut self, permission: impl Into<String>) -> Self {
        self.permission = permission.into();
        self
    }

    /// Declares an embedding space the type's documents use.
    #[must_use]
    pub fn space(mut self, space: EmbeddingSpace) -> Self {
        self.spaces.push(space);
        self
    }

    /// Declares the version of the type's documents. Raise it (it starts at `1`) when an
    /// upgrade changes what a document holds, such as new words in its body: the core then
    /// rebuilds the type's documents in every household that already has some, once and
    /// without anyone starting a reindex, while search keeps answering from the old
    /// documents. A household without documents of the type, or created later, gets no run.
    /// Never lower it.
    ///
    /// A type that an upgrade adds to a module that has households already needs care: the
    /// core indexes it for a household whose source pages objects and has no document yet,
    /// but a household that has even one document by then (a member created or edited an
    /// object before the job's first run, within five minutes) and no record counts as
    /// holding version `1` and is rebuilt only when the type declares more. Declare `2` for
    /// such a type from the start; a household without objects is then only recorded.
    #[must_use]
    pub const fn version(mut self, version: u32) -> Self {
        self.version = version;
        self
    }

    /// Renders the type's search hits through `summaries`, which serve no other surface.
    #[must_use]
    pub fn summaries(mut self, summaries: Arc<dyn SearchSummaries>) -> Self {
        self.summaries = Some(summaries);
        self
    }
}

impl std::fmt::Debug for SearchSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchSource")
            .field("type_name", &self.type_name)
            .field("permission", &self.permission)
            .field("spaces", &self.spaces)
            .field("version", &self.version)
            .field("audience", &self.audience)
            .field("summaries", &self.summaries.is_some())
            .finish_non_exhaustive()
    }
}

impl Contribution for SearchSource {
    const KIND: &'static str = "search-source";

    fn key(&self) -> Option<String> {
        Some(self.type_name.clone())
    }

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Search)
    }
}

/// Refuses a source outside the contributing module's own `<module>/<type>` types: a
/// module indexes, and therefore searches, only its own objects.
pub(crate) struct SearchSourceValidator;

impl ContributionValidator for SearchSourceValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        for (module, source) in all.get::<SearchSource>() {
            if !is_own_type(module, &source.type_name) {
                errors.push(ContributionError {
                    modules: vec![module],
                    kind: SearchSource::KIND,
                    item: source.type_name.clone(),
                    reason: format!(
                        "the type must be `{module}/<type>` with a segment matching `[a-z][a-z0-9-]*`"
                    ),
                });
            } else if source.version == 0 {
                errors.push(ContributionError {
                    modules: vec![module],
                    kind: SearchSource::KIND,
                    item: source.type_name.clone(),
                    reason: "its document version starts at 1".to_owned(),
                });
            } else if let Some(foreign) = source
                .audience
                .iter()
                .find(|collection| !is_own_type(module, collection))
            {
                errors.push(ContributionError {
                    modules: vec![module],
                    kind: SearchSource::KIND,
                    item: source.type_name.clone(),
                    reason: format!("its audience `{foreign}` must be a type of `{module}`"),
                });
            } else if !source.audience.is_empty() && source.summaries.is_none() {
                errors.push(ContributionError {
                    modules: vec![module],
                    kind: SearchSource::KIND,
                    item: source.type_name.clone(),
                    reason: "with an audience it needs summaries, which read each hit with the \
                             caller's access"
                        .to_owned(),
                });
            } else if let Some(summaries) = &source.summaries
                && summaries.object_type() != source.type_name
            {
                errors.push(ContributionError {
                    modules: vec![module],
                    kind: SearchSource::KIND,
                    item: source.type_name.clone(),
                    reason: format!(
                        "its summaries serve `{}`, but they may serve only the source's own type",
                        summaries.object_type()
                    ),
                });
            }
        }
        into_result(errors)
    }
}

fn is_own_type(module: &str, type_name: &str) -> bool {
    type_name
        .strip_prefix(module)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(is_valid_segment)
}

/// An embedding provider for queries, e.g. the ML worker adapter (a contribution type).
pub trait QueryEmbedder: Send + Sync {
    /// The space it embeds into.
    fn space(&self) -> EmbeddingSpace;

    /// Embeds the search `text` into [`QueryEmbedder::space`].
    ///
    /// # Errors
    ///
    /// [`SearchError::Storage`] when the provider fails.
    fn embed_query<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<Vec<f32>, SearchError>>;
}

impl Contribution for Box<dyn QueryEmbedder> {
    const KIND: &'static str = "query-embedder";

    fn key(&self) -> Option<String> {
        Some(self.space().name)
    }

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Search)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    /// A timestamp for the fixtures.
    fn at(unix: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(unix).unwrap()
    }

    /// A document of module `module`.
    fn doc(module: &str) -> IndexDocument {
        let id = GlobalId::from_parts(module, "thing", Uuid::now_v7()).unwrap();
        IndexDocument::new(id, 1, "Title", "Body", at(1_700_000_000), at(1_700_000_100))
    }

    fn spaces() -> Vec<EmbeddingSpace> {
        vec![EmbeddingSpace::new("clip-vit-b32", 4, 0.3)]
    }

    #[test]
    fn rejects_foreign_global_id() {
        let document = doc("files");
        let error = document.validate("photos", &spaces()).unwrap_err();
        assert!(matches!(error, SearchError::InvalidDocument(_)));
        assert!(document.validate("files", &spaces()).is_ok());
    }

    #[test]
    fn rejects_body_over_256_kib() {
        let mut document = doc("files");
        document.body = "a".repeat(MAX_BODY_BYTES + 1);
        let error = document.validate("files", &spaces()).unwrap_err();
        assert!(matches!(error, SearchError::InvalidDocument(_)));
        document.body = "a".repeat(MAX_BODY_BYTES);
        assert!(document.validate("files", &spaces()).is_ok());
    }

    #[test]
    fn rejects_negative_revision() {
        let mut document = doc("files");
        document.revision = -1;
        let error = document.validate("files", &spaces()).unwrap_err();
        assert!(matches!(error, SearchError::InvalidDocument(_)));
    }

    #[test]
    fn rejects_dimension_mismatch() {
        let document = doc("files").embedding(Embedding::new("clip-vit-b32", vec![0.0; 3]));
        let error = document.validate("files", &spaces()).unwrap_err();
        assert!(matches!(error, SearchError::InvalidDocument(_)));
        let document = doc("files").embedding(Embedding::new("clip-vit-b32", vec![0.0; 4]));
        assert!(document.validate("files", &spaces()).is_ok());
    }

    #[test]
    fn rejects_non_finite_vector() {
        let document = doc("files").embedding(Embedding::new(
            "clip-vit-b32",
            vec![0.0, f32::NAN, 0.0, 0.0],
        ));
        let error = document.validate("files", &spaces()).unwrap_err();
        assert!(matches!(error, SearchError::InvalidDocument(_)));
    }

    #[test]
    fn rejects_undeclared_space() {
        let document = doc("files").embedding(Embedding::new("other-space", vec![0.0; 4]));
        let error = document.validate("files", &spaces()).unwrap_err();
        assert!(matches!(error, SearchError::InvalidDocument(_)));
    }

    #[test]
    fn rejects_facet_key_outside_the_grammar() {
        let document = doc("files").facet(Facet::new("Year", ["2025"]));
        let error = document.validate("files", &spaces()).unwrap_err();
        assert!(matches!(error, SearchError::InvalidDocument(_)));
    }

    #[test]
    fn search_rejects_document_of_other_module() {
        let files = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let error = check_owner("photos", &files).unwrap_err();
        assert!(matches!(error, SearchError::InvalidDocument(_)));
        assert!(check_owner("files", &files).is_ok());
    }

    #[test]
    fn page_size_defaults_to_twenty_and_caps_at_one_hundred() {
        assert_eq!(SearchQuery::new("x").page_size(), 20);
        assert_eq!(
            SearchQuery {
                limit: Some(500),
                ..SearchQuery::new("x")
            }
            .page_size(),
            MAX_LIMIT
        );
        assert_eq!(
            SearchQuery {
                limit: Some(0),
                ..SearchQuery::new("x")
            }
            .page_size(),
            1
        );
    }

    #[test]
    fn own_types_pass_the_source_grammar() {
        assert!(is_own_type("files", "files/file"));
        assert!(!is_own_type("files", "photos/photo"));
        assert!(!is_own_type("files", "files/"));
        assert!(!is_own_type("files", "files"));
    }

    struct NoDocuments;

    impl DocumentSource for NoDocuments {
        fn page<'a>(
            &'a self,
            _: &'a TxScope,
            _: Option<String>,
        ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
            Box::pin(async { Ok(DocumentPage::new(Vec::new(), None)) })
        }
    }

    /// A summary provider that claims to serve `0`.
    struct Summaries(&'static str);

    impl SearchSummaries for Summaries {
        fn object_type(&self) -> &'static str {
            self.0
        }

        fn summaries<'a>(
            &'a self,
            _: &'a ModuleCtx,
            _: &'a TxScope,
            _: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    /// A module `photos` whose `photos/asset` source carries summaries serving the type it is given.
    struct Summarizing(&'static str);

    impl crate::Module for Summarizing {
        fn manifest(&self) -> crate::Manifest {
            crate::Manifest::new("photos", "0.1.0").contract("^1")
        }

        fn contribute(&self, c: &mut crate::Contributions) -> Result<(), crate::ModuleError> {
            c.add(
                SearchSource::new("photos/asset", Arc::new(NoDocuments))
                    .summaries(Arc::new(Summaries(self.0))),
            );
            Ok(())
        }
    }

    fn collect(module: Summarizing) -> Result<(), Vec<ContributionError>> {
        let mut registry = crate::Registry::default();
        registry.register(Box::new(module)).unwrap();
        let order = registry.resolve(&crate::ModulesConfig::default()).unwrap();
        crate::contributions::collect(&order, &crate::contributions::Validators::new()).map(|_| ())
    }

    #[test]
    fn source_carries_optional_summaries() {
        let plain = SearchSource::new("photos/asset", Arc::new(NoDocuments));
        assert!(plain.summaries.is_none());
        assert!(!format!("{plain:?}").contains("summaries: true"));

        let with = plain.summaries(Arc::new(Summaries("photos/asset")));
        let summaries = with.summaries.as_ref().expect("summaries are carried");
        assert_eq!(summaries.object_type(), "photos/asset");
        assert!(format!("{with:?}").contains("summaries: true"));
        assert!(with.clone().summaries.is_some());
        assert!(collect(Summarizing("photos/asset")).is_ok());
    }

    #[test]
    fn a_source_declares_its_document_version() {
        let plain = SearchSource::new("photos/asset", Arc::new(NoDocuments));
        assert_eq!(plain.version, 1);
        assert_eq!(plain.version(3).version, 3);
    }

    fn shelf(module: &str) -> GlobalId {
        GlobalId::from_parts(module, "shelf", Uuid::now_v7()).unwrap()
    }

    #[test]
    fn a_source_with_an_audience_refuses_a_document_without_one() {
        let types = ["books/shelf".to_owned()];
        let placed = doc("books").audience(shelf("books"));

        assert_eq!(placed.check_audience(&types), Ok(true));
        assert!(doc("books").check_audience(&types).is_err());
        assert!(placed.check_audience(&[]).is_err());
        assert_eq!(doc("books").check_audience(&[]), Ok(true));
        // A type the source does not name is no mistake of the person who saves.
        assert_eq!(placed.check_audience(&["books/box".to_owned()]), Ok(false));
    }

    #[test]
    fn an_audience_of_another_module_is_refused() {
        struct Shelved(&'static str, bool);
        impl crate::Module for Shelved {
            fn manifest(&self) -> crate::Manifest {
                crate::Manifest::new("photos", "0.1.0").contract("^1")
            }
            fn contribute(&self, c: &mut crate::Contributions) -> Result<(), crate::ModuleError> {
                let source =
                    SearchSource::new("photos/asset", Arc::new(NoDocuments)).audience([self.0]);
                c.add(if self.1 {
                    source.summaries(Arc::new(Summaries("photos/asset")))
                } else {
                    source
                });
                Ok(())
            }
        }
        let collect = |module: Shelved| {
            let mut registry = crate::Registry::default();
            registry.register(Box::new(module)).unwrap();
            let order = registry.resolve(&crate::ModulesConfig::default()).unwrap();
            crate::contributions::collect(&order, &crate::contributions::Validators::new())
                .map(|_| ())
        };

        assert!(collect(Shelved("photos/shelf", true)).is_ok());
        let foreign = collect(Shelved("files/folder", true)).unwrap_err();
        assert!(foreign[0].reason.contains("`files/folder`"), "{foreign:?}");
        let unread = collect(Shelved("photos/shelf", false)).unwrap_err();
        assert!(unread[0].reason.contains("summaries"), "{unread:?}");

        let document = doc("books").audience(shelf("files"));
        assert!(
            document
                .check_audience(&["files/shelf".to_owned()])
                .is_err()
        );
    }

    #[test]
    fn the_wit_document_names_the_audience() {
        let wit = include_str!("../wit/search.wit");
        let package = format!("package stube:core@{};", crate::MODULE_CONTRACT_VERSION);
        assert!(wit.lines().any(|line| line == package), "not `{package}`");
        assert!(wit.contains("audience: list<string>,"));
        assert!(wit.contains("audience: option<string>,"));
        assert!(wit.contains("remove-audience: func(collection: string)"));
        assert!(wit.contains("restore-audience: func(collection: string)"));
    }

    #[test]
    fn a_document_version_of_zero_is_refused() {
        struct Zero;
        impl crate::Module for Zero {
            fn manifest(&self) -> crate::Manifest {
                crate::Manifest::new("photos", "0.1.0").contract("^1")
            }
            fn contribute(&self, c: &mut crate::Contributions) -> Result<(), crate::ModuleError> {
                c.add(SearchSource::new("photos/asset", Arc::new(NoDocuments)).version(0));
                Ok(())
            }
        }
        let mut registry = crate::Registry::default();
        registry.register(Box::new(Zero)).unwrap();
        let order = registry.resolve(&crate::ModulesConfig::default()).unwrap();

        let errors =
            crate::contributions::collect(&order, &crate::contributions::Validators::new())
                .map(|_| ())
                .unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].reason.contains("starts at 1"), "{errors:?}");
    }

    #[test]
    fn summaries_validator_refuses_foreign_type() {
        let errors = collect(Summarizing("files/file")).unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].kind, "search-source");
        assert_eq!(errors[0].item, "photos/asset");
        assert!(errors[0].reason.contains("`files/file`"), "{errors:?}");
    }
}

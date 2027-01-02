//! Index submission and the drain that applies it (search-and-activity D3).
//!
//! `Search::index` and `Search::remove` only queue: they validate the document, take the
//! shared advisory lock, merge the row into `core.search_pending` and enqueue the
//! `core.search-index` job in the caller's transaction. The drain applies the queue in
//! batches, each in its own household transaction and each row in its own savepoint.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use prometheus_client::metrics::counter::Counter;
use stube_db::{Db, ModuleTxSource};
use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::activity::{Activity, FeedPage, FeedQuery};
use stube_sdk::contributions::AllContributions;
use stube_sdk::events::Events;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, Jobs};
use stube_sdk::search::{
    DocumentSource, EmbeddingSpace, IndexDocument, QueryEmbedder, Search, SearchError, SearchHit,
    SearchMode, SearchPage, SearchQuery, SearchSource, SearchSummaries,
};
use stube_sdk::{
    BoxFuture, CORE_ID, CoreProblem, Cursors, GlobalId, HouseholdId, ModuleCtx, ObjectResolver,
    ObjectSummary, Principal, Problem, SharedMetrics, TxScope, TxSource,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::SearchConfig;
use crate::audience::Audiences;
use crate::document::StoredDocument;
use crate::language;
use crate::query::{Candidate, Filters};

/// The version of the way documents are indexed, stored in `core.search_documents.fold`.
///
/// Rows of a lower version are rewritten by the refold job, which also starts a reindex
/// of the household; a row written without this value looks old to it. Anything that
/// inserts documents, a test fixture included, writes this value and a vector from
/// `core.search_tsv3`, so no background run touches the row.
pub const INDEX_FOLD: i16 = 3;

/// The job kind that drains the queue.
pub const SEARCH_INDEX_JOB: &str = "core.search-index";
/// Its queue. Nothing else runs there, so that a long queue of documents keeps no place
/// from other jobs.
pub(crate) const QUEUE: &str = "search";

/// The recurring job kind that expires tombstones.
pub const SEARCH_PURGE_JOB: &str = "core.search-purge";

/// The most rows one drain transaction claims.
const BATCH: i64 = 200;
/// How many batches a drain applies before it gives its place in the queue back: some
/// seconds of work.
const BATCHES_PER_TURN: usize = 5;

/// How long a search waits for its text to become a vector.
const EMBEDDING_BUDGET: Duration = Duration::from_secs(2);

/// The most ranked items one query shows over all its pages, and the depth whose lists
/// feed the facet counts.
const RANKED_SHOWN_CAP: usize = 200;

/// The body length the drain retries with when PostgreSQL refuses the whole text as a
/// `tsvector` (1 MiB).
pub(crate) const TRUNCATED_BODY: usize = 64 * 1024;

/// The handle the drain job and the core's services share; it is filled once the core
/// started, like the other core handles.
#[derive(Debug, Clone, Default)]
pub struct ApiHandle(Arc<OnceLock<Arc<SearchService>>>);

impl ApiHandle {
    /// Fills the handle; later calls change nothing.
    pub fn set(&self, api: Arc<SearchService>) {
        let _ = self.0.set(api);
    }

    pub(crate) fn get(&self) -> Option<Arc<SearchService>> {
        self.0.get().cloned()
    }

    /// Runs one household query through the core search service.
    ///
    /// # Errors
    ///
    /// `not-ready` before the service starts, or the query's authorization, cursor,
    /// semantic-availability or database problem.
    pub async fn query(
        &self,
        principal: &Principal,
        query: SearchQuery,
    ) -> Result<SearchPage, Problem> {
        let service = self
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        service.execute_query(principal, query).await
    }

    /// Whether search renders hits of `id`'s type through its source's summaries.
    #[must_use]
    pub fn renders_through_summaries(&self, id: &GlobalId) -> bool {
        self.get()
            .and_then(|service| service.query_runtime.get().cloned())
            .is_some_and(|runtime| {
                search_summaries_of(&runtime, &format!("{}/{}", id.module(), id.type_name()))
                    .is_some()
            })
    }

    /// The search-only summaries of `ids` for `principal`, only for hits whose source
    /// carries a summary provider ([`ApiHandle::renders_through_summaries`]). Search
    /// renders hits with it and nothing else does.
    ///
    /// # Errors
    ///
    /// `not-ready` before the service starts or a provider's module context exists, a
    /// missing household, or the provider's own problem.
    pub async fn search_summaries(
        &self,
        principal: &Principal,
        ids: &[GlobalId],
    ) -> Result<Vec<ObjectSummary>, Problem> {
        let service = self
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        let runtime = service
            .query_runtime
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        let scope = TxScope::from_principal(principal)?;
        let ids: Vec<_> = ids
            .iter()
            .filter(|id| self.renders_through_summaries(id))
            .cloned()
            .collect();
        service.render_search_summaries(runtime, &scope, &ids).await
    }

    /// Reads the caller's authorization-filtered activity feed.
    ///
    /// # Errors
    ///
    /// `not-ready` before the service starts, or the feed authorization, cursor or
    /// database problem.
    pub async fn feed(&self, principal: &Principal, query: FeedQuery) -> Result<FeedPage, Problem> {
        let service = self
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        Activity::feed(service.as_ref(), principal, query).await
    }

    /// Reads the calling household's search language.
    ///
    /// # Errors
    ///
    /// `not-ready` before the service starts, or the settings authorization/database
    /// problem.
    pub async fn settings(&self, principal: &Principal) -> Result<crate::Settings, Problem> {
        let service = self
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        service.settings(principal).await
    }

    /// Changes the calling household's search language.
    ///
    /// # Errors
    ///
    /// `not-ready` before the service starts, or the settings authorization, language or
    /// database problem.
    pub async fn put_settings(
        &self,
        principal: &Principal,
        language: &str,
    ) -> Result<crate::Settings, Problem> {
        let service = self
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        service.put_settings(principal, language).await
    }

    /// Starts a reindex run for every enabled source, or one declared type.
    ///
    /// # Errors
    ///
    /// `forbidden` when the principal cannot manage the household, `reindex-in-progress`
    /// when a matching run is already active, and `internal` when storage fails.
    pub async fn start_reindex(
        &self,
        principal: &Principal,
        kind: Option<&str>,
    ) -> Result<crate::ReindexRun, Problem> {
        let service = self
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        service.start_reindex(principal, kind).await
    }

    /// Reads a reindex run in the caller's household.
    ///
    /// # Errors
    ///
    /// `forbidden` when the principal cannot manage the household, `not-found` when the
    /// run is outside that household, and `internal` when storage fails.
    pub async fn reindex_run(
        &self,
        principal: &Principal,
        id: Uuid,
    ) -> Result<crate::ReindexRun, Problem> {
        let service = self
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        service.reindex_run(principal, id).await
    }
}

/// Which surface asks for summaries; only search may use a source's summaries.
#[derive(Clone, Copy)]
enum SummaryUse {
    Search,
    Objects,
}

/// Who turns ids into summaries for one type.
#[derive(Clone, Copy)]
enum Provider<'a> {
    Resolver(&'a dyn ObjectResolver),
    Search(&'a dyn SearchSummaries),
}

impl<'p> Provider<'p> {
    /// Whether `summary` may be shown for `type_name`: a search-only provider's summary
    /// must name the type it serves, since nothing else vouches for it.
    fn serves(self, summary: &ObjectSummary, type_name: &str) -> bool {
        match self {
            Self::Resolver(_) => true,
            Self::Search(_) => summary.r#type == type_name,
        }
    }

    fn summarize<'a>(
        self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>>
    where
        'p: 'a,
    {
        match self {
            Self::Resolver(resolver) => resolver.resolve(ctx, scope, ids),
            Self::Search(summaries) => summaries.summaries(ctx, scope, ids),
        }
    }
}

/// The summary provider of the source for `type_name`, with its module.
fn search_summaries_of<'a>(
    runtime: &'a QueryRuntime,
    type_name: &str,
) -> Option<(&'static str, &'a dyn SearchSummaries)> {
    runtime
        .contributions
        .get::<SearchSource>()
        .find(|(_, source)| source.type_name == type_name)
        .and_then(|(module, source)| Some((module, source.summaries.as_deref()?)))
}

struct QueryRuntime {
    contributions: Arc<AllContributions>,
    cursors: Arc<dyn Cursors>,
    contexts: RwLock<BTreeMap<&'static str, ModuleCtx>>,
}

/// Where a browse scan continues after the candidates already returned.
struct BrowseContinuation {
    after: Option<(OffsetDateTime, Uuid)>,
    /// Post-filter checks already spent from `[search] check_budget`.
    checked: usize,
    /// The pre-authorised object set, when the scan runs in pre-filter mode.
    prefiltered: Option<Vec<Uuid>>,
    /// Whether candidates beyond `after` may still exist.
    more: bool,
    /// Pre-filter rows the lookahead past a full page fetched so far; `None` while the
    /// page fills, which the check budget does not bound in this mode.
    lookahead_rows: Option<usize>,
    /// When the post-filter scan began, for the response floor applied once at the end of
    /// `browse_page`; `None` in pre-filter mode, which has no floor.
    started: Option<std::time::Instant>,
}

/// The keyset a browse scan resumes after, or `None` for the first page.
fn browse_after(
    cursor: Option<&crate::cursor::SearchCursor>,
) -> Result<Option<(OffsetDateTime, Uuid)>, Problem> {
    match cursor {
        None => Ok(None),
        Some(crate::cursor::SearchCursor::Browse { updated_at, id }) => Ok(Some((
            OffsetDateTime::parse(updated_at, &Rfc3339)
                .map_err(|_| crate::cursor::invalid_cursor())?,
            Uuid::parse_str(id).map_err(|_| crate::cursor::invalid_cursor())?,
        ))),
        Some(crate::cursor::SearchCursor::Ranked { .. }) => Err(crate::cursor::invalid_cursor()),
    }
}

/// Which documents a query counts facets over.
enum FacetScope {
    /// Every match among the pre-authorized objects and in visible collections: exact counts.
    Visible(Vec<Uuid>),
    /// The hits only.
    Hits(Vec<Uuid>),
}

struct QueryCandidates {
    ranked: bool,
    mode: SearchMode,
    lists: Vec<Vec<Candidate>>,
    candidates: Vec<Candidate>,
    browse: Option<BrowseContinuation>,
    visible_pairs: BTreeSet<(String, Uuid)>,
    facets_exact: bool,
    facet_ids: FacetScope,
    /// The third list holds near titles.
    near: bool,
}

/// A search text as a vector of one space.
struct Meaning {
    space: EmbeddingSpace,
    vector: Vec<f32>,
}

struct QueryContext<'a> {
    runtime: &'a QueryRuntime,
    principal: &'a Principal,
    scope: &'a TxScope,
    query: &'a SearchQuery,
    mode: SearchMode,
    /// Present in the modes that compare vectors.
    meaning: Option<&'a Meaning>,
    filters: &'a Filters,
    language: &'a str,
    visible: Option<&'a [(String, Uuid)]>,
    cursor: Option<&'a crate::cursor::SearchCursor>,
    limit: usize,
}

/// A query's transaction. It is committed before anything that takes a connection of its
/// own, a source's resolver or the module switches, and the next statement opens another
/// for the same scope, so that a query never waits for a connection while it holds one.
struct Reads<'a> {
    source: &'a ModuleTxSource,
    scope: &'a TxScope,
    open: Option<stube_sdk::HouseholdTx>,
}

impl Reads<'_> {
    async fn tx(&mut self) -> Result<&mut stube_sdk::HouseholdTx, Problem> {
        let tx = match self.open.take() {
            Some(tx) => tx,
            None => self.source.begin(self.scope).await?,
        };
        Ok(self.open.insert(tx))
    }

    async fn release(&mut self) -> Result<(), Problem> {
        match self.open.take() {
            Some(tx) => tx.commit().await,
            None => Ok(()),
        }
    }
}

/// The `Search` service of the core: it queues submissions in the caller's transaction
/// and drains them for the household.
pub struct SearchService {
    pub(crate) db: Db,
    pub(crate) tx_source: ModuleTxSource,
    pub(crate) jobs: ModuleJobs,
    pub(crate) registry: Arc<KindRegistry>,
    /// The embedding spaces each `<module>/<type>` declares, by type.
    pub(crate) sources: BTreeMap<String, Vec<EmbeddingSpace>>,
    /// The providers that reindex each declared `<module>/<type>`.
    pub(crate) document_sources: BTreeMap<String, Arc<dyn DocumentSource>>,
    /// The document version each declared `<module>/<type>` is at.
    pub(crate) source_versions: BTreeMap<String, u32>,
    /// The permission each indexed object type requires for search visibility.
    source_permissions: BTreeMap<String, String>,
    /// The collection types that decide who finds a document, for the types that have an
    /// audience.
    audiences: BTreeMap<String, Vec<String>>,
    pub(crate) household_modules: Arc<dyn HouseholdModules>,
    /// Rows the drain could not apply (`stube_search_index_failures_total`).
    failures: Counter,
    /// Searches answered with words because the query embedder failed
    /// (`stube_search_semantic_degraded_total`).
    degraded: Counter,
    /// The `[search]` section: the tombstone window the purge applies.
    config: SearchConfig,
    /// The authorization engine the settings checks read (D8).
    pub(crate) authz: Arc<dyn stube_sdk::authz::Authz>,
    pub(crate) events: Option<Arc<dyn Events>>,
    query_runtime: OnceLock<Arc<QueryRuntime>>,
}

impl std::fmt::Debug for SearchService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchService")
            .field("sources", &self.sources.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl SearchService {
    pub(crate) const fn activity_retention_days(&self) -> u32 {
        self.config.activity_retention_days
    }

    /// The service over the search sources in `contributions`, queueing jobs through
    /// `registry` and counting failures in `metrics`.
    #[must_use]
    pub fn new(
        db: Db,
        registry: Arc<KindRegistry>,
        contributions: &AllContributions,
        metrics: &SharedMetrics,
        config: &SearchConfig,
        authz: Arc<dyn stube_sdk::authz::Authz>,
        household_modules: Arc<dyn HouseholdModules>,
    ) -> Self {
        let sources = contributions
            .get::<SearchSource>()
            .map(|(_, source)| (source.type_name.clone(), source.spaces.clone()))
            .collect();
        let document_sources = contributions
            .get::<SearchSource>()
            .map(|(_, source)| (source.type_name.clone(), Arc::clone(&source.documents)))
            .collect();
        let source_versions = contributions
            .get::<SearchSource>()
            .map(|(_, source)| (source.type_name.clone(), source.version))
            .collect();
        let source_permissions = contributions
            .get::<SearchSource>()
            .map(|(_, source)| (source.type_name.clone(), source.permission.clone()))
            .collect();
        let audiences = contributions
            .get::<SearchSource>()
            .filter(|(_, source)| !source.audience.is_empty())
            .map(|(_, source)| (source.type_name.clone(), source.audience.clone()))
            .collect();
        let failures = Counter::default();
        metrics.register(
            CORE_ID,
            "stube_search_index_failures",
            "Search index rows whose application failed.",
            failures.clone(),
        );
        let degraded = Counter::default();
        metrics.register(
            CORE_ID,
            "stube_search_semantic_degraded",
            "Searches answered with words only because the query embedder failed.",
            degraded.clone(),
        );
        Self {
            tx_source: ModuleTxSource::core(db.clone()),
            jobs: ModuleJobs::new(CORE_ID, registry.clone()),
            registry,
            sources,
            document_sources,
            source_versions,
            source_permissions,
            audiences,
            household_modules,
            failures,
            degraded,
            config: config.clone(),
            authz,
            events: None,
            query_runtime: OnceLock::new(),
            db,
        }
    }

    /// Installs the core event publisher used when a reindex run completes.
    #[must_use]
    pub fn with_events(mut self, events: Arc<dyn Events>) -> Self {
        self.events = Some(events);
        self
    }

    /// Installs the contributions and sealed cursors used by the query endpoint.
    #[must_use]
    pub fn with_query_services(
        self,
        contributions: Arc<AllContributions>,
        cursors: Arc<dyn Cursors>,
    ) -> Self {
        let _ = self.query_runtime.set(Arc::new(QueryRuntime {
            contributions,
            cursors,
            contexts: RwLock::new(BTreeMap::new()),
        }));
        self
    }

    pub(crate) fn activity_cursors(&self) -> Option<&dyn Cursors> {
        self.query_runtime
            .get()
            .map(|runtime| runtime.cursors.as_ref())
    }

    pub(crate) async fn resolve_activity_summaries(
        &self,
        scope: &TxScope,
        ids: &[GlobalId],
    ) -> Result<Vec<ObjectSummary>, Problem> {
        let runtime = self
            .query_runtime
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        self.resolve_summaries(runtime, scope, ids).await
    }

    /// Registers the started module context needed by its object resolver.
    pub fn register_context(&self, ctx: &ModuleCtx) {
        let Some(runtime) = self.query_runtime.get() else {
            return;
        };
        let resolves = runtime
            .contributions
            .get::<Box<dyn ObjectResolver>>()
            .any(|(module, _)| module == ctx.module_id());
        let summarizes = runtime
            .contributions
            .get::<SearchSource>()
            .any(|(module, source)| module == ctx.module_id() && source.summaries.is_some());
        if resolves || summarizes {
            runtime
                .contexts
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(ctx.module_id(), ctx.clone());
        }
    }

    /// Returns semantic candidates in the transaction's household for one declared space.
    /// `visible` is the caller-visible object set in pre-filter mode, or `None` when the
    /// query orchestration will authorize candidates after retrieval.
    ///
    /// # Errors
    ///
    /// The database failed.
    pub async fn semantic_candidates(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        space: &EmbeddingSpace,
        query_vector: &[f32],
        filters: &Filters,
        visible: Option<&[Uuid]>,
        limit: usize,
    ) -> Result<Vec<Candidate>, sqlx::Error> {
        crate::semantic::semantic(
            tx,
            space,
            query_vector,
            filters,
            visible,
            self.config.exact_scan_max,
            limit,
        )
        .await
    }

    /// Lists the caller's visible typed objects when their set fits `prefilter_limit`.
    /// `None` means query orchestration must authorize retrieved candidates afterward.
    /// `types` is the already narrowed set of source types. A type with an audience has no
    /// visible objects of its own: `Filters::audiences` decides for it.
    ///
    /// # Errors
    ///
    /// The authorization engine or database failed.
    pub async fn prefilter_visible_objects(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        principal: &Principal,
        types: &[String],
    ) -> Result<Option<Vec<(String, Uuid)>>, Problem> {
        let permissions = self.authorized_source_permissions(principal).await?;
        self.visible_objects(tx, principal, &permissions, types)
            .await
    }

    async fn visible_objects(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        principal: &Principal,
        permissions: &BTreeMap<String, String>,
        types: &[String],
    ) -> Result<Option<Vec<(String, Uuid)>>, Problem> {
        let mut permissions = permissions.clone();
        permissions.retain(|kind, _| !self.audiences.contains_key(kind));
        crate::authz::visible_ids(
            tx,
            self.authz.as_ref(),
            principal,
            &permissions,
            types,
            self.config.prefilter_limit,
        )
        .await
    }

    /// Checks every retrieved candidate and preserves each list's ranking among visible
    /// objects. The post-filter response is padded to the configured minimum duration.
    ///
    /// # Errors
    ///
    /// The authorization engine failed.
    pub async fn authorize_candidates(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        principal: &Principal,
        lists: &[Vec<Candidate>],
    ) -> Result<Vec<Vec<Candidate>>, Problem> {
        let started = std::time::Instant::now();
        let floor = self.config.post_filter_floor_ms;
        let permissions = self.authorized_source_permissions(principal).await?;
        self.authorize_candidates_since(started, floor, tx, principal, &permissions, lists)
            .await
    }

    /// `authorize_candidates` for a request that began at `started`: the response floor of
    /// `floor_ms` counts from there, so checks made earlier in the request do not lengthen it.
    async fn authorize_candidates_since(
        &self,
        started: std::time::Instant,
        floor_ms: u32,
        tx: &mut stube_sdk::HouseholdTx,
        principal: &Principal,
        permissions: &BTreeMap<String, String>,
        lists: &[Vec<Candidate>],
    ) -> Result<Vec<Vec<Candidate>>, Problem> {
        let floor = Duration::from_millis(u64::from(floor_ms)).saturating_sub(started.elapsed());
        crate::authz::authorize_candidates(
            tx,
            self.authz.as_ref(),
            principal,
            permissions,
            &self.audiences,
            lists,
            floor,
        )
        .await
    }

    /// The `candidates` the principal may view, in order, without a response floor: the caller
    /// pads the whole request once.
    async fn viewable(
        &self,
        reads: &mut Reads<'_>,
        principal: &Principal,
        candidates: &[Candidate],
    ) -> Result<Vec<Candidate>, Problem> {
        reads.release().await?;
        let permissions = self.authorized_source_permissions(principal).await?;
        crate::authz::authorize_batch(
            reads.tx().await?,
            self.authz.as_ref(),
            principal,
            &permissions,
            &self.audiences,
            candidates,
        )
        .await
    }

    /// Returns only sources covered by `core:read`, the module's `:read` scope and
    /// the household's current module enablement.
    ///
    /// # Errors
    ///
    /// The caller lacks `core:read`, has no household, or module state lookup failed.
    pub async fn authorized_source_permissions(
        &self,
        principal: &Principal,
    ) -> Result<BTreeMap<String, String>, Problem> {
        crate::scopes::authorized_source_permissions(
            principal,
            self.household_modules.as_ref(),
            &self.source_permissions,
        )
        .await
    }

    /// Chooses the requested mode, falling back from hybrid when no embedder is available.
    ///
    /// # Errors
    ///
    /// `search:semantic-unavailable` when semantic-only mode has no embedder.
    pub fn select_mode(
        &self,
        requested: Option<SearchMode>,
        embedder_available: bool,
    ) -> Result<SearchMode, Problem> {
        crate::rank::select_mode(requested, embedder_available)
    }

    /// Fuses the ranked lexical and semantic lists using reciprocal rank fusion and keeps
    /// the first `limit`; `path` says how the lists were retrieved.
    #[must_use]
    pub(crate) fn fuse_candidates(
        lexical: &[Candidate],
        semantic: &[Candidate],
        path: crate::rank::FusionPath,
        limit: usize,
    ) -> Vec<(Candidate, f32)> {
        crate::rank::fuse(lexical, semantic, path, limit)
            .into_iter()
            .map(|ranked| (ranked.candidate, ranked.score))
            .collect()
    }

    /// The word hits and semantic hits fused as they are, then the near titles taken out of the
    /// result and put right after the last word hit: a near title never ranks above a word hit,
    /// whichever list it is also in, and takes no rank from the others.
    fn fuse_with_near_titles(
        lists: &[Vec<Candidate>],
        path: crate::rank::FusionPath,
        cut: usize,
    ) -> Vec<(Candidate, f32)> {
        let [lexical, semantic, near] = lists else {
            return Vec::new();
        };
        let near_ids: BTreeSet<_> = near.iter().map(|candidate| candidate.object_id).collect();
        let mut fused =
            Self::fuse_candidates(lexical, semantic, path, cut.saturating_add(near.len()));
        fused.retain(|(candidate, _)| !near_ids.contains(&candidate.object_id));
        let word_hits: BTreeSet<_> = lexical
            .iter()
            .map(|candidate| candidate.object_id)
            .collect();
        let after = fused
            .iter()
            .rposition(|(candidate, _)| word_hits.contains(&candidate.object_id))
            .map_or(0, |index| index + 1);
        let titles = near.iter().cloned().map(|candidate| (candidate, 0.0));
        fused.splice(after..after, titles);
        fused.truncate(cut);
        fused
    }

    async fn execute_query(
        &self,
        principal: &Principal,
        mut query: SearchQuery,
    ) -> Result<SearchPage, Problem> {
        query.text = crate::document::storable(&query.text);
        for filter in &mut query.facet_filters {
            for value in &mut filter.values {
                *value = crate::document::storable(value);
            }
        }
        let runtime = self
            .query_runtime
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        let cursor = crate::cursor::open(runtime.cursors.as_ref(), principal, &query)?;
        let scope = TxScope::from_principal(principal)?;
        let permissions = self.authorized_source_permissions(principal).await?;
        // Before the transaction, so that a slow worker holds no database connection.
        let (mode, meaning) = self.meaning_of(runtime, &query, &permissions).await?;
        let mut reads = Reads {
            source: &self.tx_source,
            scope: &scope,
            open: None,
        };
        let tx = reads.tx().await?;
        let language = crate::query::household_language(tx)
            .await
            .map_err(|error| Problem::internal(&error))?;
        let mut filters = Filters::from(&query);
        filters.audiences = Audiences::of(
            tx,
            self.authz.as_ref(),
            principal,
            &permissions,
            &self.audiences,
            &filters.types,
        )
        .await?;
        let visible = self
            .visible_objects(tx, principal, &permissions, &filters.types)
            .await?;
        let limit = usize::try_from(query.page_size()).unwrap_or(20);
        let context = QueryContext {
            runtime,
            principal,
            scope: &scope,
            query: &query,
            mode,
            meaning: meaning.as_ref(),
            filters: &filters,
            language: &language,
            visible: visible.as_deref(),
            cursor: cursor.as_ref(),
            limit,
        };
        let results = self.collect_candidates(&mut reads, &context).await?;
        let (facets, facets_exact) = self.query_facets(&mut reads, &context, &results).await?;
        self.render_results(&mut reads, &context, results, facets, facets_exact)
            .await
    }

    /// The mode `query` runs in and, when that compares vectors, its text as a vector. A
    /// hybrid search falls back to words when no source in its reach has the space, or when
    /// the embedder fails or takes longer than [`EMBEDDING_BUDGET`].
    ///
    /// # Errors
    ///
    /// `search:semantic-unavailable` when semantic-only mode has no embedder (400) or its
    /// embedder failed (503).
    async fn meaning_of(
        &self,
        runtime: &QueryRuntime,
        query: &SearchQuery,
        permissions: &BTreeMap<String, String>,
    ) -> Result<(SearchMode, Option<Meaning>), Problem> {
        if query.text.trim().is_empty() {
            return Ok((SearchMode::Lexical, None));
        }
        let embedder = runtime
            .contributions
            .get::<Box<dyn QueryEmbedder>>()
            .find(|(_, embedder)| {
                query
                    .space
                    .as_ref()
                    .is_none_or(|space| embedder.space().name == *space)
            })
            .map(|(_, embedder)| embedder.as_ref());
        let mode = self.select_mode(query.mode, embedder.is_some())?;
        let Some(embedder) = embedder.filter(|_| !matches!(mode, SearchMode::Lexical)) else {
            return Ok((mode, None));
        };
        let space = embedder.space();
        let in_reach = self.sources.iter().any(|(kind, spaces)| {
            permissions.contains_key(kind)
                && (query.types.is_empty() || query.types.contains(kind))
                && spaces.iter().any(|declared| declared.name == space.name)
        });
        if matches!(mode, SearchMode::Hybrid) && !in_reach {
            return Ok((SearchMode::Lexical, None));
        }
        let failure =
            match tokio::time::timeout(EMBEDDING_BUDGET, embedder.embed_query(&query.text)).await {
                Ok(Ok(vector)) => return Ok((mode, Some(Meaning { space, vector }))),
                Ok(Err(error)) => error.to_string(),
                Err(_) => "timed out".to_owned(),
            };
        tracing::warn!(space = %space.name, %failure, "the search text could not be embedded");
        if matches!(mode, SearchMode::Semantic) {
            return Err(Problem::module(
                "search",
                "semantic-unavailable",
                http::StatusCode::SERVICE_UNAVAILABLE,
                "Semantic search unavailable",
            )
            .with_detail("Pictures cannot be searched by content right now. Search by words, or try again later.")
            .with_header(
                http::header::RETRY_AFTER,
                http::HeaderValue::from_static("30"),
            ));
        }
        self.degraded.inc();
        Ok((SearchMode::Lexical, None))
    }

    async fn collect_candidates(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
    ) -> Result<QueryCandidates, Problem> {
        let started = std::time::Instant::now();
        let principal = context.principal;
        let query = context.query;
        let mode = context.mode;
        let visible = context.visible;
        let visible_ids = visible.map(|objects| {
            objects
                .iter()
                .map(|(_, object_id)| *object_id)
                .collect::<Vec<_>>()
        });
        let ranked = !query.text.trim().is_empty();
        let (lists, browse, near) = if ranked {
            let (lists, near) = self.ranked_candidates(reads, context).await?;
            (lists, None, near)
        } else {
            let (lists, continuation) = self.browse_candidates(reads, context).await?;
            (lists, Some(continuation), false)
        };
        let already_authorized = !ranked && visible.is_none();
        let lists = if let Some(visible) = visible {
            crate::authz::retain_prefiltered_candidates(lists, visible, &self.audiences)
        } else if already_authorized {
            lists
        } else {
            // The answer says whether vectors were compared, so this choice tells nothing.
            let floor = if context.meaning.is_some() {
                self.config.semantic_floor_ms
            } else {
                self.config.post_filter_floor_ms
            };
            reads.release().await?;
            let permissions = self.authorized_source_permissions(principal).await?;
            let mut lists = self
                .authorize_candidates_since(
                    started,
                    floor,
                    reads.tx().await?,
                    principal,
                    &permissions,
                    &lists,
                )
                .await?;
            // A fixed number the caller may view, so that nobody can tell how far it looked.
            if let [_, semantic, _] = lists.as_mut_slice() {
                semantic.truncate(usize::try_from(self.config.scan_window).unwrap_or(usize::MAX));
            }
            lists
        };
        let facet_depth = if ranked && visible.is_some() {
            RANKED_SHOWN_CAP
        } else {
            usize::MAX
        };
        let candidates: Vec<_> = lists
            .iter()
            .flat_map(|list| list.iter().take(facet_depth))
            .cloned()
            .collect();
        let mut visible_pairs: BTreeSet<_> = visible.into_iter().flatten().cloned().collect();
        if visible.is_none() {
            visible_pairs.extend(
                candidates
                    .iter()
                    .map(|candidate| (candidate.kind.clone(), candidate.object_id)),
            );
        }
        let facets_exact =
            visible.is_some() && !near && (!ranked || matches!(mode, SearchMode::Lexical));
        let facet_ids = if facets_exact {
            FacetScope::Visible(visible_ids.unwrap_or_default())
        } else {
            FacetScope::Hits(
                candidates
                    .iter()
                    .map(|candidate| candidate.object_id)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
            )
        };
        Ok(QueryCandidates {
            ranked,
            mode,
            lists,
            candidates,
            browse,
            visible_pairs,
            facets_exact,
            facet_ids,
            near,
        })
    }

    /// How deep a prefilter query retrieves and fuses: the shown cap plus the render budget.
    fn ranked_depth(&self) -> usize {
        RANKED_SHOWN_CAP
            .saturating_add(usize::try_from(self.config.ranked_render_budget).unwrap_or(usize::MAX))
    }

    /// The titles to add after the word hits `lexical`: one that contains the query while
    /// fewer than five word hits are viewable, a similar one only when neither a word hit nor
    /// a containing title is. Only what the caller would be shown counts: hits they may not see
    /// must not decide what they are shown.
    async fn near_titles(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
        lexical: &[Candidate],
        candidate_limit: usize,
    ) -> Result<Vec<Candidate>, Problem> {
        let post_filter = context.visible.is_none();
        let viewable;
        let hits = if post_filter {
            viewable = self.viewable(reads, context.principal, lexical).await?;
            &viewable
        } else {
            lexical
        };
        let word_hits = self
            .shown(reads, context, hits, crate::query::NEAR_BELOW)
            .await?
            .len();
        if word_hits >= crate::query::NEAR_BELOW {
            return Ok(Vec::new());
        }
        let found: Vec<Uuid> = lexical
            .iter()
            .map(|candidate| candidate.object_id)
            .collect();
        let mut titles = self
            .viewable_titles(
                reads,
                context,
                crate::query::Near::Contained,
                &found,
                candidate_limit,
                post_filter,
            )
            .await?;
        if word_hits == 0 && titles.is_empty() {
            titles = self
                .viewable_titles(
                    reads,
                    context,
                    crate::query::Near::Misspelled,
                    &found,
                    candidate_limit,
                    post_filter,
                )
                .await?;
        }
        Ok(titles)
    }

    /// The first `most` of `candidates`, which the caller may view, that they would be shown.
    /// A source's summaries can leave out more than the permission does, such as a person in
    /// none of the caller's photos.
    async fn shown(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
        candidates: &[Candidate],
        most: usize,
    ) -> Result<Vec<Candidate>, Problem> {
        reads.release().await?;
        let mut shown = Vec::new();
        for batch in candidates.chunks(most) {
            let asked: Vec<_> = batch
                .iter()
                .filter(|candidate| search_summaries_of(context.runtime, &candidate.kind).is_some())
                .filter_map(global_id)
                .collect();
            let told: BTreeSet<_> = if asked.is_empty() {
                BTreeSet::new()
            } else {
                self.render_search_summaries(context.runtime, context.scope, &asked)
                    .await?
                    .into_iter()
                    .map(|summary| summary.id.uuid())
                    .collect()
            };
            let asked: BTreeSet<_> = asked.iter().map(GlobalId::uuid).collect();
            shown.extend(
                batch
                    .iter()
                    .filter(|candidate| {
                        !asked.contains(&candidate.object_id) || told.contains(&candidate.object_id)
                    })
                    .cloned(),
            );
            if shown.len() >= most {
                break;
            }
        }
        shown.truncate(most);
        Ok(shown)
    }

    /// The first `NEAR_LIMIT` titles of one kind that the caller would be shown, among the
    /// first `scan` of the index, so that none they may not see takes a place from one they may.
    async fn viewable_titles(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
        near: crate::query::Near,
        found: &[Uuid],
        scan: usize,
        post_filter: bool,
    ) -> Result<Vec<Candidate>, Problem> {
        let visible_ids = context.visible.map(|objects| {
            objects
                .iter()
                .map(|(_, object_id)| *object_id)
                .collect::<Vec<_>>()
        });
        let mut titles = crate::query::fuzzy_titles(
            reads.tx().await?,
            near,
            &context.query.text,
            context.filters,
            visible_ids.as_deref(),
            found,
            scan,
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
        if post_filter {
            titles = self.viewable(reads, context.principal, &titles).await?;
        }
        self.shown(reads, context, &titles, crate::query::NEAR_LIMIT)
            .await
    }

    async fn ranked_candidates(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
    ) -> Result<(Vec<Vec<Candidate>>, bool), Problem> {
        let query = context.query;
        let mode = context.mode;
        let filters = context.filters;
        let language = context.language;
        let visible_ids = context.visible.map(|objects| {
            objects
                .iter()
                .map(|(_, object_id)| *object_id)
                .collect::<Vec<_>>()
        });
        let candidate_limit = if visible_ids.is_some() {
            self.ranked_depth()
        } else {
            usize::try_from(self.config.scan_window).unwrap_or(usize::MAX)
        };
        let mut near_titles = Vec::new();
        let lexical = if matches!(mode, SearchMode::Lexical | SearchMode::Hybrid) {
            let lexical = crate::query::lexical_candidates(
                reads.tx().await?,
                language,
                &query.text,
                filters,
                visible_ids.as_deref(),
                candidate_limit,
            )
            .await
            .map_err(|error| Problem::internal(&error))?;
            near_titles = self
                .near_titles(reads, context, &lexical, candidate_limit)
                .await?;
            lexical
        } else {
            Vec::new()
        };
        let semantic = if let Some(Meaning { space, vector }) = context.meaning {
            // What the caller may not view must not hide a match of theirs behind it.
            let nearest = if visible_ids.is_some() {
                candidate_limit
            } else {
                usize::try_from(self.config.semantic_scan_max).unwrap_or(usize::MAX)
            };
            self.semantic_candidates(
                reads.tx().await?,
                space,
                vector,
                filters,
                visible_ids.as_deref(),
                nearest,
            )
            .await
            .map_err(|error| Problem::internal(&error))?
        } else {
            Vec::new()
        };
        let near = !near_titles.is_empty();
        Ok((vec![lexical, semantic, near_titles], near))
    }

    async fn browse_candidates(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
    ) -> Result<(Vec<Vec<Candidate>>, BrowseContinuation), Problem> {
        let after = browse_after(context.cursor)?;
        let visible_ids: Option<Vec<_>> = context
            .visible
            .map(|objects| objects.iter().map(|(_, id)| *id).collect());
        if visible_ids.is_some() {
            let window = usize::try_from(self.config.scan_window).unwrap_or(usize::MAX);
            let candidates = crate::query::browse_candidates(
                reads.tx().await?,
                context.filters,
                visible_ids.as_deref(),
                after,
                window,
            )
            .await
            .map_err(|error| Problem::internal(&error))?;
            let more = candidates.len() >= window;
            let after = candidates
                .last()
                .map(|candidate| (candidate.updated_at, candidate.object_id));
            return Ok((
                vec![candidates],
                BrowseContinuation {
                    after,
                    checked: 0,
                    prefiltered: visible_ids,
                    more,
                    lookahead_rows: None,
                    started: None,
                },
            ));
        }
        let started = std::time::Instant::now();
        let budget = usize::try_from(self.config.check_budget).unwrap_or(usize::MAX);
        let batch_size = context.limit.saturating_mul(4).max(1);
        reads.release().await?;
        let permissions = self
            .authorized_source_permissions(context.principal)
            .await?;
        let tx = reads.tx().await?;
        let mut scan_after = after;
        let mut checked = 0_usize;
        let mut candidates = Vec::new();
        let mut more = false;
        loop {
            let remaining = budget.saturating_sub(checked);
            if remaining == 0 {
                more = true;
                break;
            }
            let fetch_limit = batch_size.min(remaining);
            let batch =
                crate::query::browse_candidates(tx, context.filters, None, scan_after, fetch_limit)
                    .await
                    .map_err(|error| Problem::internal(&error))?;
            if batch.is_empty() {
                break;
            }
            let full_batch = batch.len() == fetch_limit;
            if let Some(last) = batch.last() {
                scan_after = Some((last.updated_at, last.object_id));
            }
            checked = checked.saturating_add(batch.len());
            candidates.extend(
                crate::authz::authorize_batch(
                    tx,
                    self.authz.as_ref(),
                    context.principal,
                    &permissions,
                    &self.audiences,
                    &batch,
                )
                .await?,
            );
            if candidates.len() >= batch_size {
                more = full_batch;
                break;
            }
            if !full_batch {
                break;
            }
        }
        Ok((
            vec![candidates],
            BrowseContinuation {
                after: scan_after,
                checked,
                prefiltered: None,
                more,
                lookahead_rows: None,
                started: Some(started),
            },
        ))
    }

    /// Fetches and authorizes the next browse batch, or `None` when the scan ended.
    async fn continue_browse(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
        continuation: &mut BrowseContinuation,
    ) -> Result<Option<Vec<Candidate>>, Problem> {
        if !continuation.more {
            return Ok(None);
        }
        let budget = usize::try_from(self.config.check_budget).unwrap_or(usize::MAX);
        if let Some(visible) = &continuation.prefiltered {
            let window = usize::try_from(self.config.scan_window).unwrap_or(usize::MAX);
            let fetch_limit = match continuation.lookahead_rows {
                None => window,
                Some(rows) => {
                    let remaining = budget.saturating_sub(rows);
                    if remaining == 0 {
                        continuation.more = true;
                        return Ok(None);
                    }
                    window.min(remaining)
                }
            };
            let batch = crate::query::browse_candidates(
                reads.tx().await?,
                context.filters,
                Some(visible),
                continuation.after,
                fetch_limit,
            )
            .await
            .map_err(|error| Problem::internal(&error))?;
            if batch.is_empty() {
                continuation.more = false;
                return Ok(None);
            }
            continuation.more = batch.len() >= fetch_limit;
            continuation.after = batch
                .last()
                .map(|candidate| (candidate.updated_at, candidate.object_id));
            if let Some(rows) = &mut continuation.lookahead_rows {
                *rows = rows.saturating_add(batch.len());
            }
            return Ok(Some(batch));
        }
        let remaining = budget.saturating_sub(continuation.checked);
        if remaining == 0 {
            continuation.more = true;
            return Ok(None);
        }
        let fetch_limit = context.limit.saturating_mul(4).max(1).min(remaining);
        let batch = crate::query::browse_candidates(
            reads.tx().await?,
            context.filters,
            None,
            continuation.after,
            fetch_limit,
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
        if batch.is_empty() {
            continuation.more = false;
            return Ok(None);
        }
        continuation.more = batch.len() == fetch_limit;
        continuation.after = batch
            .last()
            .map(|candidate| (candidate.updated_at, candidate.object_id));
        continuation.checked = continuation.checked.saturating_add(batch.len());
        reads.release().await?;
        let permissions = self
            .authorized_source_permissions(context.principal)
            .await?;
        let visible = crate::authz::authorize_batch(
            reads.tx().await?,
            self.authz.as_ref(),
            context.principal,
            &permissions,
            &self.audiences,
            &batch,
        )
        .await?;
        Ok(Some(visible))
    }

    /// Renders one browse batch through the source summaries or object resolvers.
    async fn render_browse_batch(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
        batch: &[(Candidate, f32)],
    ) -> Result<Vec<crate::render::RenderedHit>, Problem> {
        let snippets = crate::query::snippets(
            reads.tx().await?,
            context.language,
            &context.query.text,
            &context.filters.audiences,
            &batch
                .iter()
                .map(|(candidate, _)| candidate.clone())
                .collect::<Vec<_>>(),
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
        let render_candidates: Vec<_> = batch
            .iter()
            .map(|(candidate, score)| crate::render::RenderCandidate {
                candidate: candidate.clone(),
                score: *score,
                snippet: snippets
                    .get(&candidate.object_id)
                    .cloned()
                    .unwrap_or_default(),
            })
            .collect();
        let ids: Vec<_> = render_candidates
            .iter()
            .filter_map(|candidate| global_id(&candidate.candidate))
            .collect();
        let summaries = self.hit_summaries(reads, context, &ids).await?;
        Ok(crate::render::render_page(
            &render_candidates,
            &summaries,
            ids.len(),
        ))
    }

    /// Renders the fused ranked list in rounds of doubling size, skipping what an earlier
    /// page already showed, until the page and its lookahead are found, the sequence ends
    /// or the render budget is spent. Returns the page and whether a lookahead proved
    /// that more follow.
    async fn ranked_page(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
        ordered: Vec<(Candidate, f32)>,
        previous_shown: &[u64],
    ) -> Result<(Vec<crate::render::RenderedHit>, bool), Problem> {
        let room = RANKED_SHOWN_CAP.saturating_sub(previous_shown.len());
        let need = context.limit.min(room);
        if need == 0 {
            return Ok((Vec::new(), false));
        }
        let want = if need < room { need + 1 } else { need };
        let budget = usize::try_from(self.config.ranked_render_budget).unwrap_or(usize::MAX);
        let shown: BTreeSet<u64> = previous_shown.iter().copied().collect();
        let unshown: Vec<&(Candidate, f32)> = ordered
            .iter()
            .filter(|(candidate, _)| {
                global_id(candidate).is_some_and(|id| !shown.contains(&crate::cursor::id_hash(&id)))
            })
            .collect();
        let mut hits = Vec::new();
        let mut examined = 0;
        let mut size = want;
        while hits.len() < want {
            let take = size.min(budget - examined).min(unshown.len() - examined);
            if take == 0 {
                break;
            }
            let round = &unshown[examined..examined + take];
            hits.extend(self.render_round(reads, context, round).await?);
            examined += take;
            size = take.saturating_mul(2);
        }
        let more = hits.len() > need;
        hits.truncate(need);
        let page: Vec<Candidate> = unshown[..examined]
            .iter()
            .filter(|(candidate, _)| hits.iter().any(|hit| hit.id.uuid() == candidate.object_id))
            .map(|(candidate, _)| candidate.clone())
            .collect();
        let snippets = crate::query::snippets(
            reads.tx().await?,
            context.language,
            &context.query.text,
            &context.filters.audiences,
            &page,
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
        for hit in &mut hits {
            hit.snippet = snippets.get(&hit.id.uuid()).cloned().unwrap_or_default();
        }
        Ok((hits, more))
    }

    /// Resolves one round of ranked candidates, one summary call per object type, and
    /// keeps those the resolvers answer, in rank order.
    async fn render_round(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
        round: &[&(Candidate, f32)],
    ) -> Result<Vec<crate::render::RenderedHit>, Problem> {
        let candidates: Vec<_> = round
            .iter()
            .map(|(candidate, score)| crate::render::RenderCandidate {
                candidate: candidate.clone(),
                score: *score,
                snippet: String::new(),
            })
            .collect();
        let ids: Vec<_> = candidates
            .iter()
            .filter_map(|candidate| global_id(&candidate.candidate))
            .collect();
        let summaries = self.hit_summaries(reads, context, &ids).await?;
        Ok(crate::render::render_page(
            &candidates,
            &summaries,
            ids.len(),
        ))
    }

    /// The summaries of `ids`, asked for with no connection held. The module switches are
    /// read again first: a source switched off since its candidates were checked is not
    /// asked, so nothing of it is shown.
    async fn hit_summaries(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
        ids: &[GlobalId],
    ) -> Result<Vec<ObjectSummary>, Problem> {
        reads.release().await?;
        let permissions = self
            .authorized_source_permissions(context.principal)
            .await?;
        let searchable: Vec<_> = ids
            .iter()
            .filter(|id| permissions.contains_key(&format!("{}/{}", id.module(), id.type_name())))
            .cloned()
            .collect();
        self.render_search_summaries(context.runtime, context.scope, &searchable)
            .await
    }

    /// Waits until `post_filter_floor_ms` have passed since `started`, adding nothing when
    /// they already have. Called once at the end of a post-filter browse request, after
    /// its last batch; the time before it is not constant.
    async fn pad_post_filter(&self, started: std::time::Instant) {
        #[cfg(test)]
        crate::testing::record_timing(crate::testing::TimingEvent::Pad);
        if let Some(remaining) = Duration::from_millis(u64::from(self.config.post_filter_floor_ms))
            .checked_sub(started.elapsed())
        {
            tokio::time::sleep(remaining).await;
        }
    }

    /// Whether a renderable document follows a full browse page, scanning ahead through
    /// `continue_browse` until one is found, the scan ends or its bound is spent
    /// (search-browse-tail D1). A witness is discarded. `true` for a witness and for a spent
    /// bound, whose cursor reaches what the next request's own bound reaches; `false`
    /// only when the scan provably ended.
    async fn browse_has_tail(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
        continuation: &mut BrowseContinuation,
    ) -> Result<bool, Problem> {
        if !continuation.more {
            return Ok(false);
        }
        continuation.lookahead_rows = Some(0);
        while let Some(batch) = self.continue_browse(reads, context, continuation).await? {
            let candidates: Vec<_> = batch
                .into_iter()
                .map(|candidate| crate::render::RenderCandidate {
                    candidate,
                    score: 0.0,
                    snippet: String::new(),
                })
                .collect();
            let ids: Vec<_> = candidates
                .iter()
                .filter_map(|candidate| global_id(&candidate.candidate))
                .collect();
            let summaries = self.hit_summaries(reads, context, &ids).await?;
            if !crate::render::render_page(&candidates, &summaries, 1).is_empty() {
                return Ok(true);
            }
        }
        Ok(continuation.more)
    }

    /// Renders browse batches until the page fills, the scan ends, or the check
    /// budget is spent, continuing past objects their resolver omits. A full page then
    /// looks ahead for a renderable document (`browse_has_tail`). A post-filter request
    /// is padded to the response floor once, after its last batch and render.
    async fn browse_page(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
        mut continuation: BrowseContinuation,
        mut batch: Vec<(Candidate, f32)>,
        limit: usize,
    ) -> Result<(Vec<crate::render::RenderedHit>, bool), Problem> {
        let mut page_hits = Vec::new();
        let more = loop {
            let rendered = self.render_browse_batch(reads, context, &batch).await?;
            let remaining = limit.saturating_sub(page_hits.len());
            let more_in_batch = rendered.len() > remaining;
            page_hits.extend(rendered.into_iter().take(remaining));
            if page_hits.len() >= limit {
                break more_in_batch
                    || self
                        .browse_has_tail(reads, context, &mut continuation)
                        .await?;
            }
            if !continuation.more {
                break false;
            }
            let Some(next) = self
                .continue_browse(reads, context, &mut continuation)
                .await?
            else {
                break continuation.more;
            };
            batch = next.into_iter().map(|candidate| (candidate, 0.0)).collect();
        };
        if let Some(started) = continuation.started {
            reads.release().await?;
            self.pad_post_filter(started).await;
        }
        Ok((page_hits, more))
    }

    async fn query_facets(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
        candidates: &QueryCandidates,
    ) -> Result<(Vec<stube_sdk::search::FacetValues>, bool), Problem> {
        let query = context.query;
        let facet_query = if candidates.near
            || matches!(candidates.mode, SearchMode::Hybrid | SearchMode::Semantic)
        {
            ""
        } else {
            query.text.as_str()
        };
        let documents = if query.facets.is_empty() {
            Vec::new()
        } else {
            let (visible, within) = match &candidates.facet_ids {
                FacetScope::Visible(ids) => (Some(ids.as_slice()), None),
                FacetScope::Hits(ids) => (None, Some(ids.as_slice())),
            };
            crate::facets::documents(
                reads.tx().await?,
                context.filters,
                visible,
                within,
                context.language,
                facet_query,
            )
            .await
            .map_err(|error| Problem::internal(&error))?
        };
        // The statement returned only what the audience lets the caller see of these types.
        let mut visible = candidates.visible_pairs.clone();
        visible.extend(
            documents
                .iter()
                .filter(|document| self.audiences.contains_key(&document.kind))
                .map(|document| (document.kind.clone(), document.object_id)),
        );
        Ok(crate::facets::counts(
            &query.facets,
            &documents,
            &visible,
            candidates.facets_exact,
        ))
    }

    async fn render_results(
        &self,
        reads: &mut Reads<'_>,
        context: &QueryContext<'_>,
        results: QueryCandidates,
        facets: Vec<stube_sdk::search::FacetValues>,
        facets_exact: bool,
    ) -> Result<SearchPage, Problem> {
        let runtime = context.runtime;
        let principal = context.principal;
        let query = context.query;
        let limit = context.limit;
        let previous_shown = match (results.ranked, context.cursor) {
            (true, Some(crate::cursor::SearchCursor::Ranked { shown })) => shown.clone(),
            (true, None) | (false, None | Some(crate::cursor::SearchCursor::Browse { .. })) => {
                Vec::new()
            }
            (true, Some(crate::cursor::SearchCursor::Browse { .. }))
            | (false, Some(crate::cursor::SearchCursor::Ranked { .. })) => {
                return Err(crate::cursor::invalid_cursor());
            }
        };
        let ordered = if results.ranked {
            let (path, cut) = if context.visible.is_some() {
                (crate::rank::FusionPath::Prefilter, self.ranked_depth())
            } else {
                (crate::rank::FusionPath::PostFilter, RANKED_SHOWN_CAP)
            };
            Self::fuse_with_near_titles(&results.lists, path, cut)
        } else {
            results
                .candidates
                .into_iter()
                .map(|candidate| (candidate, 0.0))
                .collect()
        };
        let (page_hits, more) = if results.ranked {
            self.ranked_page(reads, context, ordered, &previous_shown)
                .await?
        } else {
            match results.browse {
                Some(continuation) => {
                    self.browse_page(reads, context, continuation, ordered, limit)
                        .await?
                }
                None => (Vec::new(), false),
            }
        };
        let mut displayed = previous_shown;
        displayed.extend(page_hits.iter().map(|hit| crate::cursor::id_hash(&hit.id)));
        let has_more = if results.ranked {
            more && displayed.len() < 200
        } else {
            more && !page_hits.is_empty()
        };
        let next_cursor = crate::cursor::next_cursor(
            runtime.cursors.as_ref(),
            principal,
            query,
            results.ranked,
            &displayed,
            &page_hits,
            has_more,
        )?;
        let items = page_hits
            .into_iter()
            .map(|hit| SearchHit::new(hit.id, hit.snippet, hit.score, hit.summary.updated_at))
            .collect();
        Ok(SearchPage::new(items, next_cursor, facets, facets_exact)
            .semantic(results.ranked && !matches!(results.mode, SearchMode::Lexical)))
    }

    /// Summaries for activity rendering: object resolvers only, so a type that only
    /// carries search summaries renders nothing there.
    async fn resolve_summaries(
        &self,
        runtime: &QueryRuntime,
        scope: &TxScope,
        ids: &[GlobalId],
    ) -> Result<Vec<ObjectSummary>, Problem> {
        self.summarize(runtime, scope, ids, SummaryUse::Objects)
            .await
    }

    /// Summaries for search hits: a source's summaries when it carries them, else the
    /// type's object resolver. Search is the only caller.
    async fn render_search_summaries(
        &self,
        runtime: &QueryRuntime,
        scope: &TxScope,
        ids: &[GlobalId],
    ) -> Result<Vec<ObjectSummary>, Problem> {
        self.summarize(runtime, scope, ids, SummaryUse::Search)
            .await
    }

    async fn summarize(
        &self,
        runtime: &QueryRuntime,
        scope: &TxScope,
        ids: &[GlobalId],
        usage: SummaryUse,
    ) -> Result<Vec<ObjectSummary>, Problem> {
        let mut by_type = BTreeMap::<String, Vec<GlobalId>>::new();
        for id in ids {
            by_type
                .entry(format!("{}/{}", id.module(), id.type_name()))
                .or_default()
                .push(id.clone());
        }
        let mut summaries = BTreeMap::<GlobalId, ObjectSummary>::new();
        for (type_name, group) in by_type {
            let summarizer = match usage {
                SummaryUse::Search => search_summaries_of(runtime, &type_name),
                SummaryUse::Objects => None,
            };
            let Some((module, provider)) = summarizer
                .map(|(module, summaries)| (module, Provider::Search(summaries)))
                .or_else(|| {
                    runtime
                        .contributions
                        .get::<Box<dyn ObjectResolver>>()
                        .find(|(_, resolver)| resolver.object_type() == type_name)
                        .map(|(module, resolver)| (module, Provider::Resolver(resolver.as_ref())))
                })
            else {
                continue;
            };
            let context = runtime
                .contexts
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(module)
                .cloned()
                .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
            match provider.summarize(&context, scope, &group).await {
                Ok(found) => {
                    for summary in found {
                        if group.iter().any(|id| id == &summary.id)
                            && provider.serves(&summary, &type_name)
                        {
                            summaries.insert(summary.id.clone(), summary);
                        }
                    }
                }
                Err(error) if error.type_uri() == CoreProblem::NotFound.type_uri() => {
                    for id in &group {
                        match provider
                            .summarize(&context, scope, std::slice::from_ref(id))
                            .await
                        {
                            Ok(found) => {
                                for summary in found {
                                    if summary.id == *id && provider.serves(&summary, &type_name) {
                                        summaries.insert(summary.id.clone(), summary);
                                    }
                                }
                            }
                            Err(error) if error.type_uri() == CoreProblem::NotFound.type_uri() => {}
                            Err(error) => return Err(error),
                        }
                    }
                }
                Err(error) => return Err(error),
            }
        }
        Ok(ids
            .iter()
            .filter_map(|id| summaries.get(id).cloned())
            .collect())
    }

    /// Queues `doc` for the drain, replacing a queued row as D3's merge rule says;
    /// `refresh` marks a reindex submission, which also replaces an equal revision. A document
    /// in a collection of a type that its source does not name is found by nobody, and
    /// submitting it is no error.
    ///
    /// # Errors
    ///
    /// [`SearchError::InvalidDocument`] when no source declares the document's type or
    /// the document breaks the contract, and [`SearchError::Storage`] when the queue
    /// cannot be written.
    pub async fn submit(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        doc: IndexDocument,
        refresh: bool,
    ) -> Result<(), SearchError> {
        let kind = format!("{}/{}", doc.id.module(), doc.id.type_name());
        let Some(spaces) = self.sources.get(&kind) else {
            return Err(SearchError::InvalidDocument(format!(
                "no search source declares `{kind}`"
            )));
        };
        doc.validate(doc.id.module(), spaces)?;
        let types = self.audiences.get(&kind).map_or(&[][..], Vec::as_slice);
        if !doc.check_audience(types)? {
            // An index run deletes what it did not submit, so it only passes the object over.
            // A write removes what an older revision left, up to the revision before this one:
            // a run that names the type later can then still index the object as it is.
            return if refresh {
                Ok(())
            } else {
                self.submit_remove(tx, &doc.id, doc.revision.saturating_sub(1).max(0))
                    .await
            };
        }
        let stored = StoredDocument::from(&doc);
        let json = serde_json::to_value(&stored)
            .map_err(|error| SearchError::Storage(error.to_string()))?;
        self.queue(
            tx,
            Submission {
                kind: &kind,
                object: doc.id.uuid(),
                revision: doc.revision,
                op: "upsert",
                refresh,
                doc: Some(json),
                audience: doc.audience.as_ref(),
            },
        )
        .await
    }

    /// Queues the removal of `id` at `revision`.
    ///
    /// # Errors
    ///
    /// [`SearchError::InvalidDocument`] for a negative revision,
    /// [`SearchError::Storage`] when the queue cannot be written.
    pub async fn submit_remove(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        id: &GlobalId,
        revision: i64,
    ) -> Result<(), SearchError> {
        if revision < 0 {
            return Err(SearchError::InvalidDocument(
                "the revision must not be negative".to_owned(),
            ));
        }
        let kind = format!("{}/{}", id.module(), id.type_name());
        self.queue(
            tx,
            Submission {
                kind: &kind,
                object: id.uuid(),
                revision,
                op: "delete",
                refresh: false,
                doc: None,
                audience: None,
            },
        )
        .await
    }

    /// Queues the removal of an object whose `deleted` event arrived, at
    /// `i64::MAX` so a late submission can never resurrect it. Types no source
    /// declares are ignored.
    ///
    /// # Errors
    ///
    /// [`SearchError::Storage`] when the queue cannot be written.
    pub(crate) async fn remove_from_event(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        id: &GlobalId,
    ) -> Result<(), SearchError> {
        let kind = format!("{}/{}", id.module(), id.type_name());
        if !self.sources.contains_key(&kind) {
            return Ok(());
        }
        self.queue(
            tx,
            Submission {
                kind: &kind,
                object: id.uuid(),
                revision: i64::MAX,
                op: "delete",
                refresh: false,
                doc: None,
                audience: None,
            },
        )
        .await
    }

    /// Deletes the household's tombstones older than `[search] tombstone_days`, except those
    /// of collections, which stay until the collection is restored.
    pub(crate) async fn purge_tombstones(&self, ctx: &JobCtx) -> JobOutcome {
        let Some(household) = ctx.household() else {
            return JobOutcome::Permanent {
                code: error_code("payload-invalid"),
            };
        };
        let Some(scope) = ctx.scope() else {
            return JobOutcome::Permanent {
                code: error_code("payload-invalid"),
            };
        };
        let mut tx = match self.tx_source.begin(&scope).await {
            Ok(tx) => tx,
            Err(problem) => {
                tracing::warn!(problem = ?problem, "purging search tombstones failed");
                return JobOutcome::Retry {
                    after: None,
                    code: error_code("database-error"),
                };
            }
        };
        let purged = sqlx::query(
            "DELETE FROM core.search_tombstones \
             WHERE household_id = $1 AND NOT collection AND deleted_at < now() - make_interval(days => $2)",
        )
        .bind(household)
        .bind(i32::try_from(self.config.tombstone_days).unwrap_or(i32::MAX))
        .execute(tx.conn())
        .await;
        if let Err(error) = purged {
            tracing::warn!(%error, "purging search tombstones failed");
            return JobOutcome::Retry {
                after: None,
                code: error_code("database-error"),
            };
        }
        if let Err(error) = ctx.complete_in(&mut tx).await {
            tracing::warn!(%error, "completing the search tombstone purge failed");
            return JobOutcome::Retry {
                after: None,
                code: error_code("database-error"),
            };
        }
        match tx.commit().await {
            Ok(()) => JobOutcome::Done,
            Err(problem) => {
                tracing::warn!(problem = ?problem, "committing the search tombstone purge failed");
                JobOutcome::Retry {
                    after: None,
                    code: error_code("database-error"),
                }
            }
        }
    }

    /// The merge of D3.1: a delete wins at equal or higher revision, a queued delete
    /// only yields to a higher upsert, a refresh replaces an equal upsert, and any other
    /// upsert must be higher. A refresh takes over the turn of a waiting change, and becomes a
    /// refresh only when its revision is indexed already: otherwise the row is written anyway,
    /// and [`claim`] would put it behind a whole rebuild. For the same reason a change replaces
    /// an equal refresh whose revision is not indexed. For a source with an audience, a removed
    /// document and one with another audience end with the caller's transaction.
    async fn queue(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        submission: Submission<'_>,
    ) -> Result<(), SearchError> {
        let Submission {
            kind,
            object,
            revision,
            op,
            refresh,
            doc,
            audience,
        } = submission;
        let household = tx.household();
        let audience_kind = audience.map(|id| format!("{}/{}", id.module(), id.type_name()));
        let audience_id = audience.map(GlobalId::uuid);
        // The second one waits for a transaction that removes or restores the collection.
        sqlx::query(
            "SELECT pg_advisory_xact_lock_shared(hashtextextended($1, 0)), \
                    pg_advisory_xact_lock_shared(hashtextextended($2, 0))",
        )
        .bind(format!("core.search-index:{household}"))
        .bind(audience.map(|collection| crate::audience::lock(household, collection)))
        .execute(tx.conn())
        .await
        .map_err(storage)?;
        // The drain skips rows of modules the household disabled, so they stay queued. The
        // enqueue comes before the row: it takes a lock until the transaction ends, and a
        // rebuild submits a whole page with it. In the other order, a change that holds its
        // row and waits for the lock deadlocks with a page that reaches the same object.
        self.jobs
            .enqueue(tx, drain_request())
            .await
            .map_err(|error| SearchError::Storage(error.to_string()))?;
        sqlx::query(
            "INSERT INTO core.search_pending AS p \
               (household_id, object_id, kind, revision, op, refresh, doc, \
                audience_kind, audience_id) \
             VALUES ($1, $2, $3, $4, $5, $6, $7::jsonb, $8, $9) \
             ON CONFLICT (household_id, object_id) DO UPDATE SET \
               kind = excluded.kind, revision = excluded.revision, op = excluded.op, \
               refresh = excluded.refresh AND (p.refresh OR EXISTS ( \
                 SELECT FROM core.search_documents d \
                 WHERE d.household_id = p.household_id AND d.object_id = p.object_id \
                   AND d.revision >= excluded.revision)), \
               doc = excluded.doc, \
               queued_at = CASE WHEN excluded.refresh THEN p.queued_at ELSE now() END, \
               audience_kind = excluded.audience_kind, audience_id = excluded.audience_id \
             WHERE CASE \
               WHEN excluded.op = 'delete' THEN excluded.revision >= p.revision \
               WHEN p.op = 'delete'          THEN excluded.revision >  p.revision \
               WHEN excluded.refresh         THEN excluded.revision >= p.revision \
               ELSE                               excluded.revision >  p.revision \
                 OR (excluded.revision = p.revision AND p.refresh AND NOT EXISTS ( \
                   SELECT FROM core.search_documents d \
                   WHERE d.household_id = p.household_id AND d.object_id = p.object_id \
                     AND d.revision >= excluded.revision)) \
             END",
        )
        .bind(household)
        .bind(object)
        .bind(kind)
        .bind(revision)
        .bind(op)
        .bind(refresh)
        .bind(doc)
        .bind(&audience_kind)
        .bind(audience_id)
        .execute(tx.conn())
        .await
        .map_err(storage)?;
        if self.audiences.contains_key(kind) {
            // Seconds until the queue runs are too long for a document whose readers change.
            // This is a statement of its own on purpose: the one before it waited for a drain
            // that was writing the document, and only a later one sees what the drain wrote.
            sqlx::query(
                "DELETE FROM core.search_documents \
                 WHERE household_id = $1 AND object_id = $2 \
                   AND ($3 = 'delete' OR (revision <= $4 \
                        AND (audience_kind, audience_id) IS DISTINCT FROM ($5, $6)))",
            )
            .bind(household)
            .bind(object)
            .bind(op)
            .bind(revision)
            .bind(audience_kind)
            .bind(audience_id)
            .execute(tx.conn())
            .await
            .map_err(storage)?;
        }
        Ok(())
    }

    /// Applies the household's queue until it is empty, or for one turn: the rest is left
    /// to a new job, so that households with less to index get the place in between.
    ///
    /// # Errors
    ///
    /// Never; a failure becomes a retry of the job.
    pub async fn drain(&self, ctx: JobCtx) -> JobOutcome {
        for _ in 0..BATCHES_PER_TURN {
            match self.drain_batch(&ctx, true).await {
                Ok(Progress::More) => {}
                Ok(Progress::Done) => return JobOutcome::Done,
                Ok(Progress::Failed) => {
                    return JobOutcome::Retry {
                        after: None,
                        code: error_code("index-failed"),
                    };
                }
                Err(error) => {
                    tracing::warn!(%error, "draining the search queue failed");
                    return JobOutcome::Retry {
                        after: None,
                        code: error_code("database-error"),
                    };
                }
            }
        }
        match self.leave_the_rest(&ctx).await {
            Ok(()) => JobOutcome::Done,
            Err(error) => {
                tracing::warn!(%error, "leaving the search queue to the next job failed");
                JobOutcome::Retry {
                    after: None,
                    code: error_code("database-error"),
                }
            }
        }
    }

    /// Ends the job and enqueues the next one in the same transaction, so that a server
    /// that stops here leaves one of the two.
    async fn leave_the_rest(&self, ctx: &JobCtx) -> Result<(), String> {
        let scope = ctx
            .scope()
            .ok_or("the search drain is not a household job")?;
        let mut tx = self.tx_source.begin(&scope).await.map_err(db_problem)?;
        self.jobs
            .enqueue(&mut tx, drain_request())
            .await
            .map_err(|error| error.to_string())?;
        ctx.complete_in(&mut tx)
            .await
            .map_err(|error| error.to_string())?;
        tx.commit().await.map_err(db_problem)
    }

    /// One batch transaction: read the generation, claim rows, apply each in a savepoint,
    /// and optionally complete the job under the exclusive lock once nothing remains.
    pub(crate) async fn drain_batch(
        &self,
        ctx: &JobCtx,
        complete_job: bool,
    ) -> Result<Progress, String> {
        let scope = ctx
            .scope()
            .ok_or("the search drain is not a household job")?;
        let mut tx = self
            .tx_source
            .begin(&scope)
            .await
            .map_err(|problem| format!("{problem:?}"))?;
        let household = tx.household();
        let (generation, household_lang) = self.generation(&mut tx).await.map_err(db_error)?;
        let disabled = self.disabled_modules(&mut tx).await.map_err(db_error)?;
        let rows = claim(&mut tx, household, &disabled)
            .await
            .map_err(db_error)?;
        if rows.is_empty() {
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(format!("core.search-index:{household}"))
                .execute(tx.conn())
                .await
                .map_err(db_error)?;
            let remaining: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM core.search_pending \
                 WHERE household_id = $1 AND split_part(kind, '/', 1) <> ALL($2)",
            )
            .bind(household)
            .bind(&disabled)
            .fetch_one(tx.conn())
            .await
            .map_err(db_error)?;
            if remaining == 0 {
                if complete_job {
                    ctx.complete_in(&mut tx)
                        .await
                        .map_err(|error| error.to_string())?;
                }
                tx.commit().await.map_err(db_problem)?;
                return Ok(Progress::Done);
            }
            tx.commit().await.map_err(db_problem)?;
            return Ok(Progress::More);
        }

        let mut failed = false;
        for row in rows {
            match apply_row(&mut tx, &row, generation, &household_lang).await {
                Ok(()) => {}
                Err(error) => {
                    failed = true;
                    self.failures.inc();
                    tracing::warn!(
                        object = %row.object_id,
                        kind = %row.kind,
                        revision = row.revision,
                        %error,
                        "search index row failed"
                    );
                }
            }
        }
        tx.commit().await.map_err(db_problem)?;
        Ok(if failed {
            Progress::Failed
        } else {
            Progress::More
        })
    }

    /// The household's generation and language, created at their defaults on first use;
    /// `FOR SHARE` conflicts with a reindex's bump, so a batch commits before `G` exists
    /// or reads a `G` that already covers its writes.
    pub(crate) async fn generation(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
    ) -> Result<(i64, String), sqlx::Error> {
        self.read_settings(
            tx,
            "SELECT generation, lang::text FROM core.search_settings \
             WHERE household_id = $1 FOR SHARE",
        )
        .await
    }

    /// The same read, holding the settings row exclusively. A transaction that needs the
    /// row exclusively takes it so from the start: two that read it shared and then asked
    /// for it exclusively would each wait for the other's share.
    pub(crate) async fn generation_exclusive(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
    ) -> Result<(i64, String), sqlx::Error> {
        self.read_settings(
            tx,
            "SELECT generation, lang::text FROM core.search_settings \
             WHERE household_id = $1 FOR UPDATE",
        )
        .await
    }

    async fn read_settings(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        select: &'static str,
    ) -> Result<(i64, String), sqlx::Error> {
        sqlx::query(
            "INSERT INTO core.search_settings (household_id) VALUES ($1) \
             ON CONFLICT (household_id) DO NOTHING",
        )
        .bind(tx.household())
        .execute(tx.conn())
        .await?;
        sqlx::query_as(select)
            .bind(tx.household())
            .fetch_one(tx.conn())
            .await
    }

    /// The modules the household disabled: those off by default unless turned on, and
    /// those turned off.
    pub(crate) async fn disabled_modules(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
    ) -> Result<Vec<String>, sqlx::Error> {
        let mut disabled: Vec<String> = self
            .registry
            .default_off_modules()
            .map(str::to_owned)
            .collect();
        let overrides: Vec<(String, bool)> = sqlx::query_as(
            "SELECT module_id, enabled FROM core.household_modules WHERE household_id = $1",
        )
        .bind(tx.household())
        .fetch_all(tx.conn())
        .await?;
        for (module, enabled) in overrides {
            if enabled {
                disabled.retain(|candidate| candidate != &module);
            } else if !disabled.contains(&module) {
                disabled.push(module);
            }
        }
        Ok(disabled)
    }
}

/// The household's next drain; one that waits already takes its place.
fn drain_request() -> EnqueueRequest {
    EnqueueRequest::new(SEARCH_INDEX_JOB, "{}").dedup_key("drain")
}

/// What a drain batch did.
pub(crate) enum Progress {
    /// Rows were applied, or others remain.
    More,
    /// Nothing remains; the caller may finish its job.
    Done,
    /// At least one row failed and stays queued for the next attempt.
    Failed,
}

/// One row to merge into `core.search_pending`.
struct Submission<'a> {
    kind: &'a str,
    object: Uuid,
    revision: i64,
    op: &'static str,
    refresh: bool,
    doc: Option<serde_json::Value>,
    audience: Option<&'a GlobalId>,
}

/// One claimed pending row.
#[derive(sqlx::FromRow)]
pub(crate) struct PendingRow {
    pub(crate) object_id: Uuid,
    pub(crate) kind: String,
    pub(crate) revision: i64,
    pub(crate) op: String,
    pub(crate) refresh: bool,
    pub(crate) doc: Option<serde_json::Value>,
    pub(crate) audience_kind: Option<String>,
    pub(crate) audience_id: Option<Uuid>,
}

/// Claims up to [`BATCH`] rows of enabled modules, skipping rows another drain holds. What
/// people changed goes before the documents of a reindex, which can be thousands.
pub(crate) async fn claim(
    tx: &mut stube_sdk::HouseholdTx,
    household: HouseholdId,
    disabled: &[String],
) -> Result<Vec<PendingRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT object_id, kind, revision, op, refresh, doc, audience_kind, audience_id \
         FROM core.search_pending \
         WHERE household_id = $1 AND split_part(kind, '/', 1) <> ALL($2) \
         ORDER BY refresh, queued_at, object_id \
         FOR UPDATE SKIP LOCKED LIMIT $3",
    )
    .bind(household)
    .bind(disabled)
    .bind(BATCH)
    .fetch_all(tx.conn())
    .await
}

/// Applies one row in a savepoint: a failed row leaves the batch's other writes and the
/// row itself for the next attempt. A `tsvector` size error is retried with a truncated
/// body.
pub(crate) async fn apply_row(
    tx: &mut stube_sdk::HouseholdTx,
    row: &PendingRow,
    generation: i64,
    household_lang: &str,
) -> Result<(), String> {
    let document = match (&row.doc, row.op.as_str()) {
        (_, "delete") => None,
        (Some(doc), _) => Some(
            serde_json::from_value::<StoredDocument>(doc.clone())
                .map_err(|error| error.to_string())?,
        ),
        (None, _) => return Err("an upsert row carries no document".to_owned()),
    };
    sqlx::query("SAVEPOINT stube_search_row")
        .execute(tx.conn())
        .await
        .map_err(db_error)?;
    let result = apply(tx, row, document.as_ref(), generation, household_lang).await;
    let result = match result {
        Err(error)
            if too_big(&error)
                && document
                    .as_ref()
                    .is_some_and(|doc| doc.body.len() > TRUNCATED_BODY) =>
        {
            sqlx::query("ROLLBACK TO SAVEPOINT stube_search_row")
                .execute(tx.conn())
                .await
                .map_err(db_error)?;
            sqlx::query("SAVEPOINT stube_search_row")
                .execute(tx.conn())
                .await
                .map_err(db_error)?;
            let truncated = document.as_ref().map(|doc| StoredDocument {
                body: truncate_utf8(&doc.body).to_owned(),
                ..doc.clone()
            });
            apply(tx, row, truncated.as_ref(), generation, household_lang).await
        }
        other => other,
    };
    match result {
        Ok(()) => {
            sqlx::query("RELEASE SAVEPOINT stube_search_row")
                .execute(tx.conn())
                .await
                .map_err(db_error)?;
            Ok(())
        }
        Err(error) => {
            let _ = sqlx::query("ROLLBACK TO SAVEPOINT stube_search_row")
                .execute(tx.conn())
                .await;
            Err(error.to_string())
        }
    }
}

/// The D3.2 rules for one row inside its savepoint.
async fn apply(
    tx: &mut stube_sdk::HouseholdTx,
    row: &PendingRow,
    document: Option<&StoredDocument>,
    generation: i64,
    household_lang: &str,
) -> Result<(), sqlx::Error> {
    let tombstone: Option<i64> = sqlx::query_scalar(
        "SELECT revision FROM core.search_tombstones WHERE household_id = $1 AND object_id = $2",
    )
    .bind(tx.household())
    .bind(row.object_id)
    .fetch_optional(tx.conn())
    .await?;
    if tombstone.is_some_and(|removed| removed >= row.revision) {
        return delete_pending(tx, row.object_id).await;
    }
    match document {
        Some(document) => apply_upsert(tx, row, document, generation, household_lang).await,
        None => apply_delete(tx, row).await,
    }
}

/// A delete removes the document with its embeddings and tombstones the revision, so a
/// later submission at or below it stays out.
async fn apply_delete(
    tx: &mut stube_sdk::HouseholdTx,
    row: &PendingRow,
) -> Result<(), sqlx::Error> {
    let household = tx.household();
    sqlx::query("DELETE FROM core.search_documents WHERE household_id = $1 AND object_id = $2")
        .bind(household)
        .bind(row.object_id)
        .execute(tx.conn())
        .await?;
    sqlx::query(
        "INSERT INTO core.search_tombstones AS t (household_id, object_id, revision, kind) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (household_id, object_id) DO UPDATE SET \
           revision = greatest(t.revision, excluded.revision), kind = excluded.kind, \
           deleted_at = now()",
    )
    .bind(household)
    .bind(row.object_id)
    .bind(row.revision)
    .bind(&row.kind)
    .execute(tx.conn())
    .await?;
    delete_pending(tx, row.object_id).await
}

/// An upsert rewrites a missing document, a newer revision or an equal refresh; any
/// other revision only marks the document live at this generation.
async fn apply_upsert(
    tx: &mut stube_sdk::HouseholdTx,
    row: &PendingRow,
    document: &StoredDocument,
    generation: i64,
    household_lang: &str,
) -> Result<(), sqlx::Error> {
    let household = tx.household();
    if let Some(collection) = row.audience_id
        && crate::audience::is_removed(tx, collection).await?
    {
        return delete_pending(tx, row.object_id).await;
    }
    let existing: Option<i64> = sqlx::query_scalar(
        "SELECT revision FROM core.search_documents WHERE household_id = $1 AND object_id = $2",
    )
    .bind(household)
    .bind(row.object_id)
    .fetch_optional(tx.conn())
    .await?;
    let rewrite = match existing {
        None => true,
        Some(indexed) => row.revision > indexed || (row.revision == indexed && row.refresh),
    };
    if !rewrite {
        sqlx::query(
            "UPDATE core.search_documents SET generation = $3 \
             WHERE household_id = $1 AND object_id = $2",
        )
        .bind(household)
        .bind(row.object_id)
        .bind(generation)
        .execute(tx.conn())
        .await?;
        return delete_pending(tx, row.object_id).await;
    }

    let config = language::configuration(document.language.as_deref(), household_lang);
    sqlx::query(
        "INSERT INTO core.search_documents \
           (household_id, object_id, kind, revision, title, body, lang, facets, created_at, \
            updated_at, generation, tsv, fold, audience_kind, audience_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7::regconfig, $8::jsonb, $9, $10, $11, \
           core.search_tsv3($7::regconfig, $5, $6), $12, $13, $14) \
         ON CONFLICT (household_id, object_id) DO UPDATE SET \
           kind = excluded.kind, revision = excluded.revision, title = excluded.title, \
           body = excluded.body, lang = excluded.lang, facets = excluded.facets, \
           created_at = excluded.created_at, updated_at = excluded.updated_at, \
           generation = excluded.generation, tsv = excluded.tsv, fold = excluded.fold, \
           audience_kind = excluded.audience_kind, audience_id = excluded.audience_id",
    )
    .bind(household)
    .bind(row.object_id)
    .bind(&row.kind)
    .bind(row.revision)
    .bind(&document.title)
    .bind(&document.body)
    .bind(&config)
    .bind(
        serde_json::to_value(&document.facets)
            .map_err(|error| sqlx::Error::Encode(Box::new(error)))?,
    )
    .bind(document.created_at)
    .bind(document.updated_at)
    .bind(generation)
    .bind(INDEX_FOLD)
    .bind(&row.audience_kind)
    .bind(row.audience_id)
    .execute(tx.conn())
    .await?;

    sqlx::query("DELETE FROM core.search_embeddings WHERE household_id = $1 AND object_id = $2")
        .bind(household)
        .bind(row.object_id)
        .execute(tx.conn())
        .await?;
    for embedding in &document.embeddings {
        sqlx::query(
            "INSERT INTO core.search_embeddings (household_id, object_id, space, embedding) \
             VALUES ($1, $2, $3, $4::vector)",
        )
        .bind(household)
        .bind(row.object_id)
        .bind(&embedding.space)
        .bind(embedding.literal())
        .execute(tx.conn())
        .await?;
    }
    delete_pending(tx, row.object_id).await
}

async fn delete_pending(tx: &mut stube_sdk::HouseholdTx, object: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM core.search_pending WHERE household_id = $1 AND object_id = $2")
        .bind(tx.household())
        .bind(object)
        .execute(tx.conn())
        .await?;
    Ok(())
}

impl Search for SearchService {
    fn index<'a>(
        &'a self,
        tx: &'a mut stube_sdk::HouseholdTx,
        doc: IndexDocument,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(self.submit(tx, doc, false))
    }

    fn refresh<'a>(
        &'a self,
        tx: &'a mut stube_sdk::HouseholdTx,
        doc: IndexDocument,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(self.submit(tx, doc, true))
    }

    fn remove<'a>(
        &'a self,
        tx: &'a mut stube_sdk::HouseholdTx,
        id: &'a GlobalId,
        revision: i64,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(self.submit_remove(tx, id, revision))
    }

    fn remove_audience<'a>(
        &'a self,
        tx: &'a mut stube_sdk::HouseholdTx,
        collection: &'a GlobalId,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(async move {
            crate::audience::remove(tx, collection)
                .await
                .map_err(storage)
        })
    }

    fn restore_audience<'a>(
        &'a self,
        tx: &'a mut stube_sdk::HouseholdTx,
        collection: &'a GlobalId,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(async move {
            crate::audience::restore(tx, collection)
                .await
                .map_err(storage)
        })
    }

    fn query<'a>(
        &'a self,
        principal: &'a Principal,
        query: SearchQuery,
    ) -> BoxFuture<'a, Result<SearchPage, Problem>> {
        Box::pin(self.execute_query(principal, query))
    }
}

/// The `core.search-index` handler: it drains with the service in the handle.
#[derive(Debug)]
pub struct DrainJob(ApiHandle);

impl JobHandler for DrainJob {
    fn run(&self, ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Some(service) = handle.get() else {
                return JobOutcome::Retry {
                    after: Some(Duration::from_millis(500)),
                    code: error_code("not-ready"),
                };
            };
            service.drain(ctx).await
        })
    }
}

pub(crate) fn drain_kind(handle: &ApiHandle) -> JobKind {
    JobKind::new(SEARCH_INDEX_JOB, Arc::new(DrainJob(handle.clone())))
        .queue(QUEUE)
        .lease(Duration::from_secs(300))
}

/// Contributes the drain job kind.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut stube_sdk::Contributions) -> Result<(), stube_sdk::ModuleError> + Send + Sync + 'static
{
    let handle = handle.clone();
    move |contributions| {
        contributions.add(drain_kind(&handle));
        crate::activity::contribute(contributions);
        crate::lifecycle::contribute(&handle, contributions);
        crate::delete::contribute(&handle, contributions);
        crate::refold::contribute(&handle, contributions);
        crate::versions::contribute(&handle, contributions);
        crate::purge::contribute(&handle, contributions);
        crate::reindex::contribute(&handle, contributions);
        Ok(())
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(storage)`, which passes the error by value"
)]
fn storage(error: sqlx::Error) -> SearchError {
    stube_sdk::database::note(&error);
    SearchError::Storage(error.to_string())
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(db_error)`, which passes the error by value"
)]
fn db_error(error: sqlx::Error) -> String {
    stube_sdk::database::note(&error);
    error.to_string()
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(db_problem)`, which passes the error by value"
)]
fn db_problem(problem: Problem) -> String {
    format!("{problem:?}")
}

pub(crate) fn error_code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

fn global_id(candidate: &Candidate) -> Option<GlobalId> {
    let (module, type_name) = candidate.kind.split_once('/')?;
    GlobalId::from_parts(module, type_name, candidate.object_id).ok()
}

/// Whether PostgreSQL refused a text value as too large for a `tsvector`.
pub(crate) fn too_big(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::code)
        .is_some_and(|code| code == "54000")
}

/// `body` cut to `TRUNCATED_BODY` bytes on a character boundary.
fn truncate_utf8(body: &str) -> &str {
    let mut end = TRUNCATED_BODY.min(body.len());
    while !body.is_char_boundary(end) {
        end -= 1;
    }
    &body[..end]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};

    use stube_db::Db;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_sdk::authz::{AuthzTypeDef, ListedObjects};
    use stube_sdk::contributions::{self, Validators};
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics};
    use stube_sdk::jobs::{JobControl, JobError, JobId, JobKind};
    use stube_sdk::sealer::{DerivedKey, SealError, Sealer};
    use stube_sdk::search::{DocumentPage, DocumentSource, EmbeddingSpace, SearchSource};
    use stube_sdk::{
        BoxFuture, Capability, Contributions, HouseholdTx, Jti, Manifest, Module, ModuleError,
        ModulesConfig, Principal, PrincipalKind, Problem, Registry, Scopes, TxScope,
    };
    use time::OffsetDateTime;

    use super::*;
    use crate::testing::TimingEvent;

    const MODULE: &str = "notes";

    /// A source whose documents no test reindexes.
    struct NoDocuments;

    impl DocumentSource for NoDocuments {
        fn page<'a>(
            &'a self,
            _scope: &'a TxScope,
            _cursor: Option<String>,
        ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
            Box::pin(async { Ok(DocumentPage::new(Vec::new(), None)) })
        }
    }

    /// The ids each `resolve` call received, one entry per call.
    type ResolvedLog = Arc<Mutex<Vec<Vec<Uuid>>>>;

    /// A resolver for `notes/note` that omits the objects in `missing` and records the
    /// ids it is asked for.
    struct NoteResolver {
        missing: Arc<BTreeSet<Uuid>>,
        resolved: ResolvedLog,
    }

    impl ObjectResolver for NoteResolver {
        fn object_type(&self) -> &'static str {
            "notes/note"
        }

        fn resolve<'a>(
            &'a self,
            _ctx: &'a ModuleCtx,
            _scope: &'a TxScope,
            ids: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
            let missing = self.missing.clone();
            self.resolved
                .lock()
                .unwrap()
                .push(ids.iter().map(GlobalId::uuid).collect());
            let summaries = ids
                .iter()
                .filter(|id| !missing.contains(&id.uuid()))
                .map(|id| {
                    ObjectSummary::new(
                        id.clone(),
                        "notes/note",
                        format!("Note {}", id.uuid()),
                        "note",
                        at(),
                        format!("/notes/{}", id.uuid()),
                    )
                })
                .collect();
            Box::pin(async move { Ok(summaries) })
        }
    }

    /// A module that declares the `notes/note` search source and resolver.
    struct Notes {
        missing: Arc<BTreeSet<Uuid>>,
        resolved: ResolvedLog,
    }

    impl Notes {
        fn new(missing: BTreeSet<Uuid>) -> Self {
            Self::recording(missing, ResolvedLog::default())
        }

        fn recording(missing: BTreeSet<Uuid>, resolved: ResolvedLog) -> Self {
            Self {
                missing: Arc::new(missing),
                resolved,
            }
        }
    }

    impl Module for Notes {
        fn manifest(&self) -> Manifest {
            Manifest::new(MODULE, "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Search, Capability::Authz])
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(
                SearchSource::new("notes/note", Arc::new(NoDocuments)).space(EmbeddingSpace::new(
                    "clip-vit-b32",
                    4,
                    0.3,
                )),
            );
            c.add(
                AuthzTypeDef::new("note")
                    .permission("view", Vec::<&str>::new())
                    .visibility("view"),
            );
            c.add::<Box<dyn ObjectResolver>>(Box::new(NoteResolver {
                missing: self.missing.clone(),
                resolved: self.resolved.clone(),
            }));
            Ok(())
        }
    }

    /// The handler the submission tests never run.
    #[derive(Debug)]
    struct Noop;

    impl JobHandler for Noop {
        fn run(&self, _ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
            Box::pin(async { JobOutcome::Done })
        }
    }

    /// A job control that never cancels and completes without the job row.
    #[derive(Debug)]
    struct Control;

    impl JobControl for Control {
        fn cancelled(&self) -> BoxFuture<'static, ()> {
            Box::pin(std::future::pending())
        }

        fn complete_in<'a>(
            &'a self,
            _tx: &'a mut HouseholdTx,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }
    }

    /// The contributions of the fake `notes` module, omitting `missing` from resolution.
    fn contributions(missing: BTreeSet<Uuid>) -> AllContributions {
        recording_contributions(missing, ResolvedLog::default())
    }

    /// Like `contributions`, logging the ids each resolver call receives in `resolved`.
    fn recording_contributions(missing: BTreeSet<Uuid>, resolved: ResolvedLog) -> AllContributions {
        let mut registry = Registry::default();
        registry
            .register(Box::new(Notes::recording(missing, resolved)))
            .unwrap();
        registry.provide(Capability::Search);
        registry.provide(Capability::Authz);
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let mut validators = Validators::new();
        stube_authz::AuthzTypeValidator::register(&mut validators).unwrap();
        contributions::collect(&order, &validators)
            .unwrap()
            .contributions
    }

    fn at() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap()
    }

    fn at_seconds(seconds: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_700_000_000 + seconds).unwrap()
    }

    fn object(value: u128) -> Uuid {
        Uuid::parse_str(&format!("00000000-0000-7000-8000-{value:012x}")).unwrap()
    }

    fn note(object: Uuid, revision: i64, title: &str) -> IndexDocument {
        let id = GlobalId::from_parts(MODULE, "note", object).unwrap();
        IndexDocument::new(id, revision, title, "body", at(), at())
    }

    /// A sealer the query tests never use.
    struct NoSealer;

    impl Sealer for NoSealer {
        fn seal(
            &self,
            _purpose: &str,
            _context: &[u8],
            _plaintext: &[u8],
        ) -> Result<Vec<u8>, SealError> {
            unreachable!("the query tests do not seal")
        }

        fn open(
            &self,
            _purpose: &str,
            _context: &[u8],
            _sealed: &[u8],
        ) -> Result<Vec<u8>, SealError> {
            unreachable!("the query tests do not open")
        }

        fn derive(&self, _purpose: &str, _context: &[u8]) -> DerivedKey {
            unreachable!("the query tests do not derive")
        }
    }

    /// Registers the fake module context the resolver receives.
    fn register_query_context(service: &SearchService) {
        let manifest = Notes::new(BTreeSet::new()).manifest();
        let ctx = ModuleCtxBuilder::new(
            &manifest,
            serde_json::Value::Null,
            ModuleMetrics::new(MODULE, Arc::new(SharedMetrics::default())),
        )
        .service::<()>(Capability::Search, Arc::new(()))
        .service::<()>(Capability::Authz, Arc::new(()))
        .sealer(Arc::new(NoSealer))
        .household_modules(Arc::new(crate::testing::EnabledModules::with_ids(&[
            MODULE,
        ])))
        .cursors(Arc::new(crate::testing::TokenCursors::default()))
        .build()
        .unwrap();
        service.register_context(&ctx);
    }

    struct Fixture {
        test_db: TestDb,
        service: Arc<SearchService>,
        household: HouseholdId,
        authz: Arc<crate::testing::Grants>,
        principal: Principal,
    }

    impl Fixture {
        async fn new() -> Self {
            Self::with_contributions(contributions(BTreeSet::new())).await
        }

        async fn with_contributions(contributions: AllContributions) -> Self {
            let config = SearchConfig {
                post_filter_floor_ms: 0,
                ..SearchConfig::default()
            };
            Self::with_config(config, contributions).await
        }

        async fn with_config(config: SearchConfig, contributions: AllContributions) -> Self {
            let authz = Arc::new(crate::testing::Grants::default());
            let test_db = TestDb::with_max_connections(5).await.unwrap();
            migrate(
                test_db.db(),
                &[
                    stube_db::core_migrations(),
                    stube_jobs::migrations(),
                    crate::migrations(),
                ],
            )
            .await
            .unwrap();
            let household = Households::new(test_db.db().clone())
                .create("home")
                .await
                .unwrap()
                .id;
            let contributions = Arc::new(contributions);
            let mut registry = KindRegistry::from_contributions(&contributions, |_| true);
            registry.register(
                CORE_ID,
                JobKind::new(SEARCH_INDEX_JOB, Arc::new(Noop)).lease(Duration::from_secs(30)),
            );
            let registry = Arc::new(registry);
            let service = Arc::new(
                SearchService::new(
                    test_db.db().clone(),
                    registry,
                    &contributions,
                    &SharedMetrics::default(),
                    &config,
                    authz.clone(),
                    Arc::new(crate::testing::EnabledModules::for_sources(&contributions)),
                )
                .with_query_services(
                    contributions,
                    Arc::new(crate::testing::TokenCursors::default()),
                ),
            );
            let principal = Principal::mint(
                PrincipalKind::User,
                Jti::new("search-query-test"),
                ["core:read", "notes:read"].into_iter().collect::<Scopes>(),
            )
            .with_household_id(household);
            register_query_context(&service);
            Self {
                test_db,
                service,
                household,
                authz,
                principal,
            }
        }

        async fn search(&self, query: SearchQuery) -> SearchPage {
            self.service.query(&self.principal, query).await.unwrap()
        }

        /// Inserts an indexed row directly, as the drain would.
        async fn index_document(
            &self,
            object: Uuid,
            title: &str,
            updated_at: OffsetDateTime,
            facets: serde_json::Value,
        ) {
            let mut tx = self.begin().await;
            sqlx::query(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv) \
                 VALUES ($1, $2, 'notes/note', 1, $3, 'body', 'simple', $4, $5, $5, 1, \
                         to_tsvector('simple', $3 || ' body'))",
            )
            .bind(self.household)
            .bind(object)
            .bind(title)
            .bind(facets)
            .bind(updated_at)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        fn db(&self) -> &Db {
            self.test_db.db()
        }

        async fn begin(&self) -> HouseholdTx {
            self.service
                .tx_source
                .begin(&TxScope::for_job(self.household, SEARCH_INDEX_JOB))
                .await
                .unwrap()
        }

        /// Submits `note` in its own transaction and commits.
        async fn submit(
            &self,
            object: Uuid,
            revision: i64,
            title: &str,
            refresh: bool,
        ) -> Result<(), SearchError> {
            let mut tx = self.begin().await;
            let result = self
                .service
                .submit(&mut tx, note(object, revision, title), refresh)
                .await;
            tx.commit().await.unwrap();
            result
        }

        /// What a module does through `ctx.search()`, and the indexing after it.
        async fn refresh(&self, object: Uuid, revision: i64, title: &str) {
            let search: &dyn Search = self.service.as_ref();
            let mut tx = self.begin().await;
            let doc = note(object, revision, title);
            search.refresh(&mut tx, doc).await.unwrap();
            tx.commit().await.unwrap();
            assert_eq!(self.drain().await, JobOutcome::Done);
        }

        async fn remove(&self, object: Uuid, revision: i64) -> Result<(), SearchError> {
            let id = GlobalId::from_parts(MODULE, "note", object).unwrap();
            let mut tx = self.begin().await;
            let result = self.service.submit_remove(&mut tx, &id, revision).await;
            tx.commit().await.unwrap();
            result
        }

        /// Waits until a transaction in this database waits for an advisory lock.
        async fn waits_for_an_advisory_lock(&self) {
            let waiting = async {
                loop {
                    let mut tx = self.db().instance_tx().await.unwrap();
                    let waits: bool = sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM pg_locks l \
                           JOIN pg_database d ON d.oid = l.database \
                         WHERE d.datname = current_database() AND l.locktype = 'advisory' \
                           AND NOT l.granted)",
                    )
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
                    tx.commit().await.unwrap();
                    if waits {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            };
            tokio::time::timeout(Duration::from_secs(20), waiting)
                .await
                .expect("nothing waited for the lock");
        }

        /// The queued rows as `(revision, op, refresh)`.
        async fn pending(&self) -> Vec<(i64, String, bool)> {
            let mut tx = self.begin().await;
            let rows = sqlx::query_as(
                "SELECT revision, op, refresh FROM core.search_pending ORDER BY object_id",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            rows
        }

        async fn jobs(&self) -> i64 {
            let mut tx = self.begin().await;
            let count = sqlx::query_scalar("SELECT count(*) FROM core.jobs")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            count
        }

        /// `(revision, title, generation)` of the indexed document.
        async fn document(&self, object: Uuid) -> Option<(i64, String, i64)> {
            let mut tx = self.begin().await;
            let row = sqlx::query_as(
                "SELECT revision, title, generation FROM core.search_documents \
                 WHERE object_id = $1",
            )
            .bind(object)
            .fetch_optional(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            row
        }

        async fn drain(&self) -> JobOutcome {
            let ctx = JobCtx::new(
                JobId::new(),
                SEARCH_INDEX_JOB,
                Some(self.household),
                1,
                Arc::new(Control),
            );
            self.service.drain(ctx).await
        }
    }

    #[tokio::test]
    async fn rolled_back_transaction_queues_nothing() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        let mut tx = fixture.begin().await;
        fixture
            .service
            .submit(&mut tx, note(object, 1, "rolled back"), false)
            .await
            .unwrap();
        tx.rollback().await.unwrap();

        assert_eq!(fixture.pending().await, []);
        assert_eq!(fixture.jobs().await, 0);
    }

    #[tokio::test]
    async fn coalesces_to_highest_revision() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        for (revision, title) in [(1, "one"), (2, "two"), (3, "three")] {
            fixture
                .submit(object, revision, title, false)
                .await
                .unwrap();
        }

        assert_eq!(fixture.pending().await, [(3, "upsert".into(), false)]);
        let doc: Option<String> = {
            let mut tx = fixture.begin().await;
            let doc = sqlx::query_scalar("SELECT doc->>'title' FROM core.search_pending")
                .fetch_optional(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            doc
        };
        assert_eq!(doc.as_deref(), Some("three"));
    }

    #[tokio::test]
    async fn burst_enqueues_one_job() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.submit(object, 1, "one", false).await.unwrap();
        fixture.submit(object, 2, "two", false).await.unwrap();

        assert_eq!(fixture.jobs().await, 1);
    }

    #[tokio::test]
    async fn queued_delete_wins_over_equal_or_lower_upsert() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.submit(object, 5, "five", false).await.unwrap();
        fixture.remove(object, 5).await.unwrap();
        assert_eq!(fixture.pending().await, [(5, "delete".into(), false)]);

        fixture
            .submit(object, 5, "five again", false)
            .await
            .unwrap();
        fixture.submit(object, 4, "four", false).await.unwrap();
        assert_eq!(fixture.pending().await, [(5, "delete".into(), false)]);

        fixture.submit(object, 6, "six", false).await.unwrap();
        assert_eq!(fixture.pending().await, [(6, "upsert".into(), false)]);
    }

    #[tokio::test]
    async fn refresh_does_not_replace_newer_queued_upsert() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.submit(object, 5, "five", false).await.unwrap();
        fixture.submit(object, 4, "four", true).await.unwrap();
        assert_eq!(fixture.pending().await, [(5, "upsert".into(), false)]);

        // An equal one takes the place of the waiting change, and its turn.
        fixture.submit(object, 5, "five again", true).await.unwrap();
        assert_eq!(fixture.pending().await, [(5, "upsert".into(), false)]);
        fixture.drain().await;
        let (_, title, _) = fixture.document(object).await.unwrap();
        assert_eq!(title, "five again");
    }

    #[tokio::test]
    async fn remove_replaces_queued_upsert_at_equal_revision() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.submit(object, 7, "seven", false).await.unwrap();
        fixture.remove(object, 7).await.unwrap();

        assert_eq!(fixture.pending().await, [(7, "delete".into(), false)]);
    }

    #[tokio::test]
    async fn submits_only_declared_types() {
        let fixture = Fixture::new().await;
        let id = GlobalId::from_parts(MODULE, "folder", Uuid::now_v7()).unwrap();
        let mut tx = fixture.begin().await;

        let error = fixture
            .service
            .submit(
                &mut tx,
                IndexDocument::new(id, 1, "t", "b", at(), at()),
                false,
            )
            .await
            .unwrap_err();

        assert!(matches!(error, SearchError::InvalidDocument(_)), "{error}");
        tx.commit().await.unwrap();
        assert_eq!(fixture.pending().await, []);
    }

    #[tokio::test]
    async fn a_rebuild_gives_way_to_what_people_change() {
        let fixture = Fixture::new().await;
        for value in 1..=u128::try_from(BATCH).unwrap() {
            fixture
                .submit(object(value), 1, "rebuilt", true)
                .await
                .unwrap();
        }
        let (added, removed) = (Uuid::now_v7(), Uuid::now_v7());
        fixture.submit(added, 1, "just added", false).await.unwrap();
        fixture.remove(removed, 1).await.unwrap();

        let ctx = JobCtx::new(
            JobId::new(),
            SEARCH_INDEX_JOB,
            Some(fixture.household),
            1,
            Arc::new(Control),
        );
        fixture.service.drain_batch(&ctx, false).await.unwrap();

        assert!(fixture.document(added).await.is_some());
        let waiting = fixture.pending().await;
        assert_eq!(waiting, vec![(1, "upsert".to_owned(), true); 2]);
        assert_eq!(fixture.drain().await, JobOutcome::Done);
        assert!(fixture.document(object(200)).await.is_some());
    }

    #[tokio::test]
    async fn a_waiting_change_keeps_its_turn_when_a_rebuild_reaches_it() {
        let fixture = Fixture::new().await;
        for value in 1..=u128::try_from(BATCH).unwrap() + 1 {
            fixture
                .submit(object(value), 1, "rebuilt", true)
                .await
                .unwrap();
        }
        let (same, newer) = (Uuid::now_v7(), Uuid::now_v7());
        for (changed, revision) in [(same, 5), (newer, 6)] {
            fixture.submit(changed, 5, "changed", false).await.unwrap();
            fixture
                .submit(changed, revision, "rebuilt", true)
                .await
                .unwrap();
        }

        let ctx = JobCtx::new(
            JobId::new(),
            SEARCH_INDEX_JOB,
            Some(fixture.household),
            1,
            Arc::new(Control),
        );
        fixture.service.drain_batch(&ctx, false).await.unwrap();

        for (changed, expected) in [(same, 5), (newer, 6)] {
            let (revision, title, _) = fixture.document(changed).await.unwrap();
            assert_eq!((revision, title.as_str()), (expected, "rebuilt"));
        }
        assert_eq!(
            fixture.pending().await,
            vec![(1, "upsert".to_owned(), true); 3]
        );
    }

    #[tokio::test]
    async fn a_new_document_that_a_rebuild_read_first_does_not_wait_with_the_rebuild() {
        let fixture = Fixture::new().await;
        let (added, known) = (object(1000), object(1001));
        fixture.submit(known, 1, "known", false).await.unwrap();
        fixture.drain().await;
        for value in 1..=u128::try_from(BATCH).unwrap() {
            fixture
                .submit(object(value), 1, "rebuilt", true)
                .await
                .unwrap();
        }
        for id in [added, known] {
            fixture.submit(id, 1, "rebuilt", true).await.unwrap();
            fixture.submit(id, 1, "added", false).await.unwrap();
        }

        let ctx = JobCtx::new(
            JobId::new(),
            SEARCH_INDEX_JOB,
            Some(fixture.household),
            1,
            Arc::new(Control),
        );
        fixture.service.drain_batch(&ctx, false).await.unwrap();

        assert_eq!(fixture.document(added).await.unwrap().1, "added");
        // One that search has already keeps what the rebuild read, and its turn.
        assert_eq!(fixture.document(known).await.unwrap().1, "known");
        fixture.drain().await;
        assert_eq!(fixture.document(known).await.unwrap().1, "rebuilt");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_change_and_a_page_of_a_rebuild_with_the_same_document_do_not_deadlock() {
        let fixture = Fixture::new().await;
        let both = Uuid::now_v7();
        let mut page = fixture.begin().await;
        let first = note(Uuid::now_v7(), 1, "rebuilt");
        fixture
            .service
            .submit(&mut page, first, true)
            .await
            .unwrap();

        let mut change = fixture.begin().await;
        let service = Arc::clone(&fixture.service);
        let changing = tokio::spawn(async move {
            let document = note(both, 1, "changed");
            service.submit(&mut change, document, false).await?;
            change.commit().await.unwrap();
            Ok::<_, SearchError>(())
        });
        fixture.waits_for_an_advisory_lock().await;
        let second = note(both, 1, "rebuilt");
        fixture
            .service
            .submit(&mut page, second, true)
            .await
            .unwrap();
        page.commit().await.unwrap();

        changing.await.unwrap().unwrap();
        fixture.drain().await;
        assert_eq!(fixture.document(both).await.unwrap().1, "changed");
    }

    #[tokio::test]
    async fn a_rebuild_replaces_an_indexed_revision_that_waits_again() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();
        fixture.submit(object, 5, "old", false).await.unwrap();
        fixture.drain().await;

        fixture.submit(object, 5, "again", false).await.unwrap();
        fixture.submit(object, 5, "rebuilt", true).await.unwrap();
        fixture.drain().await;

        let (revision, title, _) = fixture.document(object).await.unwrap();
        assert_eq!((revision, title.as_str()), (5, "rebuilt"));
    }

    #[tokio::test]
    async fn stale_revision_is_ignored() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.submit(object, 5, "five", false).await.unwrap();
        assert_eq!(fixture.drain().await, JobOutcome::Done);
        fixture.submit(object, 4, "four", false).await.unwrap();
        assert_eq!(fixture.drain().await, JobOutcome::Done);

        let (revision, title, _) = fixture.document(object).await.unwrap();
        assert_eq!((revision, title.as_str()), (5, "five"));
    }

    #[tokio::test]
    async fn refresh_reindexes_equal_revision() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.submit(object, 5, "old", false).await.unwrap();
        fixture.drain().await;
        fixture.submit(object, 5, "new", true).await.unwrap();
        fixture.drain().await;

        let (revision, title, _) = fixture.document(object).await.unwrap();
        assert_eq!((revision, title.as_str()), (5, "new"));
    }

    #[tokio::test]
    async fn refresh_replaces_an_equal_revision() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();
        fixture.submit(object, 5, "old", false).await.unwrap();
        fixture.drain().await;

        fixture.refresh(object, 5, "new").await;

        let (revision, title, _) = fixture.document(object).await.unwrap();
        assert_eq!((revision, title.as_str()), (5, "new"));
    }

    #[tokio::test]
    async fn refresh_keeps_a_newer_revision() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();
        fixture.submit(object, 6, "newer", false).await.unwrap();
        // Also while the newer one still waits to be indexed.
        fixture.refresh(object, 5, "late").await;
        fixture.refresh(object, 5, "later").await;

        let (revision, title, _) = fixture.document(object).await.unwrap();
        assert_eq!((revision, title.as_str()), (6, "newer"));
    }

    #[tokio::test]
    async fn refresh_does_not_bring_back_a_removed_document() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();
        fixture.submit(object, 5, "gone", false).await.unwrap();
        fixture.drain().await;
        fixture.remove(object, 5).await.unwrap();
        // Also while the removal still waits.
        fixture.refresh(object, 5, "back").await;
        fixture.refresh(object, 5, "again").await;

        assert_eq!(fixture.document(object).await, None);
    }

    #[tokio::test]
    async fn a_refresh_never_lowers_a_revision() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        fixture.submit(object, 5, "five", false).await.unwrap();
        fixture.drain().await;
        fixture.submit(object, 4, "four", true).await.unwrap();
        fixture.drain().await;

        let (revision, title, _) = fixture.document(object).await.unwrap();
        assert_eq!((revision, title.as_str()), (5, "five"));
    }

    #[tokio::test]
    async fn oversized_tsvector_falls_back_to_truncated_body() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();
        // Larger than any submission may be, as a queue row can be after a version
        // change; the drain is what has to survive it.
        let body = (0..100_000)
            .map(|index| format!("{index:05}abcdefghijklmno"))
            .collect::<Vec<_>>()
            .join(" ");
        let document = StoredDocument::from(&IndexDocument::new(
            GlobalId::from_parts(MODULE, "note", object).unwrap(),
            1,
            "long",
            &body,
            at(),
            at(),
        ));
        let mut tx = fixture.begin().await;
        sqlx::query(
            "INSERT INTO core.search_pending \
               (household_id, object_id, kind, revision, op, doc) \
             VALUES ($1, $2, 'notes/note', 1, 'upsert', $3::jsonb)",
        )
        .bind(fixture.household)
        .bind(object)
        .bind(serde_json::to_value(&document).unwrap())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(fixture.drain().await, JobOutcome::Done);

        let mut tx = fixture.begin().await;
        let (title, length): (String, i32) =
            sqlx::query_as("SELECT title, length(body)::int FROM core.search_documents")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(title, "long");
        assert!(length <= 65_536, "body kept {length} bytes");
    }

    #[tokio::test]
    async fn submission_during_final_check_is_not_stranded() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();

        // A completed drain: the job row is done, so a new submission must not dedup
        // into it and be buried.
        assert_eq!(fixture.drain().await, JobOutcome::Done);
        let mut tx = fixture.begin().await;
        sqlx::query("UPDATE core.jobs SET state = 'succeeded', finished_at = now()")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        fixture.submit(object, 1, "late", false).await.unwrap();
        assert_eq!(fixture.jobs().await, 1);
        assert_eq!(fixture.drain().await, JobOutcome::Done);

        assert!(fixture.document(object).await.is_some());
    }

    #[tokio::test]
    async fn drain_started_before_run_stamps_new_generation() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();
        // A previous batch already created the settings row.
        let mut setup = fixture.begin().await;
        fixture.service.generation(&mut setup).await.unwrap();
        setup.commit().await.unwrap();

        let mut tx = fixture.begin().await;
        let (generation, lang) = fixture.service.generation(&mut tx).await.unwrap();
        assert_eq!(generation, 1);

        // A reindex starts while this batch holds the settings row: its bump waits.
        let db = fixture.db().clone();
        let household = fixture.household;
        let mut bump = tokio::spawn(async move {
            let mut tx = ModuleTxSource::core(db)
                .begin(&TxScope::for_job(household, "core.search-reindex"))
                .await
                .unwrap();
            sqlx::query(
                "UPDATE core.search_settings SET generation = generation + 1 \
                 WHERE household_id = $1",
            )
            .bind(household)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        });
        assert!(
            tokio::time::timeout(Duration::from_millis(200), &mut bump)
                .await
                .is_err(),
            "the reindex bump must wait for the running batch"
        );

        let row = PendingRow {
            audience_kind: None,
            audience_id: None,
            object_id: object,
            kind: "notes/note".to_owned(),
            revision: 1,
            op: "upsert".to_owned(),
            refresh: false,
            doc: Some(
                serde_json::to_value(StoredDocument::from(&note(object, 1, "early"))).unwrap(),
            ),
        };
        apply_row(&mut tx, &row, generation, &lang).await.unwrap();
        tx.commit().await.unwrap();
        bump.await.unwrap();

        let (_, _, stamped) = fixture.document(object).await.unwrap();
        assert_eq!(stamped, generation);
        let mut tx = fixture.begin().await;
        let current: i64 = sqlx::query_scalar(
            "SELECT generation FROM core.search_settings WHERE household_id = $1",
        )
        .bind(fixture.household)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(current, generation + 1);
    }

    #[tokio::test]
    async fn disabled_module_rows_stay_queued() {
        let fixture = Fixture::new().await;
        let object = Uuid::now_v7();
        let mut tx = fixture.begin().await;
        sqlx::query(
            "INSERT INTO core.household_modules (household_id, module_id, enabled) \
             VALUES ($1, $2, false)",
        )
        .bind(fixture.household)
        .bind(MODULE)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // The module is disabled, so the row queues and the drain leaves it alone.
        fixture.submit(object, 1, "disabled", false).await.unwrap();
        assert_eq!(fixture.drain().await, JobOutcome::Done);
        assert_eq!(fixture.pending().await, [(1, "upsert".into(), false)]);
        assert!(fixture.document(object).await.is_none());

        let mut tx = fixture.begin().await;
        sqlx::query(
            "UPDATE core.household_modules SET enabled = true \
             WHERE household_id = $1 AND module_id = $2",
        )
        .bind(fixture.household)
        .bind(MODULE)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // Re-enabling makes the queued row indexable without a resubmit.
        fixture.submit(object, 2, "enabled", false).await.unwrap();
        assert_eq!(fixture.drain().await, JobOutcome::Done);
        let (revision, title, _) = fixture.document(object).await.unwrap();
        assert_eq!((revision, title.as_str()), (2, "enabled"));
    }

    #[tokio::test]
    async fn browse_refills_past_resolver_omissions() {
        let objects = (1_u128..=5).map(object).collect::<Vec<_>>();
        let newest_four = objects[1..].iter().copied().collect::<BTreeSet<_>>();
        let fixture = Fixture::with_contributions(contributions(newest_four)).await;
        for (index, object) in objects.iter().enumerate() {
            fixture
                .index_document(
                    *object,
                    "note",
                    at_seconds(i64::try_from(index).unwrap()),
                    serde_json::json!({}),
                )
                .await;
            fixture.authz.grant(*object, true);
        }
        fixture.authz.listing(ListedObjects::all());

        // The first post-filter batch is the four newest rows, all omitted by the
        // resolver; the page must continue to the fifth row instead of ending empty.
        let mut query = SearchQuery::default();
        query.limit = Some(1);
        let page = fixture.search(query).await;

        assert_eq!(
            page.items
                .iter()
                .map(|hit| hit.id.uuid())
                .collect::<Vec<_>>(),
            [objects[0]]
        );
        assert_eq!(page.next_cursor, None);
    }

    impl Fixture {
        /// Inserts one indexed row per `(object, updated_at)` in one transaction.
        async fn index_rows(&self, rows: &[(Uuid, OffsetDateTime)]) {
            let mut tx = self.begin().await;
            for (object, updated_at) in rows {
                sqlx::query(
                    "INSERT INTO core.search_documents \
                     (household_id, object_id, kind, revision, title, body, lang, facets, \
                      created_at, updated_at, generation, tsv) \
                     VALUES ($1, $2, 'notes/note', 1, 'note', 'body', 'simple', '{}', $3, $3, 1, \
                             to_tsvector('simple', 'note body'))",
                )
                .bind(self.household)
                .bind(object)
                .bind(updated_at)
                .execute(tx.conn())
                .await
                .unwrap();
            }
            tx.commit().await.unwrap();
        }
    }

    /// `parts` as a row string, e.g. `[('R', 2), ('O', 3)]` is `RROOO`.
    fn rows(parts: &[(char, usize)]) -> String {
        parts
            .iter()
            .map(|(class, count)| class.to_string().repeat(*count))
            .collect()
    }

    /// The 1-based row of an object `object(row)` made.
    fn row_of(id: Uuid) -> usize {
        usize::try_from(id.as_u128() & 0xffff_ffff_ffff).unwrap()
    }

    /// What one browse request returned and which fetches it made.
    struct Step {
        /// The rows of the returned items.
        rows: Vec<usize>,
        cursor: Option<String>,
        /// The `check_batch` sizes of the request (post-filter fetches that returned rows).
        fetches: Vec<usize>,
        /// The rows each resolver call received, one entry per rendered batch.
        asked: Vec<Vec<usize>>,
        /// The permission-check batches and the response floor decision, in order.
        timing: Vec<TimingEvent>,
    }

    /// A browse table, rows newest first. `R` renders, `O` is authorized but omitted by the
    /// resolver, `D` is denied. Row `n` is `object(n)`.
    struct Table {
        fixture: Fixture,
        resolved: ResolvedLog,
        listing: ListedObjects,
        limit: u32,
        fetches_seen: std::cell::Cell<usize>,
        asked_seen: std::cell::Cell<usize>,
    }

    impl Table {
        /// A post-filter table (`prefilter` false: the caller's visible set is unbounded) or
        /// a pre-filter one over the `R` and `O` rows, with `scan_window`, `check_budget`
        /// and the page `limit` stated by the test.
        async fn new(
            prefilter: bool,
            scan_window: u32,
            check_budget: u32,
            limit: u32,
            spec: &str,
        ) -> Self {
            let classes: Vec<char> = spec.chars().collect();
            let omitted = (1..=classes.len())
                .filter(|row| classes[row - 1] == 'O')
                .map(|row| object(row as u128))
                .collect();
            let resolved = ResolvedLog::default();
            let config = SearchConfig {
                scan_window,
                check_budget,
                post_filter_floor_ms: 0,
                ..SearchConfig::default()
            };
            let fixture =
                Fixture::with_config(config, recording_contributions(omitted, resolved.clone()))
                    .await;
            let mut indexed = Vec::new();
            let mut visible = Vec::new();
            for (index, class) in classes.iter().enumerate() {
                let id = object(index as u128 + 1);
                indexed.push((id, at_seconds(-i64::try_from(index).unwrap())));
                if *class != 'D' {
                    fixture.authz.grant(id, true);
                    visible.push(id);
                }
            }
            fixture.index_rows(&indexed).await;
            let listing = if prefilter {
                ListedObjects::page(visible, None)
            } else {
                ListedObjects::all()
            };
            Self {
                fixture,
                resolved,
                listing,
                limit,
                fetches_seen: std::cell::Cell::new(0),
                asked_seen: std::cell::Cell::new(0),
            }
        }

        /// One request after `cursor`, with the fetches it made.
        async fn page(&self, cursor: Option<&str>) -> Step {
            self.fixture.authz.listing(self.listing.clone());
            crate::testing::take_timing();
            let mut query = SearchQuery::default();
            query.limit = Some(self.limit);
            query.cursor = cursor.map(str::to_owned);
            let page = self.fixture.search(query).await;
            let timing = crate::testing::take_timing();
            let sizes = self.fixture.authz.batch_sizes();
            let asked = self.resolved.lock().unwrap().clone();
            Step {
                rows: page.items.iter().map(|hit| row_of(hit.id.uuid())).collect(),
                cursor: page.next_cursor,
                fetches: sizes[self.fetches_seen.replace(sizes.len())..].to_vec(),
                asked: asked[self.asked_seen.replace(asked.len())..]
                    .iter()
                    .map(|ids| ids.iter().copied().map(row_of).collect())
                    .collect(),
                timing,
            }
        }

        /// Every request until `next_cursor` is `null`.
        async fn walk(&self) -> Vec<Step> {
            let mut steps: Vec<Step> = Vec::new();
            loop {
                let cursor = steps.last().and_then(|step| step.cursor.clone());
                if !steps.is_empty() && cursor.is_none() {
                    return steps;
                }
                assert!(steps.len() < 20, "the walk does not end");
                steps.push(self.page(cursor.as_deref()).await);
            }
        }
    }

    /// The items and whether a cursor followed, per page of `steps`.
    fn shape(steps: &[Step]) -> Vec<(Vec<usize>, bool)> {
        steps
            .iter()
            .map(|step| (step.rows.clone(), step.cursor.is_some()))
            .collect()
    }

    fn lengths(asked: &[Vec<usize>]) -> Vec<usize> {
        asked.iter().map(Vec::len).collect()
    }

    // [G] guards: the same answer before and after the lookahead.

    #[tokio::test]
    async fn browse_postfilter_two_allowed_then_denied_tail_reports_no_more() {
        let table = Table::new(false, 500, 2000, 2, &rows(&[('R', 2), ('D', 12)])).await;

        let steps = table.walk().await;

        assert_eq!(shape(&steps), [(vec![1, 2], false)]);
        assert_eq!(steps[0].fetches, [8, 6]);
    }

    #[tokio::test]
    async fn browse_budget_exhausted_cursor_reaches_a_result_beyond_the_budget() {
        let spec = rows(&[('R', 1), ('D', 74), ('R', 1), ('D', 29), ('R', 1)]);
        let table = Table::new(false, 500, 100, 3, &spec).await;

        let steps = table.walk().await;

        assert_eq!(shape(&steps), [(vec![1, 76], true), (vec![106], false)]);
    }

    #[tokio::test]
    async fn browse_prefilter_full_page_with_a_renderable_next_has_a_cursor() {
        let table = Table::new(true, 5, 2000, 2, "RRRRR").await;

        let steps = table.walk().await;

        assert_eq!(
            shape(&steps),
            [(vec![1, 2], true), (vec![3, 4], true), (vec![5], false)]
        );
    }

    // Lookahead past a full page: witness, end or spent bound (search-browse-tail D1).

    #[tokio::test]
    async fn browse_surplus_in_the_last_batch_needs_no_lookahead() {
        let table = Table::new(false, 500, 2000, 2, &rows(&[('R', 8)])).await;

        let step = table.page(None).await;

        assert_eq!((step.rows, step.cursor.is_some()), (vec![1, 2], true));
        assert_eq!((step.fetches, lengths(&step.asked)), (vec![8], vec![8]));
    }

    #[tokio::test]
    async fn browse_prefilter_full_page_with_only_omitted_tail_reports_no_more() {
        let table = Table::new(true, 5, 2000, 2, "RROOO").await;

        let steps = table.walk().await;

        assert_eq!(shape(&steps), [(vec![1, 2], false)]);
        assert_eq!(lengths(&steps[0].asked), [5]);
    }

    #[tokio::test]
    async fn browse_prefilter_exact_scan_window_without_tail_reports_no_more() {
        let table = Table::new(true, 5, 2000, 5, "RRRRR").await;

        let steps = table.walk().await;

        assert_eq!(shape(&steps), [(vec![1, 2, 3, 4, 5], false)]);
    }

    #[tokio::test]
    async fn browse_postfilter_authorized_batch_with_omitted_tail_reports_no_more() {
        let table = Table::new(false, 500, 2000, 2, &rows(&[('R', 2), ('O', 10)])).await;

        let steps = table.walk().await;

        assert_eq!(shape(&steps), [(vec![1, 2], false)]);
        assert_eq!(steps[0].fetches, [8, 4]);
    }

    #[tokio::test]
    async fn browse_postfilter_authorized_batch_with_denied_tail_reports_no_more() {
        let spec = rows(&[('R', 2), ('O', 6), ('D', 10)]);
        let table = Table::new(false, 500, 2000, 2, &spec).await;

        let steps = table.walk().await;

        assert_eq!(shape(&steps), [(vec![1, 2], false)]);
        assert_eq!(steps[0].fetches, [8, 8, 2]);
    }

    #[tokio::test]
    async fn browse_omitted_run_longer_than_a_batch_then_a_real_item_reports_a_cursor() {
        let spec = rows(&[('R', 1), ('O', 15), ('R', 1), ('O', 5)]);
        let table = Table::new(false, 500, 2000, 1, &spec).await;

        let steps = table.walk().await;

        assert_eq!(shape(&steps), [(vec![1], true), (vec![17], false)]);
        assert_eq!(steps[0].fetches, [4, 4, 4, 4, 4]);
        assert!(steps[0].asked.iter().flatten().any(|row| *row == 17));
    }

    #[tokio::test]
    async fn browse_omitted_run_of_several_batches_then_the_end_reports_no_more() {
        let table = Table::new(false, 500, 2000, 1, &rows(&[('R', 1), ('O', 15)])).await;

        let steps = table.walk().await;

        assert_eq!(shape(&steps), [(vec![1], false)]);
        assert_eq!(steps[0].fetches, [4, 4, 4, 4]);
    }

    #[tokio::test]
    async fn browse_prefilter_end_of_visible_set_within_bound_reports_no_more() {
        let spec = rows(&[('R', 2), ('O', 88)]);
        let table = Table::new(true, 30, 100, 2, &spec).await;

        let steps = table.walk().await;

        assert_eq!(shape(&steps), [(vec![1, 2], false)]);
        assert_eq!(lengths(&steps[0].asked), [30, 30, 30]);
    }

    /// Pre-filter, `scan_window` 30, `K` 100, `limit` 2: the filling batch is `RR` and 28
    /// `O`, then `tail`. The lookahead fetches 30, 30, 30 and a last one that asks 10.
    async fn prefilter_lookahead(tail: &str) -> Vec<Step> {
        let spec = format!("{}{tail}", rows(&[('R', 2), ('O', 28)]));
        Table::new(true, 30, 100, 2, &spec).await.walk().await
    }

    #[tokio::test]
    async fn browse_prefilter_witness_one_row_either_side_of_the_lookahead_bound_is_reached() {
        let after = rows(&[('O', 60)]);
        for (before, witness) in [(99, 130), (100, 131)] {
            let tail = format!("{}R{after}", rows(&[('O', before)]));

            let steps = prefilter_lookahead(&tail).await;

            assert_eq!(
                shape(&steps),
                [(vec![1, 2], true), (vec![witness], false)],
                "witness at row {witness}"
            );
        }
    }

    #[tokio::test]
    async fn browse_prefilter_full_short_fetch_is_not_the_end() {
        // The last lookahead fetch asks 10 and gets 10, which is not an end.
        let witness = format!("{}R{}", rows(&[('O', 100)]), rows(&[('O', 60)]));
        let silent = rows(&[('O', 100)]);

        let found = prefilter_lookahead(&witness).await;
        let ended = prefilter_lookahead(&silent).await;

        assert_eq!(shape(&found), [(vec![1, 2], true), (vec![131], false)]);
        assert_eq!(shape(&ended), [(vec![1, 2], true), (vec![], false)]);
    }

    #[tokio::test]
    async fn browse_prefilter_short_fetch_one_row_short_is_the_end() {
        let steps = prefilter_lookahead(&rows(&[('O', 99)])).await;

        assert_eq!(shape(&steps), [(vec![1, 2], false)]);
        assert_eq!(lengths(&steps[0].asked), [30, 30, 30, 30, 9]);
    }

    #[tokio::test]
    async fn browse_prefilter_bound_not_a_multiple_of_the_window() {
        // A witness at lookahead row 99 or 100 sits in the last fetch (10 rows) and is
        // found; one at row 101 is beyond the bound. All three are reached by the walk.
        for (before, witness) in [(98, 129), (99, 130), (100, 131)] {
            let tail = format!("{}R{}", rows(&[('O', before)]), rows(&[('O', 60)]));

            let steps = prefilter_lookahead(&tail).await;

            assert_eq!(
                shape(&steps),
                [(vec![1, 2], true), (vec![witness], false)],
                "witness at row {witness}"
            );
        }
    }

    #[tokio::test]
    async fn browse_prefilter_lookahead_does_not_count_the_filling_batch_remainder() {
        // (a) 72 rows then the end: the lookahead sees the short last fetch, 12 of 30.
        let ended = prefilter_lookahead(&rows(&[('O', 72)])).await;
        assert_eq!(shape(&ended), [(vec![1, 2], false)]);
        assert_eq!(lengths(&ended[0].asked), [30, 30, 30, 12]);

        // (b) a witness at lookahead row 73, 90 or 100 is reached in whole batches.
        for (row, examined) in [(73, 90), (90, 90), (100, 100)] {
            let tail = format!("{}R{}", rows(&[('O', row - 1)]), rows(&[('O', 60)]));

            let steps = prefilter_lookahead(&tail).await;

            assert!(steps[0].cursor.is_some(), "witness at lookahead row {row}");
            assert!(steps[0].asked.iter().flatten().any(|id| *id == 30 + row));
            assert_eq!(
                lengths(&steps[0].asked[1..]).iter().sum::<usize>(),
                examined
            );
        }
    }

    /// Post-filter, `limit` 2 (batches of 8), `K` 10: `spec`'s first page and the walk.
    async fn small_budget(spec: &str) -> Vec<Step> {
        Table::new(false, 500, 10, 2, spec).await.walk().await
    }

    #[tokio::test]
    async fn browse_postfilter_full_short_fetch_is_not_the_end_in_the_first_scan() {
        // The first scan fetches 8 then 2 of 2: all ten rows, a full fetch is not the end.
        let steps = small_budget(&rows(&[('R', 2), ('D', 8)])).await;

        assert_eq!(shape(&steps), [(vec![1, 2], true), (vec![], false)]);
    }

    #[tokio::test]
    async fn browse_postfilter_full_short_fetch_is_not_the_end_in_the_lookahead() {
        // The first fetch holds 8 candidates and ends the first scan; the lookahead asks 2
        // and gets 2.
        let silent = small_budget(&rows(&[('R', 2), ('O', 8)])).await;
        let witness = small_budget(&rows(&[('R', 2), ('O', 8), ('R', 1)])).await;

        assert_eq!(shape(&silent), [(vec![1, 2], true), (vec![], false)]);
        assert_eq!(shape(&witness), [(vec![1, 2], true), (vec![11], false)]);
    }

    #[tokio::test]
    async fn browse_postfilter_short_fetch_one_row_short_is_the_end() {
        let steps = small_budget(&rows(&[('R', 2), ('O', 7)])).await;

        assert_eq!(shape(&steps), [(vec![1, 2], false)]);
    }

    #[tokio::test]
    async fn browse_postfilter_first_scan_short_fetch_one_row_short_is_the_end() {
        let steps = small_budget(&rows(&[('R', 2), ('D', 7)])).await;

        assert_eq!(shape(&steps), [(vec![1, 2], false)]);
    }

    #[tokio::test]
    async fn browse_postfilter_bound_not_a_multiple_of_the_batch() {
        // A witness at row 10, 11 or 12 with `K` 10; row 12 is at distance 10 from row 2.
        for (omitted, expected) in [
            (7, vec![(vec![1, 2], true), (vec![10], false)]),
            (8, vec![(vec![1, 2], true), (vec![11], false)]),
            (
                9,
                vec![(vec![1, 2], true), (vec![12], true), (vec![], false)],
            ),
        ] {
            let steps = small_budget(&rows(&[('R', 2), ('O', omitted), ('R', 1)])).await;

            assert_eq!(shape(&steps), expected, "{omitted} omitted rows");
        }
    }

    // The response floor is applied once, at the end of a post-filter request (O4). The
    // hook records the decision in order, so the test needs no clock and the fixtures'
    // floor of 0 ms still shows it.

    #[tokio::test]
    async fn browse_pads_once_after_the_last_batch() {
        use TimingEvent::{Batch, Pad};
        let cases = [
            // The lookahead reads a further batch of a hidden tail: no pad before it.
            (rows(&[('R', 2), ('O', 10)]), vec![Batch(8), Batch(4), Pad]),
            (
                rows(&[('R', 2), ('O', 6), ('D', 10)]),
                vec![Batch(8), Batch(8), Batch(2), Pad],
            ),
            // No lookahead: the first scan ends the list.
            (rows(&[('R', 2), ('D', 12)]), vec![Batch(8), Batch(6), Pad]),
            // A denied principal: an empty page is padded too.
            (rows(&[('D', 12)]), vec![Batch(8), Batch(4), Pad]),
        ];
        for (spec, expected) in cases {
            let table = Table::new(false, 500, 2000, 2, &spec).await;

            let step = table.page(None).await;

            assert_eq!(step.timing, expected, "{spec}");
        }
    }

    #[tokio::test]
    async fn browse_pads_each_request_of_a_walk_once_at_its_end() {
        // Page two continues from a cursor: its own fetches, then one pad.
        let spec = rows(&[('R', 2), ('O', 10), ('R', 2)]);
        let table = Table::new(false, 500, 2000, 2, &spec).await;

        let steps = table.walk().await;

        assert_eq!(steps.len(), 2);
        for step in &steps {
            let pads = step
                .timing
                .iter()
                .filter(|event| **event == TimingEvent::Pad);
            assert_eq!(pads.count(), 1, "{:?}", step.timing);
            assert_eq!(step.timing.last(), Some(&TimingEvent::Pad));
        }
    }

    #[tokio::test]
    async fn browse_prefilter_has_no_response_floor() {
        let table = Table::new(true, 5, 2000, 2, "RROOO").await;

        let steps = table.walk().await;

        assert!(steps[0].timing.is_empty(), "{:?}", steps[0].timing);
    }

    /// Search-only summaries for `notes/note`: `updated_at` is 42 s after [`at`], which
    /// tells them from [`NoteResolver`]'s, and the objects in `omitted` get none.
    struct NoteSummaries {
        omitted: Arc<BTreeSet<Uuid>>,
    }

    impl SearchSummaries for NoteSummaries {
        fn object_type(&self) -> &'static str {
            "notes/note"
        }

        fn summaries<'a>(
            &'a self,
            _ctx: &'a ModuleCtx,
            _scope: &'a TxScope,
            ids: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
            let omitted = self.omitted.clone();
            let summaries = ids
                .iter()
                .filter(|id| !omitted.contains(&id.uuid()))
                .map(|id| {
                    ObjectSummary::new(
                        id.clone(),
                        "notes/note",
                        format!("Summarized {}", id.uuid()),
                        "note",
                        at_seconds(42),
                        format!("/notes/{}", id.uuid()),
                    )
                })
                .collect();
            Box::pin(async move { Ok(summaries) })
        }
    }

    /// A `notes` module whose source carries [`NoteSummaries`], with a resolver only when
    /// `resolver` is set.
    struct SummarizedNotes {
        omitted: BTreeSet<Uuid>,
        resolver: bool,
    }

    impl Module for SummarizedNotes {
        fn manifest(&self) -> Manifest {
            Notes::new(BTreeSet::new()).manifest()
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(
                SearchSource::new("notes/note", Arc::new(NoDocuments)).summaries(Arc::new(
                    NoteSummaries {
                        omitted: Arc::new(self.omitted.clone()),
                    },
                )),
            );
            c.add(
                AuthzTypeDef::new("note")
                    .permission("view", Vec::<&str>::new())
                    .visibility("view"),
            );
            if self.resolver {
                c.add::<Box<dyn ObjectResolver>>(Box::new(NoteResolver {
                    missing: Arc::new(BTreeSet::new()),
                    resolved: ResolvedLog::default(),
                }));
            }
            Ok(())
        }
    }

    /// A fixture whose `notes/note` source carries summaries omitting `omitted`, with
    /// `objects` indexed oldest first and visible to the caller.
    async fn summarized_fixture(
        omitted: BTreeSet<Uuid>,
        resolver: bool,
        objects: &[Uuid],
    ) -> Fixture {
        let mut registry = Registry::default();
        registry
            .register(Box::new(SummarizedNotes { omitted, resolver }))
            .unwrap();
        registry.provide(Capability::Search);
        registry.provide(Capability::Authz);
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let mut validators = Validators::new();
        stube_authz::AuthzTypeValidator::register(&mut validators).unwrap();
        let contributions = contributions::collect(&order, &validators)
            .unwrap()
            .contributions;
        let fixture = Fixture::with_contributions(contributions).await;
        for (index, object) in objects.iter().enumerate() {
            fixture
                .index_document(
                    *object,
                    "note",
                    at_seconds(i64::try_from(index).unwrap()),
                    serde_json::json!({}),
                )
                .await;
            fixture.authz.grant(*object, true);
        }
        // Each query lists once; leave enough for the tests that run several.
        fixture.authz.listings((0..8).map(|_| ListedObjects::all()));
        fixture
    }

    fn hit_updates(page: &SearchPage) -> Vec<(Uuid, OffsetDateTime)> {
        page.items
            .iter()
            .map(|hit| (hit.id.uuid(), hit.updated_at))
            .collect()
    }

    #[tokio::test]
    async fn hit_renders_through_source_summaries_without_a_resolver() {
        let note = object(1);
        let fixture = summarized_fixture(BTreeSet::new(), false, &[note]).await;

        // Query-less browse and a ranked query both render through the summaries.
        let browse = fixture.search(SearchQuery::default()).await;
        let ranked = fixture.search(SearchQuery::new("note")).await;

        assert_eq!(hit_updates(&browse), [(note, at_seconds(42))]);
        assert_eq!(hit_updates(&ranked), [(note, at_seconds(42))]);
    }

    #[tokio::test]
    async fn summaries_win_over_a_resolver_when_both_exist() {
        let note = object(1);
        let fixture = summarized_fixture(BTreeSet::new(), true, &[note]).await;

        let browse = fixture.search(SearchQuery::default()).await;
        let ranked = fixture.search(SearchQuery::new("note")).await;

        // The resolver would stamp `at()`; the summaries stamp 42 s later.
        assert_eq!(hit_updates(&browse), [(note, at_seconds(42))]);
        assert_eq!(hit_updates(&ranked), [(note, at_seconds(42))]);
    }

    #[tokio::test]
    async fn summary_omission_drops_hit_and_refills_page() {
        let objects = (1_u128..=5).map(object).collect::<Vec<_>>();
        let newest_four = objects[1..].iter().copied().collect::<BTreeSet<_>>();
        let fixture = summarized_fixture(newest_four, false, &objects).await;

        // The first post-filter batch is the four newest rows, all omitted by the
        // summaries; the page continues to the fifth row instead of ending empty.
        let mut query = SearchQuery::default();
        query.limit = Some(1);
        let page = fixture.search(query).await;

        assert_eq!(hit_updates(&page), [(objects[0], at_seconds(42))]);
        assert_eq!(page.next_cursor, None);
    }

    #[tokio::test]
    async fn browse_lookahead_witness_renders_through_the_search_summaries_like_the_page() {
        // Five notes indexed oldest first, so browse lists `objects[4]` first. The first batch
        // is the four newest, so `objects[0]` is the tail the lookahead must judge. The source
        // has summaries and no resolver.
        let objects = (1_u128..=5).map(object).collect::<Vec<_>>();
        let page_of_one = || {
            let mut query = SearchQuery::default();
            query.limit = Some(1);
            query
        };

        // The three notes after the newest are omitted and the oldest renders: it is a
        // witness, so the full page has a cursor.
        let omitted = objects[1..4].iter().copied().collect::<BTreeSet<_>>();
        let fixture = summarized_fixture(omitted, false, &objects).await;
        let page = fixture.search(page_of_one()).await;
        assert_eq!(hit_updates(&page), [(objects[4], at_seconds(42))]);
        assert!(page.next_cursor.is_some(), "a rendered tail is a witness");

        // The oldest is omitted too: nothing renderable follows, so no cursor.
        let omitted = objects[..4].iter().copied().collect::<BTreeSet<_>>();
        let fixture = summarized_fixture(omitted, false, &objects).await;
        let page = fixture.search(page_of_one()).await;
        assert_eq!(hit_updates(&page), [(objects[4], at_seconds(42))]);
        assert_eq!(page.next_cursor, None, "an omitted tail is not a witness");
    }

    #[tokio::test]
    async fn activity_summaries_never_use_search_only_summaries() {
        let note = object(1);
        let id = GlobalId::from_parts(MODULE, "note", note).unwrap();

        // Summaries without a resolver: search renders the hit, activity cannot.
        let fixture = summarized_fixture(BTreeSet::new(), false, &[note]).await;
        let scope = TxScope::from_principal(&fixture.principal).unwrap();
        assert_eq!(fixture.search(SearchQuery::default()).await.items.len(), 1);
        let activity = fixture
            .service
            .resolve_activity_summaries(&scope, std::slice::from_ref(&id))
            .await
            .unwrap();
        assert!(activity.is_empty(), "{activity:?}");

        // With both, activity still renders through the resolver alone.
        let fixture = summarized_fixture(BTreeSet::new(), true, &[note]).await;
        let scope = TxScope::from_principal(&fixture.principal).unwrap();
        let activity = fixture
            .service
            .resolve_activity_summaries(&scope, std::slice::from_ref(&id))
            .await
            .unwrap();
        assert_eq!(
            activity
                .iter()
                .map(|summary| summary.updated_at)
                .collect::<Vec<_>>(),
            [at()]
        );
    }

    /// A provider that also answers for an id nobody asked about and for a `notes/other`
    /// object sharing a requested uuid, and, when `retry` is set, answers `not-found` to a
    /// call with several ids so that the core retries them one at a time. It records every
    /// id it receives.
    struct StrayingSummaries {
        stray: GlobalId,
        retry: bool,
        /// Stamps the requested ids with a `notes/other` summary type instead.
        wrong_type: bool,
        seen: Arc<Mutex<Vec<Uuid>>>,
    }

    impl SearchSummaries for StrayingSummaries {
        fn object_type(&self) -> &'static str {
            "notes/note"
        }

        fn summaries<'a>(
            &'a self,
            _ctx: &'a ModuleCtx,
            _scope: &'a TxScope,
            ids: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
            self.seen
                .lock()
                .unwrap()
                .extend(ids.iter().map(GlobalId::uuid));
            if self.retry && ids.len() > 1 {
                return Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) });
            }
            let foreign = GlobalId::from_parts(MODULE, "other", ids[0].uuid()).unwrap();
            let kind = if self.wrong_type {
                "notes/other"
            } else {
                "notes/note"
            };
            let summaries = ids
                .iter()
                .cloned()
                .chain([self.stray.clone(), foreign])
                .map(|id| ObjectSummary::new(id, kind, "Stray", "note", at(), "/notes/stray"))
                .collect();
            Box::pin(async move { Ok(summaries) })
        }
    }

    struct Straying(StrayingSummaries);

    impl Module for Straying {
        fn manifest(&self) -> Manifest {
            Notes::new(BTreeSet::new()).manifest()
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(
                SearchSource::new("notes/note", Arc::new(NoDocuments)).summaries(Arc::new(
                    StrayingSummaries {
                        stray: self.0.stray.clone(),
                        retry: self.0.retry,
                        wrong_type: self.0.wrong_type,
                        seen: self.0.seen.clone(),
                    },
                )),
            );
            c.add(
                AuthzTypeDef::new("note")
                    .permission("view", Vec::<&str>::new())
                    .visibility("view"),
            );
            Ok(())
        }
    }

    /// Renders `requested` through a provider that strays, and returns what rendering kept.
    async fn render_through_straying(
        retry: bool,
        wrong_type: bool,
        requested: &[Uuid],
    ) -> Vec<GlobalId> {
        let stray = GlobalId::from_parts(MODULE, "note", object(99)).unwrap();
        let mut registry = Registry::default();
        registry
            .register(Box::new(Straying(StrayingSummaries {
                stray,
                retry,
                wrong_type,
                seen: Arc::default(),
            })))
            .unwrap();
        registry.provide(Capability::Search);
        registry.provide(Capability::Authz);
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let mut validators = Validators::new();
        stube_authz::AuthzTypeValidator::register(&mut validators).unwrap();
        let collected = contributions::collect(&order, &validators)
            .unwrap()
            .contributions;
        let fixture = Fixture::with_contributions(collected).await;
        let ids: Vec<_> = requested
            .iter()
            .map(|object| GlobalId::from_parts(MODULE, "note", *object).unwrap())
            .collect();
        let scope = TxScope::from_principal(&fixture.principal).unwrap();
        let runtime = fixture.service.query_runtime.get().unwrap();
        fixture
            .service
            .render_search_summaries(runtime, &scope, &ids)
            .await
            .unwrap()
            .into_iter()
            .map(|summary| summary.id)
            .collect()
    }

    #[tokio::test]
    async fn summaries_for_unrequested_or_foreign_ids_are_dropped() {
        // One id: the batch call answers directly with strays alongside it.
        let kept = render_through_straying(false, false, &[object(1)]).await;

        assert_eq!(
            kept,
            [GlobalId::from_parts(MODULE, "note", object(1)).unwrap()]
        );
    }

    #[tokio::test]
    async fn summaries_for_unrequested_or_foreign_ids_are_dropped_after_a_not_found_retry() {
        // Two ids: the batch answers `not-found`, and each id is retried alone.
        let kept = render_through_straying(true, false, &[object(1), object(2)]).await;

        assert_eq!(
            kept,
            [
                GlobalId::from_parts(MODULE, "note", object(1)).unwrap(),
                GlobalId::from_parts(MODULE, "note", object(2)).unwrap(),
            ]
        );
    }

    #[tokio::test]
    async fn summary_naming_a_wrong_type_for_a_requested_id_is_dropped() {
        // The exact requested id, stamped `notes/other`: dropped on the batch path.
        let batch = render_through_straying(false, true, &[object(1)]).await;
        // And on the individual-retry path after a `not-found` batch.
        let retried = render_through_straying(true, true, &[object(1), object(2)]).await;

        assert!(batch.is_empty(), "{batch:?}");
        assert!(retried.is_empty(), "{retried:?}");
    }

    /// Summaries that record every id they are asked about.
    struct RecordingSummaries {
        seen: Arc<Mutex<Vec<Uuid>>>,
    }

    impl SearchSummaries for RecordingSummaries {
        fn object_type(&self) -> &'static str {
            "notes/note"
        }

        fn summaries<'a>(
            &'a self,
            _ctx: &'a ModuleCtx,
            _scope: &'a TxScope,
            ids: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
            self.seen
                .lock()
                .unwrap()
                .extend(ids.iter().map(GlobalId::uuid));
            let summaries = ids
                .iter()
                .map(|id| {
                    ObjectSummary::new(
                        id.clone(),
                        "notes/note",
                        "Recorded",
                        "note",
                        at_seconds(42),
                        "/notes",
                    )
                })
                .collect();
            Box::pin(async move { Ok(summaries) })
        }
    }

    struct Recording(Arc<Mutex<Vec<Uuid>>>);

    impl Module for Recording {
        fn manifest(&self) -> Manifest {
            Notes::new(BTreeSet::new()).manifest()
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(
                SearchSource::new("notes/note", Arc::new(NoDocuments)).summaries(Arc::new(
                    RecordingSummaries {
                        seen: self.0.clone(),
                    },
                )),
            );
            c.add(
                AuthzTypeDef::new("note")
                    .permission("view", Vec::<&str>::new())
                    .visibility("view"),
            );
            Ok(())
        }
    }

    #[tokio::test]
    async fn denied_objects_never_reach_search_summaries() {
        let (allowed, denied) = (object(1), object(2));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut registry = Registry::default();
        registry
            .register(Box::new(Recording(seen.clone())))
            .unwrap();
        registry.provide(Capability::Search);
        registry.provide(Capability::Authz);
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let mut validators = Validators::new();
        stube_authz::AuthzTypeValidator::register(&mut validators).unwrap();
        let collected = contributions::collect(&order, &validators)
            .unwrap()
            .contributions;
        let fixture = Fixture::with_contributions(collected).await;
        for (index, (object, visible)) in [(allowed, true), (denied, false)].into_iter().enumerate()
        {
            fixture
                .index_document(
                    object,
                    "note",
                    at_seconds(i64::try_from(index).unwrap()),
                    serde_json::json!({}),
                )
                .await;
            fixture.authz.grant(object, visible);
        }

        // Post-filter (every object listed, each one checked), then pre-filter (only the
        // visible object listed).
        for prefilter in [false, true] {
            let listed = || {
                if prefilter {
                    ListedObjects::page(vec![allowed], None)
                } else {
                    ListedObjects::all()
                }
            };
            fixture.authz.listings([listed(), listed()]);
            let browse = fixture.search(SearchQuery::default()).await;
            let ranked = fixture.search(SearchQuery::new("note")).await;

            // Both result shapes hold the allowed note only.
            assert_eq!(hit_updates(&browse), [(allowed, at_seconds(42))]);
            assert_eq!(hit_updates(&ranked), [(allowed, at_seconds(42))]);
        }
        // The provider was never asked about the denied note, in any path.
        let seen = seen.lock().unwrap().clone();
        assert!(seen.contains(&allowed), "{seen:?}");
        assert!(!seen.contains(&denied), "{seen:?}");
    }

    // search-ranked-refill group 1: baselines for the ranked path. Notes are
    // `object(1)`, `object(2)`, ...; with identical text the lexical rank of
    // `object(n)` is `n`, because `updated_at` falls as `n` rises.

    /// What the `RefillResolver`s were asked for: every id in call order, and the type and
    /// size of each call.
    #[derive(Default)]
    struct RefillLog {
        ids: Mutex<Vec<Uuid>>,
        calls: Mutex<Vec<(&'static str, usize)>>,
        /// The account whose resolver calls omit `missing`; every caller's when `None`.
        omit_for: Mutex<Option<stube_sdk::AccountId>>,
        /// The account and size of each resolver call.
        callers: Mutex<Vec<(Option<stube_sdk::AccountId>, usize)>>,
        /// The pool every call takes a connection of, as a module's resolver does.
        takes: Mutex<Option<Db>>,
        /// Ids the resolver no longer answers, as after it checked access again.
        revoked: Mutex<BTreeSet<Uuid>>,
        /// Run once, after the answer to the first call that names the id is made.
        after: Mutex<Option<(Uuid, Hook)>>,
        /// The switches the service reads.
        modules: Mutex<Option<Arc<crate::testing::EnabledModules>>>,
    }

    type Hook = Box<dyn FnOnce() + Send>;

    impl RefillLog {
        fn lock(&self) -> std::sync::LockResult<std::sync::MutexGuard<'_, Vec<Uuid>>> {
            self.ids.lock()
        }
    }

    type RefillSeen = Arc<RefillLog>;

    /// One page of a walk: the item ids and the next cursor.
    type RefillPage = (Vec<Uuid>, Option<String>);

    /// The 200 items of a hybrid post-filter query over `refill_seed(300)` and
    /// `refill_embed(300, true)`: reciprocal rank fusion over the lexical ranks `n` and the
    /// semantic ranks `7n mod 300 + 1`, every survivor scored. Derived by evaluating
    /// `rank::fuse`'s `f32` arithmetic and tie-breaks outside Rust.
    #[rustfmt::skip]
    const POST_FILTER_HYBRID_GOLDEN: [u128; 200] = [
        1, 2, 3, 4, 43, 5, 6, 44, 7, 8, 86, 45, 9, 10, 46, 11, 87, 129, 12, 47, //
        13, 14, 88, 172, 48, 15, 130, 300, 16, 49, 215, 89, 17, 173, 18, 50, 258, 131, 19, 90, //
        51, 20, 216, 21, 132, 174, 52, 22, 91, 259, 23, 53, 24, 217, 92, 133, 25, 54, 175, 26, //
        55, 27, 260, 93, 134, 28, 56, 218, 29, 176, 94, 30, 57, 31, 135, 261, 58, 95, 32, 219, //
        177, 33, 59, 34, 136, 96, 60, 35, 262, 36, 61, 178, 97, 220, 37, 137, 62, 38, 98, 39, //
        63, 179, 40, 138, 263, 64, 221, 99, 41, 65, 42, 139, 100, 180, 66, 264, 222, 67, 101, 140, //
        68, 181, 102, 69, 141, 223, 265, 70, 103, 182, 71, 142, 104, 72, 224, 266, 73, 105, 183, 143, //
        74, 106, 75, 225, 144, 184, 76, 267, 107, 77, 108, 145, 78, 185, 226, 109, 79, 268, 146, 80, //
        110, 186, 227, 81, 147, 111, 82, 269, 187, 83, 112, 148, 228, 84, 113, 85, 149, 188, 270, 114, //
        229, 150, 115, 189, 271, 116, 151, 230, 190, 117, 152, 118, 272, 231, 191, 153, 119, 120, 154, 192,
    ];

    /// A resolver for `kind` that omits `missing` and records every id it is asked for.
    struct RefillResolver {
        kind: &'static str,
        missing: Arc<BTreeSet<Uuid>>,
        seen: RefillSeen,
    }

    impl ObjectResolver for RefillResolver {
        fn object_type(&self) -> &'static str {
            self.kind
        }

        fn resolve<'a>(
            &'a self,
            _ctx: &'a ModuleCtx,
            scope: &'a TxScope,
            ids: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
            self.seen
                .lock()
                .unwrap()
                .extend(ids.iter().map(GlobalId::uuid));
            self.seen.calls.lock().unwrap().push((self.kind, ids.len()));
            let caller = match scope.actor() {
                stube_sdk::Actor::Principal(principal) => principal.account_id(),
                _ => None,
            };
            self.seen.callers.lock().unwrap().push((caller, ids.len()));
            let omitting = self
                .seen
                .omit_for
                .lock()
                .unwrap()
                .is_none_or(|account| Some(account) == caller);
            let revoked = self.seen.revoked.lock().unwrap().clone();
            let summaries = ids
                .iter()
                .filter(|id| !(omitting && self.missing.contains(&id.uuid())))
                .filter(|id| !revoked.contains(&id.uuid()))
                .map(|id| {
                    ObjectSummary::new(
                        id.clone(),
                        self.kind,
                        format!("Note {}", id.uuid()),
                        "note",
                        at(),
                        format!("/notes/{}", id.uuid()),
                    )
                })
                .collect();
            let mut after = self.seen.after.lock().unwrap();
            if after
                .as_ref()
                .is_some_and(|(named, _)| ids.iter().any(|id| id.uuid() == *named))
            {
                let (_, hook) = after.take().unwrap();
                hook();
            }
            let takes = self.seen.takes.lock().unwrap().clone();
            Box::pin(async move {
                if let Some(db) = takes {
                    let tx = db.instance_tx().await;
                    tx.map_err(|error| Problem::internal(&error))?;
                }
                Ok(summaries)
            })
        }
    }

    /// What the query embedder of a test answers.
    #[derive(Debug, Clone, Default)]
    enum Embeds {
        /// No embedder is registered.
        Never,
        /// The vector `[1, 0, 0, 0]`.
        #[default]
        Fixed,
        /// An error, as from a stopped worker, counting the calls.
        Fails(Arc<std::sync::atomic::AtomicUsize>),
        /// Nothing, as a worker that hangs.
        Hangs,
    }

    impl From<bool> for Embeds {
        fn from(embedder: bool) -> Self {
            if embedder { Self::Fixed } else { Self::Never }
        }
    }

    /// An embedder for `clip-vit-b32`.
    struct RefillEmbedder(Embeds);

    impl QueryEmbedder for RefillEmbedder {
        fn space(&self) -> EmbeddingSpace {
            EmbeddingSpace::new("clip-vit-b32", 4, 0.3)
        }

        fn embed_query<'a>(
            &'a self,
            _text: &'a str,
        ) -> BoxFuture<'a, Result<Vec<f32>, SearchError>> {
            Box::pin(async {
                match &self.0 {
                    Embeds::Fails(calls) => {
                        calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        Err(SearchError::Storage("ml-unavailable".to_owned()))
                    }
                    Embeds::Hangs => std::future::pending().await,
                    Embeds::Fixed | Embeds::Never => Ok(vec![1.0, 0.0, 0.0, 0.0]),
                }
            })
        }
    }

    /// The `Notes` module with a recording resolver and, optionally, a query embedder.
    struct RefillNotes {
        missing: Arc<BTreeSet<Uuid>>,
        seen: RefillSeen,
        embedder: Embeds,
        memo: bool,
    }

    impl Module for RefillNotes {
        fn manifest(&self) -> Manifest {
            Notes::new(BTreeSet::new()).manifest()
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(
                SearchSource::new("notes/note", Arc::new(NoDocuments)).space(EmbeddingSpace::new(
                    "clip-vit-b32",
                    4,
                    0.3,
                )),
            );
            c.add(
                AuthzTypeDef::new("note")
                    .permission("view", Vec::<&str>::new())
                    .visibility("view"),
            );
            c.add::<Box<dyn ObjectResolver>>(Box::new(RefillResolver {
                kind: "notes/note",
                missing: self.missing.clone(),
                seen: self.seen.clone(),
            }));
            if self.memo {
                c.add(SearchSource::new("notes/memo", Arc::new(NoDocuments)));
                c.add(
                    AuthzTypeDef::new("memo")
                        .permission("view", Vec::<&str>::new())
                        .visibility("view"),
                );
                c.add::<Box<dyn ObjectResolver>>(Box::new(RefillResolver {
                    kind: "notes/memo",
                    missing: self.missing.clone(),
                    seen: self.seen.clone(),
                }));
            }
            if !matches!(self.embedder, Embeds::Never) {
                c.add::<Box<dyn QueryEmbedder>>(Box::new(RefillEmbedder(self.embedder.clone())));
            }
            Ok(())
        }
    }

    /// A cursor service that seals without a nonce, so tests can compare payloads, and
    /// binds principal, operation and query fingerprint the way the real one does.
    struct RefillCursors;

    impl Cursors for RefillCursors {
        fn seal(
            &self,
            principal: &Principal,
            op: &str,
            query_fp: [u8; 32],
            keyset: &serde_json::Value,
        ) -> Result<String, Problem> {
            Ok(serde_json::json!({
                "principal": principal,
                "op": op,
                "fp": query_fp.to_vec(),
                "keyset": keyset,
            })
            .to_string())
        }

        fn open(
            &self,
            principal: &Principal,
            op: &str,
            query_fp: [u8; 32],
            cursor: &str,
        ) -> Result<serde_json::Value, Problem> {
            let sealed: serde_json::Value =
                serde_json::from_str(cursor).map_err(|_| crate::cursor::invalid_cursor())?;
            let bound = sealed["principal"] == serde_json::json!(principal)
                && sealed["op"] == op
                && sealed["fp"] == serde_json::json!(query_fp.to_vec());
            if bound {
                Ok(sealed["keyset"].clone())
            } else {
                Err(crate::cursor::invalid_cursor())
            }
        }
    }

    /// The contributions of `RefillNotes`.
    fn refill_contributions(
        missing: BTreeSet<Uuid>,
        seen: &RefillSeen,
        embedder: Embeds,
        memo: bool,
    ) -> AllContributions {
        let mut registry = Registry::default();
        registry
            .register(Box::new(RefillNotes {
                missing: Arc::new(missing),
                seen: seen.clone(),
                embedder,
                memo,
            }))
            .unwrap();
        registry.provide(Capability::Search);
        registry.provide(Capability::Authz);
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let mut validators = Validators::new();
        stube_authz::AuthzTypeValidator::register(&mut validators).unwrap();
        validators
            .register::<Box<dyn QueryEmbedder>>(Box::new(crate::spaces::QueryEmbedderValidator))
            .unwrap();
        contributions::collect(&order, &validators)
            .unwrap()
            .contributions
    }

    /// A migrated household whose service seals cursors through `RefillCursors` and uses
    /// the default configuration, with no response floor, after `tune` changed it.
    async fn refill_fixture(
        missing: BTreeSet<Uuid>,
        embedder: impl Into<Embeds>,
        tune: impl FnOnce(&mut SearchConfig),
    ) -> (Fixture, RefillSeen) {
        refill_fixture_of(missing, embedder, false, tune).await
    }

    /// `refill_fixture` that, with `memo`, also registers the `notes/memo` type.
    async fn refill_fixture_of(
        missing: BTreeSet<Uuid>,
        embedder: impl Into<Embeds>,
        memo: bool,
        tune: impl FnOnce(&mut SearchConfig),
    ) -> (Fixture, RefillSeen) {
        let seen = RefillSeen::default();
        let contributions = refill_contributions(missing, &seen, embedder.into(), memo);
        let authz = Arc::new(crate::testing::Grants::default());
        let test_db = TestDb::with_max_connections(5).await.unwrap();
        migrate(
            test_db.db(),
            &[
                stube_db::core_migrations(),
                stube_jobs::migrations(),
                crate::migrations(),
            ],
        )
        .await
        .unwrap();
        let household = Households::new(test_db.db().clone())
            .create("home")
            .await
            .unwrap()
            .id;
        let contributions = Arc::new(contributions);
        let mut registry = KindRegistry::from_contributions(&contributions, |_| true);
        registry.register(
            CORE_ID,
            JobKind::new(SEARCH_INDEX_JOB, Arc::new(Noop)).lease(Duration::from_secs(30)),
        );
        let mut config = SearchConfig {
            post_filter_floor_ms: 0,
            semantic_floor_ms: 0,
            ..SearchConfig::default()
        };
        tune(&mut config);
        let modules = Arc::new(crate::testing::EnabledModules::for_sources(&contributions));
        *seen.modules.lock().unwrap() = Some(Arc::clone(&modules));
        let service = Arc::new(
            SearchService::new(
                test_db.db().clone(),
                Arc::new(registry),
                &contributions,
                &SharedMetrics::default(),
                &config,
                authz.clone(),
                modules,
            )
            .with_query_services(contributions, Arc::new(RefillCursors)),
        );
        let principal = Principal::mint(
            PrincipalKind::User,
            Jti::new("search-query-test"),
            ["core:read", "notes:read"].into_iter().collect::<Scopes>(),
        )
        .with_household_id(household);
        register_query_context(&service);
        let fixture = Fixture {
            test_db,
            service,
            household,
            authz,
            principal,
        };
        (fixture, seen)
    }

    /// Indexes `count` notes titled `alpha` with `facets`.
    async fn refill_seed(fixture: &Fixture, count: i32, facets: serde_json::Value) {
        let mut tx = fixture.begin().await;
        sqlx::query(
            "INSERT INTO core.search_documents \
             (household_id, object_id, kind, revision, title, body, lang, facets, \
              created_at, updated_at, generation, tsv) \
             SELECT $1, ('00000000-0000-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, \
                    'notes/note', 1, 'alpha', 'body', 'simple', $3, \
                    to_timestamp(1700000000 + $2 - n), to_timestamp(1700000000 + $2 - n), 1, \
                    to_tsvector('simple', 'alpha body') \
             FROM generate_series(1, $2) AS n",
        )
        .bind(fixture.household)
        .bind(count)
        .bind(facets)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Embeds the first `count` notes in `clip-vit-b32` at the angle `0.12 degrees * rank`
    /// from the query vector, so distances differ and the semantic rank is `rank`: `n`
    /// itself, or `7n mod count + 1` when `permuted` (a permutation for 300 notes).
    async fn refill_embed(fixture: &Fixture, count: i32, permuted: bool) {
        let mut tx = fixture.begin().await;
        sqlx::query(
            "INSERT INTO core.search_embeddings (household_id, object_id, space, embedding) \
             SELECT $1, ('00000000-0000-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, \
                    'clip-vit-b32', format('[%s,%s,0,0]', cos(a), sin(a))::vector \
             FROM (SELECT n, radians(0.12::float8 * (CASE WHEN $3 THEN (n * 7) % $2 + 1 ELSE n END)) AS a \
                   FROM generate_series(1, $2) AS n) angles",
        )
        .bind(fixture.household)
        .bind(count)
        .bind(permuted)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    fn refill_ids(range: std::ops::RangeInclusive<u128>) -> Vec<Uuid> {
        range.map(object).collect()
    }

    fn refill_ids_of(values: &[u128]) -> Vec<Uuid> {
        values.iter().copied().map(object).collect()
    }

    fn refill_grant(fixture: &Fixture, range: std::ops::RangeInclusive<u128>, allowed: bool) {
        for id in refill_ids(range) {
            fixture.authz.grant(id, allowed);
        }
    }

    fn refill_query(limit: u32, mode: Option<SearchMode>) -> SearchQuery {
        let mut query = SearchQuery::new("alpha");
        query.limit = Some(limit);
        query.mode = mode;
        query
    }

    /// Follows `query` through its cursors, queueing `listing` before every request.
    async fn refill_pages(
        fixture: &Fixture,
        listing: impl Fn() -> ListedObjects,
        mut query: SearchQuery,
    ) -> Vec<RefillPage> {
        let mut pages = Vec::new();
        loop {
            fixture.authz.listing(listing());
            let page = fixture.search(query.clone()).await;
            let ids = page.items.iter().map(|hit| hit.id.uuid()).collect();
            pages.push((ids, page.next_cursor.clone()));
            let Some(cursor) = page.next_cursor else {
                return pages;
            };
            assert!(pages.len() < 20, "the cursors never end");
            query.cursor = Some(cursor);
        }
    }

    fn refill_sizes(pages: &[RefillPage]) -> Vec<usize> {
        pages.iter().map(|(ids, _)| ids.len()).collect()
    }

    fn refill_items(pages: &[RefillPage]) -> Vec<Uuid> {
        pages.iter().flat_map(|(ids, _)| ids.clone()).collect()
    }

    // A query holds no connection while a resolver or a module switch takes one.

    /// Holds every connection of the fixture's pool but one, and makes the resolvers and
    /// the module switches take one each, until the returned transactions are dropped.
    async fn one_free_connection(
        fixture: &Fixture,
        seen: &RefillSeen,
    ) -> Vec<stube_db::InstanceTx> {
        let db = fixture.test_db.db();
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(db.instance_tx().await.unwrap());
        }
        *seen.takes.lock().unwrap() = Some(db.clone());
        seen.modules
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .read_from(db.clone());
        held
    }

    async fn found_items(fixture: &Fixture, query: SearchQuery) -> Vec<Uuid> {
        fixture.authz.listing(ListedObjects::all());
        let page = fixture.search(query).await;
        page.items.iter().map(|hit| hit.id.uuid()).collect()
    }

    fn browse_query(limit: u32) -> SearchQuery {
        let mut query = SearchQuery::default();
        query.limit = Some(limit);
        query
    }

    #[tokio::test]
    async fn ranked_search_needs_one_connection_over_several_rounds() {
        let missing = refill_ids(1..=30).into_iter().collect();
        let (fixture, seen) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 60, serde_json::json!({"topic": ["a"]})).await;
        refill_grant(&fixture, 1..=60, true);
        let _held = one_free_connection(&fixture, &seen).await;

        let mut query = refill_query(20, None);
        query.facets = vec!["topic".to_owned()];

        assert_eq!(found_items(&fixture, query).await, refill_ids(31..=50));
    }

    #[tokio::test]
    async fn near_titles_are_read_after_the_resolvers_on_one_connection() {
        // No word hit answers, so the titles are looked up after the resolvers were asked.
        let missing = refill_ids(1..=10).into_iter().collect();
        let (fixture, seen) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 10, serde_json::json!({})).await;
        refill_grant(&fixture, 1..=10, true);
        let _held = one_free_connection(&fixture, &seen).await;

        assert_eq!(
            found_items(&fixture, refill_query(5, None)).await,
            Vec::<Uuid>::new()
        );
    }

    #[tokio::test]
    async fn browse_needs_one_connection_over_several_batches() {
        let missing = refill_ids(1..=10).into_iter().collect();
        let (fixture, seen) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 20, serde_json::json!({})).await;
        refill_grant(&fixture, 1..=20, true);
        let _held = one_free_connection(&fixture, &seen).await;

        assert_eq!(
            found_items(&fixture, browse_query(1)).await,
            refill_ids(11..=11)
        );
    }

    #[tokio::test]
    async fn a_reopened_transaction_is_the_searchers_own() {
        let missing = refill_ids(1..=4).into_iter().collect();
        let (fixture, seen) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 12, serde_json::json!({})).await;
        refill_grant(&fixture, 1..=12, true);
        // The second batch holds notes only another person may view.
        let other = Principal::mint(
            PrincipalKind::User,
            Jti::new("someone-else"),
            ["core:read", "notes:read"].into_iter().collect::<Scopes>(),
        )
        .with_household_id(fixture.household);
        for id in refill_ids(5..=8) {
            fixture.authz.grant_for(&other, id, true);
            fixture.authz.grant_for(&fixture.principal, id, false);
        }
        let _held = one_free_connection(&fixture, &seen).await;

        // Rows that show again after the reopen prove the household is set.
        assert_eq!(
            found_items(&fixture, browse_query(1)).await,
            refill_ids(9..=9)
        );
        assert!(
            refill_ids(5..=8)
                .iter()
                .all(|id| !seen.lock().unwrap().contains(id))
        );
    }

    #[tokio::test]
    async fn access_taken_away_between_batches_hides_the_note() {
        let missing = refill_ids(1..=4).into_iter().collect();
        let (fixture, seen) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 12, serde_json::json!({})).await;
        refill_grant(&fixture, 1..=12, true);
        let authz = Arc::clone(&fixture.authz);
        *seen.after.lock().unwrap() =
            Some((object(4), Box::new(move || authz.grant(object(5), false))));

        assert_eq!(
            found_items(&fixture, browse_query(1)).await,
            refill_ids(6..=6)
        );
        assert!(!seen.lock().unwrap().contains(&object(5)));
    }

    #[tokio::test]
    async fn a_module_switched_off_between_batches_shows_nothing_more() {
        let missing = refill_ids(1..=4).into_iter().collect();
        let (fixture, seen) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 12, serde_json::json!({})).await;
        refill_grant(&fixture, 1..=12, true);
        let modules = Arc::clone(seen.modules.lock().unwrap().as_ref().unwrap());
        *seen.after.lock().unwrap() = Some((object(4), Box::new(move || modules.disable(MODULE))));

        assert_eq!(
            found_items(&fixture, browse_query(1)).await,
            Vec::<Uuid>::new()
        );
        assert!(!seen.lock().unwrap().contains(&object(5)));
    }

    #[tokio::test]
    async fn a_module_switched_off_between_prefiltered_batches_shows_nothing_more() {
        let missing = refill_ids(1..=4).into_iter().collect();
        let (fixture, seen) = refill_fixture(missing, false, |config| config.scan_window = 4).await;
        refill_seed(&fixture, 12, serde_json::json!({})).await;
        refill_grant(&fixture, 1..=12, true);
        let modules = Arc::clone(seen.modules.lock().unwrap().as_ref().unwrap());
        *seen.after.lock().unwrap() = Some((object(4), Box::new(move || modules.disable(MODULE))));
        fixture
            .authz
            .listing(ListedObjects::page(refill_ids(1..=12), None));

        let page = fixture.search(browse_query(1)).await;

        assert_eq!(page.items.len(), 0);
        assert!(!seen.lock().unwrap().contains(&object(5)));
    }

    #[tokio::test]
    async fn a_module_switched_off_between_rounds_shows_nothing_more() {
        let missing = refill_ids(1..=4).into_iter().collect();
        let (fixture, seen) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 60, serde_json::json!({})).await;
        refill_grant(&fixture, 1..=60, true);
        let modules = Arc::clone(seen.modules.lock().unwrap().as_ref().unwrap());
        // The first round of a page of twelve ends at the thirteenth note.
        *seen.after.lock().unwrap() = Some((object(13), Box::new(move || modules.disable(MODULE))));

        assert_eq!(
            found_items(&fixture, refill_query(12, None)).await,
            refill_ids(5..=13)
        );
        assert!(!seen.lock().unwrap().contains(&object(14)));
    }

    // A worker that is missing or slow (photo-intelligence D20).

    fn failing() -> (Embeds, Arc<std::sync::atomic::AtomicUsize>) {
        let calls = Arc::default();
        (Embeds::Fails(Arc::clone(&calls)), calls)
    }

    /// Three notes with the word `alpha`, all embedded, of which the caller may view 1 and 2.
    async fn degraded_fixture(embeds: Embeds, memo: bool) -> Fixture {
        let (fixture, _) = refill_fixture_of(BTreeSet::new(), embeds, memo, |_| {}).await;
        refill_seed(&fixture, 3, serde_json::json!({})).await;
        refill_embed(&fixture, 3, false).await;
        refill_grant(&fixture, 1..=2, true);
        refill_grant(&fixture, 3..=3, false);
        fixture.authz.listing(ListedObjects::all());
        fixture
    }

    fn found(page: &SearchPage) -> Vec<Uuid> {
        page.items.iter().map(|hit| hit.id.uuid()).collect()
    }

    #[tokio::test]
    async fn hybrid_degrades_to_lexical_when_embedder_fails() {
        for mode in [None, Some(SearchMode::Hybrid)] {
            let fixture = degraded_fixture(failing().0, false).await;

            let page = fixture.search(refill_query(20, mode)).await;

            assert_eq!(found(&page), refill_ids(1..=2), "{mode:?}");
            assert!(!page.semantic, "{mode:?}");
            assert_eq!(fixture.service.degraded.get(), 1, "{mode:?}");
        }
    }

    #[tokio::test]
    async fn an_answer_says_whether_vectors_took_part() {
        for (mode, semantic) in [
            (None, true),
            (Some(SearchMode::Hybrid), true),
            (Some(SearchMode::Semantic), true),
            (Some(SearchMode::Lexical), false),
        ] {
            let fixture = degraded_fixture(Embeds::Fixed, false).await;

            let page = fixture.search(refill_query(20, mode)).await;

            assert_eq!(found(&page), refill_ids(1..=2), "{mode:?}");
            assert_eq!(page.semantic, semantic, "{mode:?}");
        }
    }

    #[tokio::test]
    async fn semantic_mode_is_503_when_embedder_fails() {
        let fixture = degraded_fixture(failing().0, false).await;

        let refused = fixture
            .service
            .query(
                &fixture.principal,
                refill_query(20, Some(SearchMode::Semantic)),
            )
            .await
            .unwrap_err();

        assert_eq!(
            refused.type_uri(),
            "urn:stube:problem:search:semantic-unavailable"
        );
        assert_eq!(refused.status(), http::StatusCode::SERVICE_UNAVAILABLE);
        assert!(
            format!("{refused:?}").contains(r#""retry-after": "30""#),
            "{refused:?}"
        );
    }

    #[tokio::test]
    async fn slow_embedder_times_out_after_two_seconds() {
        let fixture = degraded_fixture(Embeds::Hangs, false).await;
        let started = std::time::Instant::now();

        let page = tokio::time::timeout(
            Duration::from_secs(10),
            fixture.search(refill_query(20, None)),
        )
        .await
        .expect("the search does not wait for the worker for ever");

        assert_eq!(found(&page), refill_ids(1..=2));
        assert!(started.elapsed() >= Duration::from_secs(2));
    }

    #[tokio::test]
    async fn degraded_results_still_authorization_filtered() {
        let fixture = degraded_fixture(failing().0, false).await;

        let page = fixture.search(refill_query(20, None)).await;

        assert!(!found(&page).contains(&object(3)));
        assert_eq!(page.next_cursor, None);
    }

    /// The fixture's pool has five connections.
    #[tokio::test]
    async fn text_is_embedded_before_the_transaction() {
        let fixture = degraded_fixture(Embeds::Hangs, false).await;
        let service = Arc::clone(&fixture.service);
        let principal = fixture.principal.clone();
        let searches: Vec<_> = (0..8)
            .map(|_| {
                let (service, principal) = (Arc::clone(&service), principal.clone());
                tokio::spawn(async move { service.query(&principal, refill_query(20, None)).await })
            })
            .collect();
        tokio::time::sleep(Duration::from_millis(500)).await;

        let other = tokio::time::timeout(Duration::from_millis(500), fixture.begin()).await;

        assert!(other.is_ok(), "waiting searches hold no connection");
        for search in searches {
            search.abort();
        }
    }

    #[tokio::test]
    async fn a_search_without_a_type_that_has_vectors_asks_no_embedder() {
        let (embeds, calls) = failing();
        let fixture = degraded_fixture(embeds, true).await;
        let mut query = refill_query(20, None);
        query.types = vec!["notes/memo".to_owned()];

        let page = fixture.search(query).await;

        assert_eq!(found(&page), Vec::<Uuid>::new());
        assert!(!page.semantic);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(fixture.service.degraded.get(), 0);
    }

    // Post-filter pins (task 1.1). Every request lists `ListedObjects::all()`, so the
    // path is post-filter; no embedder is registered unless a test says so.

    #[tokio::test]
    async fn post_filter_cut_stays_200_when_the_first_200_are_omitted() {
        let missing = refill_ids(1..=200).into_iter().collect();
        let (fixture, _) = refill_fixture(missing, false, |config| {
            config.ranked_render_budget = 600;
        })
        .await;
        refill_seed(&fixture, 201, serde_json::json!({})).await;
        refill_grant(&fixture, 1..=201, true);

        let pages = refill_pages(&fixture, ListedObjects::all, refill_query(20, None)).await;

        assert_eq!(pages, [(Vec::new(), None)]);
    }

    #[tokio::test]
    async fn ranked_post_filter_shown_cap_is_200() {
        let (fixture, _) = refill_fixture(BTreeSet::new(), false, |_| {}).await;
        refill_seed(&fixture, 300, serde_json::json!({})).await;
        refill_grant(&fixture, 1..=300, true);

        let pages = refill_pages(&fixture, ListedObjects::all, refill_query(30, None)).await;

        assert_eq!(refill_sizes(&pages), [30, 30, 30, 30, 30, 30, 20]);
        assert!(pages[..6].iter().all(|(_, cursor)| cursor.is_some()));
        assert_eq!(pages[6].1, None);
        assert_eq!(refill_items(&pages), refill_ids(1..=200));
    }

    #[tokio::test]
    async fn ranked_hybrid_post_filter_order_and_cut_are_unchanged() {
        let (fixture, _) = refill_fixture(BTreeSet::new(), true, |_| {}).await;
        refill_seed(&fixture, 300, serde_json::json!({})).await;
        refill_embed(&fixture, 300, true).await;
        refill_grant(&fixture, 1..=300, true);

        let query = refill_query(100, Some(SearchMode::Hybrid));
        let pages = refill_pages(&fixture, ListedObjects::all, query).await;

        assert_eq!(refill_sizes(&pages), [100, 100]);
        assert!(pages[0].1.is_some());
        assert_eq!(pages[1].1, None);
        assert_eq!(
            refill_items(&pages),
            refill_ids_of(&POST_FILTER_HYBRID_GOLDEN)
        );
    }

    #[tokio::test]
    async fn ranked_scan_window_crowding_is_unchanged() {
        for (window, expected) in [(100, Vec::new()), (500, refill_ids(101..=101))] {
            let (fixture, _) =
                refill_fixture(BTreeSet::new(), false, |config| config.scan_window = window).await;
            refill_seed(&fixture, 101, serde_json::json!({})).await;
            refill_grant(&fixture, 1..=100, false);
            refill_grant(&fixture, 101..=101, true);

            // A quoted word asks for exactly that: no near titles reach past the window.
            let mut query = refill_query(20, None);
            query.text = "\"alpha\"".to_owned();
            let pages = refill_pages(&fixture, ListedObjects::all, query).await;

            assert_eq!(pages, [(expected, None)], "scan_window {window}");
        }
    }

    #[tokio::test]
    async fn ranked_denied_candidates_do_not_spend_the_budget_on_the_post_filter_path() {
        let (fixture, seen) = refill_fixture(BTreeSet::new(), false, |config| {
            config.ranked_render_budget = 200;
        })
        .await;
        refill_seed(&fixture, 305, serde_json::json!({})).await;
        refill_grant(&fixture, 1..=300, false);
        refill_grant(&fixture, 301..=305, true);

        let pages = refill_pages(&fixture, ListedObjects::all, refill_query(20, None)).await;

        assert_eq!(pages, [(refill_ids(301..=305), None)]);
        assert_eq!(*seen.lock().unwrap(), refill_ids(301..=305));
    }

    // Looking further for the semantic list (photo-intelligence D20). Notes 1 to 600 are
    // somebody else's and nearer to the search text than the caller's, which follow.

    const PRIVATE: u128 = 600;

    /// `own` notes of the caller behind the private ones.
    async fn behind_private(own: u128, tune: impl FnOnce(&mut SearchConfig)) -> Fixture {
        let (fixture, _) = refill_fixture(BTreeSet::new(), true, tune).await;
        let count = i32::try_from(PRIVATE + own).unwrap();
        refill_seed(&fixture, count, serde_json::json!({"year": ["2025"]})).await;
        let mut tx = fixture.begin().await;
        sqlx::query(
            "INSERT INTO core.search_embeddings (household_id, object_id, space, embedding) \
             SELECT $1, ('00000000-0000-7000-8000-' || lpad(to_hex(n), 12, '0'))::uuid, \
                    'clip-vit-b32', format('[%s,%s,0,0]', cos(a), sin(a))::vector \
             FROM (SELECT n, radians(0.04::float8 * n) AS a FROM generate_series(1, $2) AS n) angles",
        )
        .bind(fixture.household)
        .bind(count)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        refill_grant(&fixture, 1..=PRIVATE, false);
        refill_grant(&fixture, PRIVATE + 1..=PRIVATE + own, true);
        fixture
    }

    async fn delete_private(fixture: &Fixture) {
        let mut tx = fixture.begin().await;
        sqlx::query("DELETE FROM core.search_documents WHERE object_id <= $1")
            .bind(object(PRIVATE))
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    fn by_meaning(limit: u32) -> SearchQuery {
        let mut query = refill_query(limit, Some(SearchMode::Semantic));
        query.facets = vec!["year".to_owned()];
        query
    }

    /// The one answer to `query` for a caller above `prefilter_limit`, as it is sent.
    async fn sent(fixture: &Fixture, query: SearchQuery) -> SearchPage {
        fixture.authz.listing(ListedObjects::all());
        fixture.search(query).await
    }

    #[tokio::test]
    async fn own_match_behind_600_private_ones_below_the_limit() {
        let fixture = behind_private(1, |_| {}).await;
        let own = || ListedObjects::page(vec![object(PRIVATE + 1)], None);

        let pages = refill_pages(&fixture, own, by_meaning(20)).await;

        assert_eq!(pages, [(vec![object(PRIVATE + 1)], None)]);
    }

    #[tokio::test]
    async fn own_match_behind_600_private_ones_above_the_limit() {
        let fixture = behind_private(1, |_| {}).await;

        let pages = refill_pages(&fixture, ListedObjects::all, by_meaning(20)).await;

        assert_eq!(pages, [(vec![object(PRIVATE + 1)], None)]);
    }

    #[tokio::test]
    async fn hidden_matches_change_neither_results_counts_nor_continuation() {
        // The second window is smaller than the caller's 300 matches.
        for window in [500, 100] {
            let fixture = behind_private(300, |config| config.scan_window = window).await;
            let mut answers = Vec::new();
            for private in [true, false] {
                if !private {
                    delete_private(&fixture).await;
                }
                let mut pages: Vec<SearchPage> = Vec::new();
                loop {
                    let mut query = by_meaning(30);
                    query.cursor = pages.last().and_then(|page| page.next_cursor.clone());
                    if !pages.is_empty() && query.cursor.is_none() {
                        break;
                    }
                    pages.push(sent(&fixture, query).await);
                }
                answers.push(pages);
            }
            let shown: usize = answers[1].iter().map(|page| page.items.len()).sum();
            assert_eq!(shown, usize::try_from(window.min(200)).unwrap());
            assert_eq!(
                answers[1][0].facets[0].values[0].count,
                u64::from(window.min(300))
            );
            assert_eq!(answers[0], answers[1], "scan_window {window}");
        }
    }

    #[tokio::test]
    async fn the_bound_is_not_revealed() {
        let fixture = behind_private(1, |config| config.semantic_scan_max = 550).await;

        // The caller's only match lies behind the bound; then there is none at all.
        let mut answers = vec![sent(&fixture, by_meaning(20)).await];
        let mut tx = fixture.begin().await;
        sqlx::query("DELETE FROM core.search_documents WHERE object_id = $1")
            .bind(object(PRIVATE + 1))
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        answers.push(sent(&fixture, by_meaning(20)).await);

        assert_eq!(answers[0].items, []);
        assert_eq!(answers[0], answers[1]);
    }

    #[tokio::test]
    async fn the_floor_covers_the_longest_search() {
        use TimingEvent::{Batch, Pad};
        let fixture = behind_private(300, |config| config.semantic_floor_ms = 400).await;
        for (private, checks) in [
            (true, vec![Batch(900), Pad]),
            (false, vec![Batch(300), Pad]),
        ] {
            if !private {
                delete_private(&fixture).await;
            }
            crate::testing::take_timing();
            let started = std::time::Instant::now();

            sent(&fixture, by_meaning(20)).await;

            assert!(started.elapsed() >= Duration::from_millis(400));
            assert_eq!(crate::testing::take_timing(), checks);
        }
    }

    /// Indexes the note `object(n)` with `title`, in the current index version.
    async fn titled_seed(fixture: &Fixture, n: u128, title: &str) {
        let mut tx = fixture.begin().await;
        sqlx::query(
            "INSERT INTO core.search_documents \
             (household_id, object_id, kind, revision, title, body, lang, facets, \
              created_at, updated_at, generation, tsv, fold) \
             VALUES ($1, $2, 'notes/note', 1, $3, '', 'simple', '{}', now(), now(), 1, \
                     core.search_tsv3('simple', $3, ''), $4)",
        )
        .bind(fixture.household)
        .bind(object(n))
        .bind(title)
        .bind(INDEX_FOLD)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// What `query` finds among five notes titled `hidden_title` the caller may not view
    /// and the visible `visible_title` note, on the post-filter path (`prefilter` false) or
    /// the pre-filter one. With `hidden` false the hidden notes are not indexed at all.
    async fn titles_found(
        query: &str,
        hidden: Option<&str>,
        visible_title: &str,
        prefilter: bool,
    ) -> Vec<Uuid> {
        let (fixture, _) = refill_fixture(BTreeSet::new(), false, |_| {}).await;
        if let Some(title) = hidden {
            for n in 1..=5 {
                titled_seed(&fixture, n, title).await;
                fixture.authz.grant(object(n), false);
            }
        }
        titled_seed(&fixture, 6, visible_title).await;
        fixture.authz.grant(object(6), true);
        let mut search = SearchQuery::new(query);
        search.limit = Some(20);
        let listing = if prefilter {
            ListedObjects::page(vec![object(6)], None)
        } else {
            ListedObjects::all()
        };
        fixture.authz.listing(listing);
        let page = fixture.search(search).await;
        page.items.iter().map(|hit| hit.id.uuid()).collect()
    }

    #[tokio::test]
    async fn hits_the_caller_may_not_view_do_not_decide_near_titles() {
        for (query, hidden, visible) in [
            // Five hidden word hits would hold back the title that contains the word ...
            ("vertrag", "Vertrag", "Mietvertrag"),
            // ... and one hidden word hit the misspelling.
            ("Mietvertag", "Mietvertag", "Mietvertrag"),
            // ... and five hidden titles that contain it do not hold back the misspelling.
            ("mietvertag", "Altmietvertag", "Mietvertrag"),
        ] {
            for prefilter in [false, true] {
                let with = titles_found(query, Some(hidden), visible, prefilter).await;
                let without = titles_found(query, None, visible, prefilter).await;

                assert_eq!(with, [object(6)], "`{query}`, prefilter {prefilter}");
                assert_eq!(with, without, "`{query}`, prefilter {prefilter}");
            }
        }
    }

    #[test]
    fn taking_a_near_title_out_leaves_the_order_of_the_word_hits() {
        let at = |id: u128, updated: i64| Candidate {
            object_id: object(id),
            kind: "notes/note".to_owned(),
            updated_at: OffsetDateTime::from_unix_timestamp(updated).unwrap(),
        };
        // Lexical [A, B], semantic [B, T, A]: B scores above A. A is the newer, so the two
        // would tie, and A would come first, had T left the semantic list before the fusion.
        let (a, b, t) = (at(1, 20), at(2, 10), at(3, 10));
        let lists = [vec![a.clone(), b.clone()], vec![b, t.clone(), a], vec![t]];

        let fused =
            SearchService::fuse_with_near_titles(&lists, crate::rank::FusionPath::PostFilter, 50);

        let order: Vec<_> = fused.iter().map(|(c, _)| c.object_id).collect();
        assert_eq!(order, [object(2), object(1), object(3)]);
    }

    #[tokio::test]
    async fn hidden_titles_do_not_use_up_the_near_titles_the_caller_may_view() {
        let (fixture, _) = refill_fixture(BTreeSet::new(), false, |_| {}).await;
        // The visible title is the oldest, so every hidden one ranks ahead of it.
        titled_seed(&fixture, 1000, "Mietvertrag").await;
        fixture.authz.grant(object(1000), true);
        for n in 1..=55 {
            titled_seed(&fixture, n, "Altvertrag").await;
            fixture.authz.grant(object(n), false);
        }
        let mut search = SearchQuery::new("vertrag");
        search.limit = Some(20);
        fixture.authz.listing(ListedObjects::all());

        let page = fixture.search(search).await;

        let found: Vec<_> = page.items.iter().map(|hit| hit.id.uuid()).collect();
        assert_eq!(found, [object(1000)]);
    }

    #[test]
    fn a_near_title_ranks_after_every_word_hit_even_when_it_is_also_a_semantic_hit() {
        let at = |id: u128| Candidate {
            object_id: object(id),
            kind: "notes/note".to_owned(),
            updated_at: OffsetDateTime::from_unix_timestamp(1).unwrap(),
        };
        // Words 1 and 2 are lexical ranks 1 and 2; title 3 is semantic rank 1.
        let lists = [vec![at(1), at(2)], vec![at(3), at(4)], vec![at(3)]];

        let fused =
            SearchService::fuse_with_near_titles(&lists, crate::rank::FusionPath::PostFilter, 50);

        let order: Vec<_> = fused.iter().map(|(c, _)| c.object_id).collect();
        let place = |id: u128| order.iter().position(|o| *o == object(id)).unwrap();
        assert!(place(3) > place(1) && place(3) > place(2), "{order:?}");
        assert_eq!(order.len(), 4);
        // Without a word hit the near titles come first.
        let lists = [vec![], vec![at(4)], vec![at(3)]];
        let fused =
            SearchService::fuse_with_near_titles(&lists, crate::rank::FusionPath::PostFilter, 50);
        assert_eq!(fused[0].0.object_id, object(3));
    }

    // Prefilter and rank baselines (task 1.2). Every request lists the matching notes
    // through `ListedObjects::page`, so the path is prefilter.

    /// The 200 items of a hybrid prefilter query over `refill_seed(300)` and
    /// `refill_embed(300, true)`: the same fusion as `POST_FILTER_HYBRID_GOLDEN`, but over
    /// the first 200 of each list. Derived like it.
    #[rustfmt::skip]
    const PREFILTER_HYBRID_GOLDEN: [u128; 200] = [
        1, 2, 3, 4, 43, 5, 6, 44, 7, 8, 86, 45, 9, 10, 46, 11, 87, 129, 12, 47, //
        13, 14, 88, 172, 48, 15, 130, 16, 49, 89, 17, 173, 18, 50, 131, 19, 90, 51, 20, 21, //
        132, 174, 52, 22, 91, 23, 53, 300, 24, 92, 133, 25, 54, 175, 26, 55, 27, 93, 134, 28, //
        56, 215, 176, 258, 94, 57, 135, 58, 95, 177, 59, 136, 96, 60, 216, 61, 178, 259, 97, 137, //
        62, 98, 63, 179, 138, 64, 99, 65, 217, 139, 100, 180, 66, 260, 67, 101, 140, 68, 181, 102, //
        69, 141, 70, 103, 182, 71, 218, 142, 104, 261, 29, 105, 183, 30, 143, 31, 106, 32, 144, 184, //
        33, 107, 34, 219, 108, 145, 35, 262, 185, 36, 109, 146, 37, 110, 38, 186, 39, 147, 111, 40, //
        187, 41, 220, 112, 148, 42, 263, 113, 149, 188, 114, 150, 189, 151, 221, 190, 264, 152, 191, 153, //
        154, 192, 155, 222, 193, 265, 156, 194, 157, 195, 196, 223, 266, 197, 198, 199, 224, 267, 72, 73, //
        74, 75, 76, 225, 77, 268, 78, 79, 80, 81, 82, 83, 226, 84, 269, 85, 227, 270, 228, 271,
    ];

    /// The hashes a sealed `RefillCursors` token holds.
    fn refill_shown(token: &str) -> Vec<u64> {
        let sealed: serde_json::Value = serde_json::from_str(token).unwrap();
        serde_json::from_value(sealed["keyset"]["shown"].clone()).unwrap()
    }

    fn refill_hash(object: Uuid) -> u64 {
        crate::cursor::id_hash(&GlobalId::from_parts(MODULE, "note", object).unwrap())
    }

    fn refill_listing(last: u128) -> impl Fn() -> ListedObjects {
        move || ListedObjects::page(refill_ids(1..=last), None)
    }

    #[tokio::test]
    async fn ranked_hybrid_prefilter_first_200_order_is_unchanged() {
        let (fixture, _) = refill_fixture(BTreeSet::new(), true, |_| {}).await;
        refill_seed(&fixture, 300, serde_json::json!({})).await;
        refill_embed(&fixture, 300, true).await;

        let query = refill_query(100, Some(SearchMode::Hybrid));
        let pages = refill_pages(&fixture, refill_listing(300), query).await;

        assert_eq!(refill_sizes(&pages), [100, 100]);
        assert!(pages[0].1.is_some());
        assert_eq!(pages[1].1, None);
        assert_eq!(
            refill_items(&pages),
            refill_ids_of(&PREFILTER_HYBRID_GOLDEN)
        );
    }

    #[tokio::test]
    async fn ranked_prefilter_shown_cap_is_200() {
        let (fixture, _) = refill_fixture(BTreeSet::new(), false, |_| {}).await;
        refill_seed(&fixture, 300, serde_json::json!({})).await;

        let pages = refill_pages(&fixture, refill_listing(300), refill_query(30, None)).await;

        assert_eq!(refill_sizes(&pages), [30, 30, 30, 30, 30, 30, 20]);
        assert!(pages[..6].iter().all(|(_, cursor)| cursor.is_some()));
        assert_eq!(pages[6].1, None);
        assert_eq!(refill_items(&pages), refill_ids(1..=200));
    }

    #[tokio::test]
    async fn ranked_without_omissions_matches_todays_pages_and_cursors() {
        let (fixture, _) = refill_fixture(BTreeSet::new(), true, |_| {}).await;
        refill_seed(&fixture, 45, serde_json::json!({})).await;
        refill_embed(&fixture, 45, false).await;

        for mode in [SearchMode::Lexical, SearchMode::Hybrid] {
            let query = refill_query(20, Some(mode));
            let pages = refill_pages(&fixture, refill_listing(45), query).await;

            assert_eq!(refill_sizes(&pages), [20, 20, 5], "{mode:?}");
            let mut shown = Vec::new();
            for (ids, cursor) in &pages {
                shown.extend(ids.iter().copied().map(refill_hash));
                match cursor {
                    Some(token) => assert_eq!(refill_shown(token), shown, "{mode:?}"),
                    None => assert_eq!(shown.len(), 45, "{mode:?}"),
                }
            }
            let items = refill_items(&pages);
            assert_eq!(
                items.iter().collect::<BTreeSet<_>>().len(),
                45,
                "{mode:?} repeats an item"
            );
            if mode == SearchMode::Lexical {
                assert_eq!(items, refill_ids(1..=45));
            }
        }
    }

    #[tokio::test]
    async fn ranked_facets_are_unchanged_by_retrieval_depth() {
        let (fixture, _) = refill_fixture(BTreeSet::new(), true, |_| {}).await;
        refill_seed(&fixture, 300, serde_json::json!({"year": ["2025"]})).await;
        refill_embed(&fixture, 300, false).await;
        // The 250th note in every list carries a year no earlier note has.
        let mut tx = fixture.begin().await;
        sqlx::query("UPDATE core.search_documents SET facets = $2 WHERE object_id = $1")
            .bind(object(250))
            .bind(serde_json::json!({"year": ["2031"]}))
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        for (mode, exact, expected) in [
            (SearchMode::Lexical, true, vec![("2025", 299), ("2031", 1)]),
            (SearchMode::Hybrid, false, vec![("2025", 200)]),
            (SearchMode::Semantic, false, vec![("2025", 200)]),
        ] {
            let mut query = refill_query(20, Some(mode));
            query.facets = vec!["year".to_owned()];
            fixture.authz.listing(refill_listing(300)());

            let page = fixture.search(query).await;

            let counts: Vec<_> = page.facets[0]
                .values
                .iter()
                .map(|facet| (facet.value.as_str(), facet.count))
                .collect();
            assert_eq!(page.facets_exact, exact, "{mode:?}");
            assert_eq!(counts, expected, "{mode:?}");
        }
    }

    // Bounded ranked refill (tasks 2.2 and 2.5): a prefilter page walks the sequence in
    // rounds past candidates the resolver omits, within the render budget.

    #[tokio::test]
    async fn ranked_refills_past_omitted_candidates_without_exceeding_the_result_limit() {
        let missing = refill_ids(1..=200).into_iter().collect();
        let (fixture, _) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 201, serde_json::json!({})).await;

        let pages = refill_pages(&fixture, refill_listing(201), refill_query(20, None)).await;

        assert_eq!(pages, [(refill_ids(201..=201), None)]);
    }

    #[tokio::test]
    async fn ranked_partial_page_after_omissions() {
        let missing = refill_ids(1..=195).into_iter().collect();
        let (fixture, _) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 205, serde_json::json!({})).await;

        let pages = refill_pages(&fixture, refill_listing(205), refill_query(20, None)).await;

        assert_eq!(pages, [(refill_ids(196..=205), None)]);
    }

    #[tokio::test]
    async fn ranked_cursor_under_omissions_yields_a_non_empty_next_page() {
        let missing = refill_ids(1..=150).into_iter().collect();
        let (fixture, _) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 230, serde_json::json!({})).await;

        let pages = refill_pages(&fixture, refill_listing(230), refill_query(20, None)).await;

        assert_eq!(refill_sizes(&pages), [20, 20, 20, 20]);
        assert!(pages[..3].iter().all(|(_, cursor)| cursor.is_some()));
        assert_eq!(pages[3].1, None);
        assert_eq!(refill_items(&pages), refill_ids(151..=230));
    }

    #[tokio::test]
    async fn ranked_pages_do_not_repeat_when_a_newer_document_is_indexed() {
        let (fixture, _) = refill_fixture(BTreeSet::new(), false, |_| {}).await;
        refill_seed(&fixture, 45, serde_json::json!({})).await;
        let mut query = refill_query(10, None);
        fixture.authz.listing(refill_listing(45)());
        let first = fixture.search(query.clone()).await;
        assert_eq!(
            first
                .items
                .iter()
                .map(|hit| hit.id.uuid())
                .collect::<Vec<_>>(),
            refill_ids(1..=10)
        );

        // A newer note outranks every earlier one and is indexed between the pages.
        let newest = OffsetDateTime::from_unix_timestamp(1_700_001_000).unwrap();
        fixture
            .index_document(object(46), "alpha", newest, serde_json::json!({}))
            .await;
        fixture.authz.listing(refill_listing(46)());
        query.cursor = first.next_cursor;
        let second = fixture.search(query).await;

        let mut expected = vec![object(46)];
        expected.extend(refill_ids(11..=19));
        assert_eq!(
            second
                .items
                .iter()
                .map(|hit| hit.id.uuid())
                .collect::<Vec<_>>(),
            expected
        );
    }

    // Order and cursors across refill boundaries (task 2.3): the pages hold the authorized
    // ranked set once, in rank order, however many candidates the resolver omits.

    #[tokio::test]
    async fn ranked_pages_do_not_repeat_or_skip_across_omissions() {
        let missing = (1..=260).filter(|n| n % 3 == 0).map(object).collect();
        let (fixture, _) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 260, serde_json::json!({})).await;

        let pages = refill_pages(&fixture, refill_listing(260), refill_query(25, None)).await;

        let expected: Vec<_> = (1..=260).filter(|n| n % 3 != 0).map(object).collect();
        assert_eq!(expected.len(), 174);
        assert_eq!(refill_sizes(&pages), [25, 25, 25, 25, 25, 25, 24]);
        assert!(pages[..6].iter().all(|(_, cursor)| cursor.is_some()));
        assert_eq!(pages[6].1, None);
        assert_eq!(refill_items(&pages), expected);
    }

    #[tokio::test]
    async fn ranked_pages_hold_exactly_the_authorized_ranked_set() {
        // Every third note is omitted by its resolver and every seventh is denied: absent
        // from the listing. The 172 others cross several refill boundaries.
        let missing = (1..=300).filter(|n| n % 3 == 0).map(object).collect();
        let (fixture, _) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 300, serde_json::json!({})).await;
        let listing = || {
            let listed = (1..=300).filter(|n| n % 7 != 0).map(object).collect();
            ListedObjects::page(listed, None)
        };

        let pages = refill_pages(&fixture, listing, refill_query(20, None)).await;

        let expected: Vec<_> = (1..=300)
            .filter(|n| n % 3 != 0 && n % 7 != 0)
            .map(object)
            .collect();
        assert_eq!(expected.len(), 172);
        assert_eq!(refill_items(&pages), expected);
        let mut shown = Vec::new();
        for (ids, cursor) in &pages {
            shown.extend(ids.iter().copied().map(refill_hash));
            if let Some(token) = cursor {
                assert_eq!(refill_shown(token), shown);
            }
        }
        assert_eq!(pages.last().unwrap().1, None);
    }

    // Rounds and the work bound (task 2.4). Round sizes count the ids handed to the
    // summary step; the first round holds the page and one lookahead.

    fn refill_round_sizes(seen: &RefillSeen) -> Vec<usize> {
        refill_calls(seen)
            .into_iter()
            .map(|(_, size)| size)
            .collect()
    }

    #[tokio::test]
    async fn ranked_round_sizes_double_within_the_budget() {
        let missing = refill_ids(1..=400).into_iter().collect();
        let (fixture, seen) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 600, serde_json::json!({})).await;

        fixture.authz.listing(refill_listing(600)());

        let page = fixture.search(refill_query(20, None)).await;

        let ids: Vec<_> = page.items.iter().map(|hit| hit.id.uuid()).collect();
        assert_eq!(ids, refill_ids(401..=420));
        assert_eq!(refill_round_sizes(&seen), [21, 42, 84, 168, 285]);
    }

    #[tokio::test]
    async fn ranked_round_sizes_are_clamped_to_the_budget_still_unspent() {
        let missing = refill_ids(1..=300).into_iter().collect();
        let (fixture, seen) = refill_fixture(missing, false, |config| {
            config.ranked_render_budget = 200;
        })
        .await;
        refill_seed(&fixture, 320, serde_json::json!({})).await;

        let pages = refill_pages(&fixture, refill_listing(320), refill_query(20, None)).await;

        assert_eq!(pages, [(Vec::new(), None)]);
        assert_eq!(refill_round_sizes(&seen), [21, 42, 84, 53]);
    }

    #[tokio::test]
    async fn ranked_round_stops_at_the_end_of_the_sequence() {
        let missing = refill_ids(1..=25).into_iter().collect();
        let (fixture, seen) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 25, serde_json::json!({})).await;

        let pages = refill_pages(&fixture, refill_listing(25), refill_query(20, None)).await;

        assert_eq!(pages, [(Vec::new(), None)]);
        assert_eq!(refill_round_sizes(&seen), [21, 4]);
    }

    #[tokio::test]
    async fn ranked_first_round_resolves_at_most_limit_plus_one_ids_across_types() {
        let (fixture, seen) = refill_fixture_of(BTreeSet::new(), false, true, |_| {}).await;
        refill_seed(&fixture, 60, serde_json::json!({})).await;
        // Odd notes become memos: ranked memo, note, memo, ... with 30 of each type.
        let memos: Vec<_> = (1..=60).filter(|n| n % 2 == 1).map(object).collect();
        let notes: Vec<_> = (1..=60).filter(|n| n % 2 == 0).map(object).collect();
        let mut tx = fixture.begin().await;
        sqlx::query(
            "UPDATE core.search_documents SET kind = 'notes/memo' WHERE object_id = ANY($1)",
        )
        .bind(&memos)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        // `visible_ids` asks for `notes/memo` first, then `notes/note`.
        fixture.authz.listings([
            ListedObjects::page(memos, None),
            ListedObjects::page(notes, None),
        ]);

        let page = fixture.search(refill_query(20, None)).await;

        assert_eq!(page.items.len(), 20);
        assert_eq!(
            refill_calls(&seen),
            [("notes/memo", 11), ("notes/note", 10)]
        );
    }

    // Omission, callers and hybrid lists (task 2.6).

    #[tokio::test]
    async fn ranked_refill_treats_a_resolver_omission_as_omitted_and_spends_the_budget() {
        // `NoteResolver` omits the best 210 of 250 notes: the refill reaches the other 40.
        let missing = refill_ids(1..=210).into_iter().collect();
        let fixture = Fixture::with_contributions(contributions(missing)).await;
        refill_seed(&fixture, 250, serde_json::json!({})).await;

        // The fixture seals no cursors, so one page of 40 holds them all.
        let pages = refill_pages(&fixture, refill_listing(250), refill_query(40, None)).await;

        assert_eq!(pages, [(refill_ids(211..=250), None)]);

        // It omits the best 650 of 700: the default budget of 600 is spent on omitted
        // candidates, so the page is empty and no cursor follows.
        let missing = refill_ids(1..=650).into_iter().collect();
        let fixture = Fixture::with_contributions(contributions(missing)).await;
        refill_seed(&fixture, 700, serde_json::json!({})).await;

        let pages = refill_pages(&fixture, refill_listing(700), refill_query(20, None)).await;

        assert_eq!(pages, [(Vec::new(), None)]);
    }

    #[tokio::test]
    async fn ranked_omissions_are_per_caller() {
        let (fixture, seen) =
            refill_fixture(refill_ids(1..=150).into_iter().collect(), false, |_| {}).await;
        refill_seed(&fixture, 230, serde_json::json!({})).await;
        let caller = |uuid: &str| {
            let account = stube_sdk::AccountId::from_uuid(Uuid::parse_str(uuid).unwrap()).unwrap();
            let principal = Principal::mint(
                PrincipalKind::User,
                Jti::new("search-query-test"),
                ["core:read", "notes:read"].into_iter().collect::<Scopes>(),
            )
            .with_household_id(fixture.household)
            .with_account_id(account);
            (account, principal)
        };
        let (alice, alice_principal) = caller("00000000-0000-7000-8000-00000000a11c");
        let (bob, bob_principal) = caller("00000000-0000-7000-8000-0000000000b0");
        *seen.omit_for.lock().unwrap() = Some(alice);
        let search = |principal: Principal| {
            let fixture = &fixture;
            let seen = &seen;
            async move {
                seen.callers.lock().unwrap().clear();
                fixture.authz.listing(refill_listing(230)());
                let page = fixture
                    .service
                    .query(&principal, refill_query(20, None))
                    .await
                    .unwrap();
                let items: Vec<_> = page.items.iter().map(|hit| hit.id.uuid()).collect();
                let examined: usize = seen.callers.lock().unwrap().iter().map(|(_, n)| n).sum();
                (items, examined)
            }
        };

        let (items, examined) = search(bob_principal.clone()).await;
        assert_eq!(items, refill_ids(1..=20));
        assert_eq!(examined, 21);

        let (items, examined) = search(alice_principal).await;
        assert_eq!(items, refill_ids(151..=170));
        assert!(examined > 150 && examined <= 600, "{examined}");

        // Bob's cost does not depend on whether Alice searched before.
        let (items, examined) = search(bob_principal).await;
        assert_eq!(items, refill_ids(1..=20));
        assert_eq!(examined, 21);
        assert_ne!(alice, bob);
    }

    #[tokio::test]
    async fn ranked_hybrid_refills_past_omitted_candidates_in_both_lists() {
        // 205 notes, all within `max_distance`: the same 200 lead the lexical and the
        // semantic list and are omitted, so the other 5 are the only renderable ones.
        let missing = refill_ids(1..=200).into_iter().collect();
        let (fixture, _) = refill_fixture(missing, true, |_| {}).await;
        refill_seed(&fixture, 205, serde_json::json!({})).await;
        refill_embed(&fixture, 205, false).await;

        let query = refill_query(20, Some(SearchMode::Hybrid));
        let pages = refill_pages(&fixture, refill_listing(205), query).await;

        assert_eq!(pages, [(refill_ids(201..=205), None)]);
    }

    #[tokio::test]
    async fn ranked_page_two_past_the_421st_result_keeps_its_own_snippets() {
        // 400 omitted notes, then 21 renderable: page one is the first 20 and the 21st is
        // the lookahead that proves page two exists.
        let missing = refill_ids(1..=400).into_iter().collect();
        let (fixture, _) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 421, serde_json::json!({})).await;
        let mut query = refill_query(20, None);
        let mut pages = Vec::new();
        let mut snippet_inputs = Vec::new();
        loop {
            fixture.authz.listing(refill_listing(421)());
            let recorder = Arc::new(Mutex::new(Vec::new()));
            let page = crate::query::SNIPPET_INPUT
                .scope(recorder.clone(), fixture.search(query.clone()))
                .await;
            snippet_inputs.push(recorder.lock().unwrap().clone());
            pages.push(
                page.items
                    .iter()
                    .map(|hit| hit.id.uuid())
                    .collect::<Vec<_>>(),
            );
            let Some(cursor) = page.next_cursor else {
                break;
            };
            assert!(pages.len() < 5, "the cursors never end");
            query.cursor = Some(cursor);
        }

        // The 421st appears once, on page two, and nothing is skipped or repeated.
        assert_eq!(pages, [refill_ids(401..=420), refill_ids(421..=421)]);
        // Each page builds snippets for its own items only: page one never for the
        // lookahead, page two never for an item of page one.
        assert_eq!(snippet_inputs, pages);
    }

    #[tokio::test]
    async fn ranked_snippets_are_built_only_for_page_items() {
        let missing = refill_ids(1..=400).into_iter().collect();
        let (fixture, _) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 420, serde_json::json!({})).await;
        fixture.authz.listing(refill_listing(420)());
        let recorder = Arc::new(Mutex::new(Vec::new()));

        let page = crate::query::SNIPPET_INPUT
            .scope(recorder.clone(), fixture.search(refill_query(20, None)))
            .await;

        let ids: Vec<_> = page.items.iter().map(|hit| hit.id.uuid()).collect();
        assert_eq!(ids, refill_ids(401..=420));
        let received = recorder.lock().unwrap().clone();
        assert_eq!(received, ids);
    }

    // Guards of group 2 (tasks 2.2, 2.3, 2.4 and 2.6) that are green before the rounds
    // pager: they bound what a ranked page may examine, show and seal. Only the at-cap
    // and no-room guards fail when the retrieval depth is raised under the old pager. The
    // work-bound guard targets a rounds pager that lacks its budget stop. The shown-cap
    // guard is only a guard here; the others pin behavior the rounds must keep.

    /// `query` with a cursor sealed over the `shown` best notes, as the request that
    /// follows a page showing exactly those.
    fn refill_resume(fixture: &Fixture, mut query: SearchQuery, shown: u128) -> SearchQuery {
        let cursor = crate::cursor::SearchCursor::Ranked {
            shown: refill_ids(1..=shown).into_iter().map(refill_hash).collect(),
        };
        query.cursor =
            Some(crate::cursor::seal(&RefillCursors, &fixture.principal, &query, &cursor).unwrap());
        query
    }

    /// Every id the resolver was asked for, in call order, repeats included.
    fn refill_seen(seen: &RefillSeen) -> Vec<Uuid> {
        seen.lock().unwrap().clone()
    }

    /// The type and size of every resolver call, in call order.
    fn refill_calls(seen: &RefillSeen) -> Vec<(&'static str, usize)> {
        seen.calls.lock().unwrap().clone()
    }

    #[tokio::test]
    async fn ranked_all_candidates_omitted_returns_empty_page_without_cursor() {
        let missing = refill_ids(1..=205).into_iter().collect();
        let (fixture, _) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 205, serde_json::json!({})).await;

        let pages = refill_pages(&fixture, refill_listing(205), refill_query(20, None)).await;

        assert_eq!(pages, [(Vec::new(), None)]);
    }

    #[tokio::test]
    async fn ranked_cursor_holds_only_shown_hashes() {
        let missing = (1..=30).filter(|n| n % 3 == 0).map(object).collect();
        let (fixture, _) = refill_fixture(missing, false, |_| {}).await;
        refill_seed(&fixture, 45, serde_json::json!({})).await;

        let pages = refill_pages(&fixture, refill_listing(45), refill_query(10, None)).await;

        assert_eq!(refill_sizes(&pages), [10, 10, 10, 5]);
        let mut shown = Vec::new();
        for (ids, cursor) in &pages {
            shown.extend(ids.iter().copied().map(refill_hash));
            if let Some(token) = cursor {
                assert_eq!(refill_shown(token), shown);
            }
        }
        assert_eq!(shown.len(), 35);
    }

    #[tokio::test]
    async fn ranked_shown_cap_stays_at_200_with_refill() {
        let (fixture, _) = refill_fixture(BTreeSet::new(), false, |_| {}).await;
        refill_seed(&fixture, 300, serde_json::json!({})).await;

        let pages = refill_pages(&fixture, refill_listing(300), refill_query(100, None)).await;

        assert_eq!(refill_sizes(&pages), [100, 100]);
        assert!(pages[0].1.is_some());
        assert_eq!(pages[1].1, None);
        assert_eq!(refill_items(&pages), refill_ids(1..=200));
    }

    #[tokio::test]
    async fn ranked_page_at_the_cap_has_no_lookahead() {
        let (fixture, seen) = refill_fixture(BTreeSet::new(), false, |_| {}).await;
        refill_seed(&fixture, 300, serde_json::json!({})).await;
        fixture.authz.listing(refill_listing(300)());

        let query = refill_resume(&fixture, refill_query(20, None), 190);
        let page = fixture.search(query).await;

        let ids: Vec<_> = page.items.iter().map(|hit| hit.id.uuid()).collect();
        assert_eq!(ids, refill_ids(191..=200));
        assert_eq!(page.next_cursor, None);
        assert_eq!(refill_seen(&seen), refill_ids(191..=200));
    }

    #[tokio::test]
    async fn ranked_page_with_no_room_makes_no_summary_call() {
        let (fixture, seen) = refill_fixture(BTreeSet::new(), false, |_| {}).await;
        refill_seed(&fixture, 300, serde_json::json!({})).await;
        fixture.authz.listing(refill_listing(300)());

        let query = refill_resume(&fixture, refill_query(20, None), 200);
        let page = fixture.search(query).await;

        let ids: Vec<_> = page.items.iter().map(|hit| hit.id.uuid()).collect();
        assert_eq!(ids, Vec::<Uuid>::new());
        assert_eq!(page.next_cursor, None);
        assert_eq!(refill_seen(&seen), Vec::<Uuid>::new());
    }

    #[tokio::test]
    async fn ranked_work_bound_stops_examination() {
        let missing = refill_ids(1..=400).into_iter().collect();
        let (fixture, seen) = refill_fixture(missing, false, |config| {
            config.ranked_render_budget = 200;
        })
        .await;
        refill_seed(&fixture, 401, serde_json::json!({})).await;

        let pages = refill_pages(&fixture, refill_listing(401), refill_query(20, None)).await;

        assert_eq!(pages, [(Vec::new(), None)]);
        assert_eq!(refill_seen(&seen), refill_ids(1..=200));
    }

    #[tokio::test]
    async fn ranked_denied_candidates_do_not_spend_the_budget() {
        let (fixture, seen) = refill_fixture(BTreeSet::new(), false, |config| {
            config.ranked_render_budget = 200;
        })
        .await;
        refill_seed(&fixture, 305, serde_json::json!({})).await;
        let listing = || ListedObjects::page(refill_ids(301..=305), None);

        let pages = refill_pages(&fixture, listing, refill_query(20, None)).await;

        assert_eq!(pages, [(refill_ids(301..=305), None)]);
        assert_eq!(refill_seen(&seen), refill_ids(301..=305));
    }

    #[tokio::test]
    async fn ranked_page_and_cursor_ignore_denied_matches() {
        let (fixture, _) = refill_fixture(BTreeSet::new(), false, |_| {}).await;
        refill_seed(&fixture, 305, serde_json::json!({})).await;
        let listing = || ListedObjects::page(refill_ids(301..=305), None);

        let pages = refill_pages(&fixture, listing, refill_query(3, None)).await;

        assert_eq!(refill_sizes(&pages), [3, 2]);
        assert_eq!(refill_items(&pages), refill_ids(301..=305));
        let first = pages[0].1.as_deref().unwrap();
        assert_eq!(
            refill_shown(first),
            refill_ids(301..=303)
                .into_iter()
                .map(refill_hash)
                .collect::<Vec<_>>()
        );
        assert_eq!(pages[1].1, None);
    }

    #[tokio::test]
    async fn post_filter_page_reports_inexact_facets() {
        let fixture = Fixture::new().await;
        let object = object(1);
        fixture
            .index_document(
                object,
                "invoice",
                at(),
                serde_json::json!({"year": ["2025"]}),
            )
            .await;
        fixture.authz.grant(object, true);
        fixture.authz.listing(ListedObjects::all());

        let mut query = SearchQuery::new("invoice");
        query.facets = vec!["year".to_owned()];
        let page = fixture.search(query).await;

        assert!(!page.facets_exact);
        assert_eq!(page.facets[0].values[0].count, 1);
    }
}

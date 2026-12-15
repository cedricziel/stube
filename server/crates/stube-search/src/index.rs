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
    SearchMode, SearchPage, SearchQuery, SearchSource,
};
use stube_sdk::{
    BoxFuture, CORE_ID, CoreProblem, Cursors, GlobalId, HouseholdId, ModuleCtx, ObjectResolver,
    ObjectSummary, Principal, Problem, SharedMetrics, TxScope, TxSource,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::SearchConfig;
use crate::document::StoredDocument;
use crate::language;
use crate::query::{Candidate, Filters};

/// The job kind that drains the queue.
pub const SEARCH_INDEX_JOB: &str = "core.search-index";

/// The recurring job kind that expires tombstones.
pub const SEARCH_PURGE_JOB: &str = "core.search-purge";

/// The most rows one drain transaction claims.
const BATCH: i64 = 200;

/// The most ranked items one query shows over all its pages, and the depth whose lists
/// feed the facet counts.
const RANKED_SHOWN_CAP: usize = 200;

/// The body length the drain retries with when PostgreSQL refuses the whole text as a
/// `tsvector` (1 MiB).
const TRUNCATED_BODY: usize = 64 * 1024;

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

struct QueryCandidates {
    ranked: bool,
    mode: SearchMode,
    lists: Vec<Vec<Candidate>>,
    candidates: Vec<Candidate>,
    browse: Option<BrowseContinuation>,
    visible_pairs: BTreeSet<(String, Uuid)>,
    facets_exact: bool,
    facet_ids: Vec<Uuid>,
}

struct QueryContext<'a> {
    runtime: &'a QueryRuntime,
    principal: &'a Principal,
    scope: &'a TxScope,
    query: &'a SearchQuery,
    filters: &'a Filters,
    language: &'a str,
    visible: Option<&'a [(String, Uuid)]>,
    cursor: Option<&'a crate::cursor::SearchCursor>,
    limit: usize,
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
    /// The permission each indexed object type requires for search visibility.
    source_permissions: BTreeMap<String, String>,
    pub(crate) household_modules: Arc<dyn HouseholdModules>,
    /// Rows the drain could not apply (`stube_search_index_failures_total`).
    failures: Counter,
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
        let source_permissions = contributions
            .get::<SearchSource>()
            .map(|(_, source)| (source.type_name.clone(), source.permission.clone()))
            .collect();
        let failures = Counter::default();
        metrics.register(
            CORE_ID,
            "stube_search_index_failures",
            "Search index rows whose application failed.",
            failures.clone(),
        );
        Self {
            tx_source: ModuleTxSource::core(db.clone()),
            jobs: ModuleJobs::new(CORE_ID, registry.clone()),
            registry,
            sources,
            document_sources,
            source_permissions,
            household_modules,
            failures,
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
        if runtime
            .contributions
            .get::<Box<dyn ObjectResolver>>()
            .any(|(module, _)| module == ctx.module_id())
        {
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
    /// `types` is the already narrowed set of source types.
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
        let permissions = self.authorized_source_permissions(principal).await?;
        crate::authz::authorize_candidates(
            tx,
            self.authz.as_ref(),
            principal,
            &permissions,
            lists,
            Duration::from_millis(u64::from(self.config.post_filter_floor_ms)),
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

    async fn execute_query(
        &self,
        principal: &Principal,
        query: SearchQuery,
    ) -> Result<SearchPage, Problem> {
        let runtime = self
            .query_runtime
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
        let cursor = crate::cursor::open(runtime.cursors.as_ref(), principal, &query)?;
        let scope = TxScope::from_principal(principal)?;
        let mut tx = self.tx_source.begin(&scope).await?;
        let language = crate::query::household_language(&mut tx)
            .await
            .map_err(|error| Problem::internal(&error))?;
        let filters = Filters::from(&query);
        let visible = self
            .prefilter_visible_objects(&mut tx, principal, &filters.types)
            .await?;
        let limit = usize::try_from(query.page_size()).unwrap_or(20);
        let context = QueryContext {
            runtime,
            principal,
            scope: &scope,
            query: &query,
            filters: &filters,
            language: &language,
            visible: visible.as_deref(),
            cursor: cursor.as_ref(),
            limit,
        };
        let results = self.collect_candidates(&mut tx, &context).await?;
        let (facets, facets_exact) = self.query_facets(&mut tx, &context, &results).await?;
        self.render_results(&mut tx, &context, results, facets, facets_exact)
            .await
    }

    async fn collect_candidates(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        context: &QueryContext<'_>,
    ) -> Result<QueryCandidates, Problem> {
        let principal = context.principal;
        let runtime = context.runtime;
        let query = context.query;
        let visible = context.visible;
        let visible_ids = visible.map(|objects| {
            objects
                .iter()
                .map(|(_, object_id)| *object_id)
                .collect::<Vec<_>>()
        });
        let ranked = !query.text.trim().is_empty();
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
        let mode = if ranked {
            self.select_mode(query.mode, embedder.is_some())?
        } else {
            SearchMode::Lexical
        };
        let (lists, browse) = if ranked {
            (
                self.ranked_candidates(tx, context, mode, embedder).await?,
                None,
            )
        } else {
            let (lists, continuation) = self.browse_candidates(tx, context).await?;
            (lists, Some(continuation))
        };
        let already_authorized = !ranked && visible.is_none();
        let lists = if let Some(visible) = visible {
            crate::authz::retain_prefiltered_candidates(lists, visible)
        } else if already_authorized {
            lists
        } else {
            self.authorize_candidates(tx, principal, &lists).await?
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
        let facets_exact = visible.is_some() && (!ranked || matches!(mode, SearchMode::Lexical));
        let facet_ids = if facets_exact {
            visible_ids.unwrap_or_default()
        } else {
            candidates
                .iter()
                .map(|candidate| candidate.object_id)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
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
        })
    }

    /// How deep a prefilter query retrieves and fuses: the shown cap plus the render budget.
    fn ranked_depth(&self) -> usize {
        RANKED_SHOWN_CAP
            .saturating_add(usize::try_from(self.config.ranked_render_budget).unwrap_or(usize::MAX))
    }

    async fn ranked_candidates(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        context: &QueryContext<'_>,
        mode: SearchMode,
        embedder: Option<&dyn QueryEmbedder>,
    ) -> Result<Vec<Vec<Candidate>>, Problem> {
        let query = context.query;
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
        let lexical = if matches!(mode, SearchMode::Lexical | SearchMode::Hybrid) {
            crate::query::lexical_candidates(
                tx,
                language,
                &query.text,
                filters,
                visible_ids.as_deref(),
                candidate_limit,
            )
            .await
            .map_err(|error| Problem::internal(&error))?
        } else {
            Vec::new()
        };
        let semantic = if matches!(mode, SearchMode::Semantic | SearchMode::Hybrid) {
            let embedder = embedder.ok_or_else(|| {
                Problem::module(
                    "search",
                    "semantic-unavailable",
                    http::StatusCode::BAD_REQUEST,
                    "Semantic search unavailable",
                )
            })?;
            let vector = embedder
                .embed_query(&query.text)
                .await
                .map_err(|error| Problem::internal(&error))?;
            self.semantic_candidates(
                tx,
                &embedder.space(),
                &vector,
                filters,
                visible_ids.as_deref(),
                candidate_limit,
            )
            .await
            .map_err(|error| Problem::internal(&error))?
        } else {
            Vec::new()
        };
        Ok(vec![lexical, semantic])
    }

    async fn browse_candidates(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        context: &QueryContext<'_>,
    ) -> Result<(Vec<Vec<Candidate>>, BrowseContinuation), Problem> {
        let after = browse_after(context.cursor)?;
        let visible_ids: Option<Vec<_>> = context
            .visible
            .map(|objects| objects.iter().map(|(_, id)| *id).collect());
        if visible_ids.is_some() {
            let window = usize::try_from(self.config.scan_window).unwrap_or(usize::MAX);
            let candidates = crate::query::browse_candidates(
                tx,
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
                },
            ));
        }
        let started = std::time::Instant::now();
        let budget = usize::try_from(self.config.check_budget).unwrap_or(usize::MAX);
        let batch_size = context.limit.saturating_mul(4).max(1);
        let permissions = self
            .authorized_source_permissions(context.principal)
            .await?;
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
        if let Some(remaining) = Duration::from_millis(u64::from(self.config.post_filter_floor_ms))
            .checked_sub(started.elapsed())
        {
            tokio::time::sleep(remaining).await;
        }
        Ok((
            vec![candidates],
            BrowseContinuation {
                after: scan_after,
                checked,
                prefiltered: None,
                more,
            },
        ))
    }

    /// Fetches and authorizes the next browse batch, or `None` when the scan ended.
    async fn continue_browse(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        context: &QueryContext<'_>,
        continuation: &mut BrowseContinuation,
    ) -> Result<Option<Vec<Candidate>>, Problem> {
        if !continuation.more {
            return Ok(None);
        }
        if let Some(visible) = &continuation.prefiltered {
            let window = usize::try_from(self.config.scan_window).unwrap_or(usize::MAX);
            let batch = crate::query::browse_candidates(
                tx,
                context.filters,
                Some(visible),
                continuation.after,
                window,
            )
            .await
            .map_err(|error| Problem::internal(&error))?;
            if batch.is_empty() {
                continuation.more = false;
                return Ok(None);
            }
            continuation.more = batch.len() >= window;
            continuation.after = batch
                .last()
                .map(|candidate| (candidate.updated_at, candidate.object_id));
            return Ok(Some(batch));
        }
        let budget = usize::try_from(self.config.check_budget).unwrap_or(usize::MAX);
        let remaining = budget.saturating_sub(continuation.checked);
        if remaining == 0 {
            continuation.more = true;
            return Ok(None);
        }
        let fetch_limit = context.limit.saturating_mul(4).max(1).min(remaining);
        let batch = crate::query::browse_candidates(
            tx,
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
        let permissions = self
            .authorized_source_permissions(context.principal)
            .await?;
        let visible = crate::authz::authorize_batch(
            tx,
            self.authz.as_ref(),
            context.principal,
            &permissions,
            &batch,
        )
        .await?;
        Ok(Some(visible))
    }

    /// Renders one browse batch through the object resolvers.
    async fn render_browse_batch(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        context: &QueryContext<'_>,
        batch: &[(Candidate, f32)],
    ) -> Result<Vec<crate::render::RenderedHit>, Problem> {
        let snippets = crate::query::snippets(
            tx,
            context.language,
            &context.query.text,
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
        let summaries = self
            .resolve_summaries(context.runtime, context.scope, &ids)
            .await?;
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
        tx: &mut stube_sdk::HouseholdTx,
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
            hits.extend(self.render_round(context, round).await?);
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
        let snippets = crate::query::snippets(tx, context.language, &context.query.text, &page)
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
        let summaries = self
            .resolve_summaries(context.runtime, context.scope, &ids)
            .await?;
        Ok(crate::render::render_page(
            &candidates,
            &summaries,
            ids.len(),
        ))
    }

    /// Renders browse batches until the page fills, the scan ends, or the check
    /// budget is spent, continuing past objects their resolver omits.
    async fn browse_page(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        context: &QueryContext<'_>,
        mut continuation: BrowseContinuation,
        mut batch: Vec<(Candidate, f32)>,
        limit: usize,
    ) -> Result<(Vec<crate::render::RenderedHit>, bool), Problem> {
        let mut page_hits = Vec::new();
        let more = loop {
            let rendered = self.render_browse_batch(tx, context, &batch).await?;
            let remaining = limit.saturating_sub(page_hits.len());
            let more_in_batch = rendered.len() > remaining;
            page_hits.extend(rendered.into_iter().take(remaining));
            if page_hits.len() >= limit || !continuation.more {
                break more_in_batch || continuation.more;
            }
            let Some(next) = self.continue_browse(tx, context, &mut continuation).await? else {
                break continuation.more;
            };
            batch = next.into_iter().map(|candidate| (candidate, 0.0)).collect();
        };
        Ok((page_hits, more))
    }

    async fn query_facets(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        context: &QueryContext<'_>,
        candidates: &QueryCandidates,
    ) -> Result<(Vec<stube_sdk::search::FacetValues>, bool), Problem> {
        let query = context.query;
        let facet_query = if matches!(candidates.mode, SearchMode::Hybrid | SearchMode::Semantic) {
            ""
        } else {
            query.text.as_str()
        };
        let documents = if query.facets.is_empty() {
            Vec::new()
        } else {
            crate::facets::documents(
                tx,
                context.filters,
                Some(&candidates.facet_ids),
                context.language,
                facet_query,
            )
            .await
            .map_err(|error| Problem::internal(&error))?
        };
        Ok(crate::facets::counts(
            &query.facets,
            &documents,
            &candidates.visible_pairs,
            candidates.facets_exact,
        ))
    }

    async fn render_results(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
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
            Self::fuse_candidates(&results.lists[0], &results.lists[1], path, cut)
        } else {
            results
                .candidates
                .into_iter()
                .map(|candidate| (candidate, 0.0))
                .collect()
        };
        let (page_hits, more) = if results.ranked {
            self.ranked_page(tx, context, ordered, &previous_shown)
                .await?
        } else {
            match results.browse {
                Some(continuation) => {
                    self.browse_page(tx, context, continuation, ordered, limit)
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
        Ok(SearchPage::new(items, next_cursor, facets, facets_exact))
    }

    async fn resolve_summaries(
        &self,
        runtime: &QueryRuntime,
        scope: &TxScope,
        ids: &[GlobalId],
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
            let Some((module, resolver)) = runtime
                .contributions
                .get::<Box<dyn ObjectResolver>>()
                .find(|(_, resolver)| resolver.object_type() == type_name)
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
            match resolver.resolve(&context, scope, &group).await {
                Ok(found) => {
                    for summary in found {
                        if group.iter().any(|id| id == &summary.id) {
                            summaries.insert(summary.id.clone(), summary);
                        }
                    }
                }
                Err(error) if error.type_uri() == CoreProblem::NotFound.type_uri() => {
                    for id in &group {
                        match resolver
                            .resolve(&context, scope, std::slice::from_ref(id))
                            .await
                        {
                            Ok(found) => {
                                for summary in found {
                                    if summary.id == *id {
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
    /// `refresh` marks a reindex submission, which also replaces an equal revision.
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
            },
        )
        .await
    }

    /// Deletes the household's tombstones older than `[search] tombstone_days`.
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
             WHERE household_id = $1 AND deleted_at < now() - make_interval(days => $2)",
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
    /// upsert must be higher.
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
        } = submission;
        let household = tx.household();
        sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtextextended($1, 0))")
            .bind(format!("core.search-index:{household}"))
            .execute(tx.conn())
            .await
            .map_err(storage)?;
        sqlx::query(
            "INSERT INTO core.search_pending AS p \
               (household_id, object_id, kind, revision, op, refresh, doc) \
             VALUES ($1, $2, $3, $4, $5, $6, $7::jsonb) \
             ON CONFLICT (household_id, object_id) DO UPDATE SET \
               kind = excluded.kind, revision = excluded.revision, op = excluded.op, \
               refresh = excluded.refresh, doc = excluded.doc, queued_at = now() \
             WHERE CASE \
               WHEN excluded.op = 'delete' THEN excluded.revision >= p.revision \
               WHEN p.op = 'delete'          THEN excluded.revision >  p.revision \
               WHEN excluded.refresh         THEN excluded.revision >= p.revision \
               ELSE                               excluded.revision >  p.revision \
             END",
        )
        .bind(household)
        .bind(object)
        .bind(kind)
        .bind(revision)
        .bind(op)
        .bind(refresh)
        .bind(doc)
        .execute(tx.conn())
        .await
        .map_err(storage)?;
        // The drain skips rows of modules the household disabled, so they stay queued.
        self.jobs
            .enqueue(
                tx,
                EnqueueRequest::new(SEARCH_INDEX_JOB, "{}").dedup_key("drain"),
            )
            .await
            .map(|_| ())
            .map_err(|error| SearchError::Storage(error.to_string()))
    }

    /// Applies the household's queue until it is empty.
    ///
    /// # Errors
    ///
    /// Never; a failure becomes a retry of the job.
    pub async fn drain(&self, ctx: JobCtx) -> JobOutcome {
        loop {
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
        sqlx::query(
            "INSERT INTO core.search_settings (household_id) VALUES ($1) \
             ON CONFLICT (household_id) DO NOTHING",
        )
        .bind(tx.household())
        .execute(tx.conn())
        .await?;
        let (generation, lang): (i64, String) = sqlx::query_as(
            "SELECT generation, lang::text FROM core.search_settings \
             WHERE household_id = $1 FOR SHARE",
        )
        .bind(tx.household())
        .fetch_one(tx.conn())
        .await?;
        Ok((generation, lang))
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
}

/// One claimed pending row.
pub(crate) struct PendingRow {
    pub(crate) object_id: Uuid,
    pub(crate) kind: String,
    pub(crate) revision: i64,
    pub(crate) op: String,
    pub(crate) refresh: bool,
    pub(crate) doc: Option<serde_json::Value>,
}

/// Claims up to [`BATCH`] rows of enabled modules, skipping rows another drain holds.
pub(crate) async fn claim(
    tx: &mut stube_sdk::HouseholdTx,
    household: HouseholdId,
    disabled: &[String],
) -> Result<Vec<PendingRow>, sqlx::Error> {
    let rows: Vec<(Uuid, String, i64, String, bool, Option<serde_json::Value>)> = sqlx::query_as(
        "SELECT object_id, kind, revision, op, refresh, doc FROM core.search_pending \
         WHERE household_id = $1 AND split_part(kind, '/', 1) <> ALL($2) \
         ORDER BY queued_at, object_id \
         FOR UPDATE SKIP LOCKED LIMIT $3",
    )
    .bind(household)
    .bind(disabled)
    .bind(BATCH)
    .fetch_all(tx.conn())
    .await?;
    Ok(rows
        .into_iter()
        .map(|(object_id, kind, revision, op, refresh, doc)| PendingRow {
            object_id,
            kind,
            revision,
            op,
            refresh,
            doc,
        })
        .collect())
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
            updated_at, generation, tsv) \
         VALUES ($1, $2, $3, $4, $5, $6, $7::regconfig, $8::jsonb, $9, $10, $11, \
           setweight(to_tsvector($7::regconfig, $5), 'A') \
           || setweight(to_tsvector($7::regconfig, $6), 'C') \
           || setweight(to_tsvector('simple', $5), 'B') \
           || setweight(to_tsvector('simple', $6), 'D')) \
         ON CONFLICT (household_id, object_id) DO UPDATE SET \
           kind = excluded.kind, revision = excluded.revision, title = excluded.title, \
           body = excluded.body, lang = excluded.lang, facets = excluded.facets, \
           created_at = excluded.created_at, updated_at = excluded.updated_at, \
           generation = excluded.generation, tsv = excluded.tsv",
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

    fn remove<'a>(
        &'a self,
        tx: &'a mut stube_sdk::HouseholdTx,
        id: &'a GlobalId,
        revision: i64,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(self.submit_remove(tx, id, revision))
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

/// Contributes the drain job kind.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut stube_sdk::Contributions) -> Result<(), stube_sdk::ModuleError> + Send + Sync + 'static
{
    let handle = handle.clone();
    move |contributions| {
        contributions.add(
            JobKind::new(SEARCH_INDEX_JOB, Arc::new(DrainJob(handle.clone())))
                .lease(Duration::from_secs(300)),
        );
        crate::activity::contribute(contributions);
        crate::lifecycle::contribute(&handle, contributions);
        crate::delete::contribute(&handle, contributions);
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
    SearchError::Storage(error.to_string())
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(db_error)`, which passes the error by value"
)]
fn db_error(error: sqlx::Error) -> String {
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
fn too_big(error: &sqlx::Error) -> bool {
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
    use std::sync::Arc;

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

    /// A resolver for `notes/note` that omits the objects in `missing`.
    struct NoteResolver {
        missing: Arc<BTreeSet<Uuid>>,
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
    }

    impl Notes {
        fn new(missing: BTreeSet<Uuid>) -> Self {
            Self {
                missing: Arc::new(missing),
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
        let mut registry = Registry::default();
        registry.register(Box::new(Notes::new(missing))).unwrap();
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

    /// A cursor service the query tests never reach.
    struct NoCursors;

    impl Cursors for NoCursors {
        fn seal(
            &self,
            _principal: &Principal,
            _op: &str,
            _query_fp: [u8; 32],
            _keyset: &serde_json::Value,
        ) -> Result<String, Problem> {
            unreachable!("the query tests do not seal cursors")
        }

        fn open(
            &self,
            _principal: &Principal,
            _op: &str,
            _query_fp: [u8; 32],
            _cursor: &str,
        ) -> Result<serde_json::Value, Problem> {
            unreachable!("the query tests do not open cursors")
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
        .cursors(Arc::new(NoCursors))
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
                    &SearchConfig {
                        post_filter_floor_ms: 0,
                        ..SearchConfig::default()
                    },
                    authz.clone(),
                    Arc::new(crate::testing::EnabledModules::for_sources(&contributions)),
                )
                .with_query_services(contributions, Arc::new(NoCursors)),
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

        async fn remove(&self, object: Uuid, revision: i64) -> Result<(), SearchError> {
            let id = GlobalId::from_parts(MODULE, "note", object).unwrap();
            let mut tx = self.begin().await;
            let result = self.service.submit_remove(&mut tx, &id, revision).await;
            tx.commit().await.unwrap();
            result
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

        fixture.submit(object, 5, "five again", true).await.unwrap();
        assert_eq!(fixture.pending().await, [(5, "upsert".into(), true)]);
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

    // search-ranked-refill group 1: baselines for the ranked path. Notes are
    // `object(1)`, `object(2)`, ...; with identical text the lexical rank of
    // `object(n)` is `n`, because `updated_at` falls as `n` rises.

    /// What the `RefillResolver`s were asked for: every id in call order, and the type and
    /// size of each call.
    #[derive(Default)]
    struct RefillLog {
        ids: std::sync::Mutex<Vec<Uuid>>,
        calls: std::sync::Mutex<Vec<(&'static str, usize)>>,
        /// The account whose resolver calls omit `missing`; every caller's when `None`.
        omit_for: std::sync::Mutex<Option<stube_sdk::AccountId>>,
        /// The account and size of each resolver call.
        callers: std::sync::Mutex<Vec<(Option<stube_sdk::AccountId>, usize)>>,
    }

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
            let summaries = ids
                .iter()
                .filter(|id| !(omitting && self.missing.contains(&id.uuid())))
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
            Box::pin(async move { Ok(summaries) })
        }
    }

    /// An embedder for `clip-vit-b32` that always asks for the vector `[1, 0, 0, 0]`.
    struct RefillEmbedder;

    impl QueryEmbedder for RefillEmbedder {
        fn space(&self) -> EmbeddingSpace {
            EmbeddingSpace::new("clip-vit-b32", 4, 0.3)
        }

        fn embed_query<'a>(
            &'a self,
            _text: &'a str,
        ) -> BoxFuture<'a, Result<Vec<f32>, SearchError>> {
            Box::pin(async { Ok(vec![1.0, 0.0, 0.0, 0.0]) })
        }
    }

    /// The `Notes` module with a recording resolver and, optionally, a query embedder.
    struct RefillNotes {
        missing: Arc<BTreeSet<Uuid>>,
        seen: RefillSeen,
        embedder: bool,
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
            if self.embedder {
                c.add::<Box<dyn QueryEmbedder>>(Box::new(RefillEmbedder));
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
        embedder: bool,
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
        embedder: bool,
        tune: impl FnOnce(&mut SearchConfig),
    ) -> (Fixture, RefillSeen) {
        refill_fixture_of(missing, embedder, false, tune).await
    }

    /// `refill_fixture` that, with `memo`, also registers the `notes/memo` type.
    async fn refill_fixture_of(
        missing: BTreeSet<Uuid>,
        embedder: bool,
        memo: bool,
        tune: impl FnOnce(&mut SearchConfig),
    ) -> (Fixture, RefillSeen) {
        let seen = RefillSeen::default();
        let contributions = refill_contributions(missing, &seen, embedder, memo);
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
            ..SearchConfig::default()
        };
        tune(&mut config);
        let service = Arc::new(
            SearchService::new(
                test_db.db().clone(),
                Arc::new(registry),
                &contributions,
                &SharedMetrics::default(),
                &config,
                authz.clone(),
                Arc::new(crate::testing::EnabledModules::for_sources(&contributions)),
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

            let pages = refill_pages(&fixture, ListedObjects::all, refill_query(20, None)).await;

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
            let recorder = Arc::new(std::sync::Mutex::new(Vec::new()));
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
        let recorder = Arc::new(std::sync::Mutex::new(Vec::new()));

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

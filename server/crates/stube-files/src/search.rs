//! Files search documents and indexing job (files design D16).

use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::{Query, State};
use axum::routing::get;
use futures_util::StreamExt;
use http::Method;
use serde::{Deserialize, Serialize};
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload, RecurringJob, typed_handler,
};
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::{
    Components, Content, ObjectBuilder, Ref, Required, Response as ApiResponse, Schema, Type,
};
use stube_sdk::route::{RouteMeta, ScopeLevel};
use stube_sdk::scope::TxScope;
use stube_sdk::search::{
    DocumentPage, DocumentSource, Facet, FacetFilter, IndexDocument, Search, SearchHit, SearchPage,
    SearchQuery, SearchSource,
};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    BoxFuture, CoreProblem, FieldError, GlobalId, ModuleCtx, ObjectResolver, Principal, Problem,
    RouteSpec,
};
use uuid::Uuid;

use crate::config::FilesConfig;
use crate::jobs::Slot;
use crate::tree::{Chain, Kind};

/// The job that updates one live node's search document.
pub const INDEX_JOB: &str = "files.index";
/// The most content bytes indexed from one file.
const MAX_INDEX_BYTES: i64 = 1 << 20;
/// The text stored in the core search document.
const INDEX_TEXT_BYTES: u64 = 256 * 1024;
/// The number of nodes one source page returns.
const PAGE_SIZE: u16 = 100;
/// The most core search hits one folder query scans before reporting truncation: the core
/// serves at most this many ranked hits per query, so a scan that reaches it may have
/// missed descendants.
const MAX_FOLDER_SCAN: usize = 200;

/// Adds Files search sources, the index job, and its event subscriber, all bound to `slot`.
pub(crate) fn contribute(contributions: &mut stube_sdk::Contributions, slot: &Slot) {
    contributions.add(SearchSource::new(
        "files/file",
        Arc::new(FilesDocuments {
            kind: Kind::File,
            slot: Arc::clone(slot),
        }),
    ));
    contributions.add(SearchSource::new(
        "files/folder",
        Arc::new(FilesDocuments {
            kind: Kind::Folder,
            slot: Arc::clone(slot),
        }),
    ));
    let cleanup_slot = Arc::clone(slot);
    contributions.add(JobKind::new(
        CLEANUP_JOB,
        typed_handler(move |job, request: CleanupRequest| {
            cleanup_job(Arc::clone(&cleanup_slot), job, request)
        }),
    ));
    contributions.add(RecurringJob::new(CLEANUP_JOB, CLEANUP_JOB, "*/10 * * * *").per_household());
    let job_slot = Arc::clone(slot);
    contributions.add(
        JobKind::new(
            IndexRequest::KIND,
            typed_handler(move |job, request: IndexRequest| {
                index_job(Arc::clone(&job_slot), job, request)
            }),
        )
        .lease(Duration::from_secs(120)),
    );
    contributions.add(EventSubscriber::new(
        "files.search-index",
        [
            "dev.stube.files.file.created",
            "dev.stube.files.file.updated",
            "dev.stube.files.file.moved",
            "dev.stube.files.file.trashed",
            "dev.stube.files.file.restored",
            "dev.stube.files.file.deleted",
            "dev.stube.files.folder.created",
            "dev.stube.files.folder.updated",
            "dev.stube.files.folder.moved",
            "dev.stube.files.folder.trashed",
            "dev.stube.files.folder.restored",
            "dev.stube.files.folder.deleted",
        ],
        Arc::new(IndexEvents(Arc::clone(slot))),
    ));
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchRequest {
    #[serde(default)]
    q: String,
    folder: Option<String>,
    media: Option<String>,
    cursor: Option<String>,
}

/// One page of Files search results.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
struct FilesSearchResponse {
    items: Vec<FilesSearchItem>,
    next_cursor: Option<String>,
    /// The folder scan reached its budget, so descendants may be missing. It is a budget
    /// flag, not proof of more matches: the core has no signal for that.
    truncated: bool,
}

/// One visible file or folder that matched.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
struct FilesSearchItem {
    id: String,
    #[serde(rename = "type")]
    type_name: String,
    title: String,
    subtitle: Option<String>,
    icon: String,
    mime: Option<String>,
    updated_at: String,
    deep_link: String,
    web_url: Option<String>,
    snippet: String,
    score: f32,
}

impl FilesSearchItem {
    fn new(summary: stube_sdk::ObjectSummary, hit: SearchHit) -> Result<Self, Problem> {
        Ok(Self {
            id: summary.id.to_string(),
            type_name: summary.r#type,
            title: summary.title,
            subtitle: summary.subtitle,
            icon: summary.icon,
            mime: summary.mime,
            updated_at: summary
                .updated_at
                .format(&Rfc3339)
                .map_err(|error| Problem::internal(&error))?,
            deep_link: summary.deep_link,
            web_url: summary.web_url,
            snippet: hit.snippet,
            score: hit.score,
        })
    }
}

async fn search_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Query(request): Query<SearchRequest>,
) -> Result<Json<FilesSearchResponse>, Problem> {
    let folder = request.folder.as_deref().map(parse_folder_id).transpose()?;
    let scope = TxScope::from_principal(&principal)?;
    if let Some(folder) = &folder {
        let mut tx = ctx.begin(&scope).await?;
        let visible = ctx
            .authz()?
            .check(&mut tx, &principal, "view", &ObjectRef::from(folder))
            .await?;
        // Trashing keeps a node's tuples, so visibility alone does not rule out the trash.
        if !visible
            || !Chain::load(&mut tx, folder.uuid())
                .await?
                .is_some_and(|chain| chain.is_live())
        {
            return Err(Problem::core(CoreProblem::NotFound));
        }
        tx.commit().await?;
    }

    let source = CoreScan {
        ctx: &ctx,
        scope: &scope,
        principal: &principal,
        search: ctx.search().map_err(|error| Problem::internal(&error))?,
        text: &request.q,
        media: request.media.as_deref(),
        folder: folder.as_ref().map(GlobalId::uuid),
    };
    let Scan {
        hits,
        next_cursor,
        truncated,
    } = scan_core(&source, request.cursor).await?;
    let summaries = resolve_hits(&ctx, &scope, &hits).await?;
    let by_id: std::collections::BTreeMap<_, _> = summaries
        .into_iter()
        .map(|summary| (summary.id.clone(), summary))
        .collect();
    let items = hits
        .into_iter()
        .filter_map(|hit| by_id.get(&hit.id).cloned().map(|summary| (summary, hit)))
        .map(|(summary, hit)| FilesSearchItem::new(summary, hit))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(FilesSearchResponse {
        items,
        next_cursor,
        truncated,
    }))
}

/// What a search request reads from the core and keeps of it.
trait ScanSource: Sync {
    /// Whether the hits are restricted to one folder's descendants.
    fn scoped(&self) -> bool;

    /// One core page of at most `limit` hits.
    fn fetch(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> BoxFuture<'_, Result<SearchPage, Problem>>;

    /// The hits of a fetched page that belong in the response.
    fn keep(&self, hits: Vec<SearchHit>) -> BoxFuture<'_, Result<Vec<SearchHit>, Problem>>;
}

/// The hits a scan kept and how it ended.
#[derive(Debug)]
struct Scan {
    hits: Vec<SearchHit>,
    next_cursor: Option<String>,
    truncated: bool,
}

/// Reads core pages from `cursor`. An unscoped request is one page. A scoped one keeps
/// paging while it has budget: it never requests more than the `MAX_FOLDER_SCAN` core hits
/// in total, however short the pages the core returns are, and reports `truncated` with the
/// core's cursor once the budget is spent.
async fn scan_core(source: &impl ScanSource, mut cursor: Option<String>) -> Result<Scan, Problem> {
    if !source.scoped() {
        let page = source.fetch(cursor, u32::from(PAGE_SIZE)).await?;
        return Ok(Scan {
            hits: source.keep(page.items).await?,
            next_cursor: page.next_cursor,
            truncated: false,
        });
    }
    let mut hits = Vec::new();
    let mut scanned = 0;
    loop {
        let remaining = MAX_FOLDER_SCAN.saturating_sub(scanned);
        let limit = remaining.min(usize::from(PAGE_SIZE));
        let page = source
            .fetch(cursor.take(), u32::try_from(limit).unwrap_or(u32::MAX))
            .await?;
        scanned = scanned.saturating_add(page.items.len());
        let empty_page = page.items.is_empty();
        hits.extend(source.keep(page.items).await?);
        let truncated = scanned >= MAX_FOLDER_SCAN;
        // An empty page with a cursor would never spend the budget.
        if truncated || empty_page || page.next_cursor.is_none() {
            return Ok(Scan {
                hits,
                next_cursor: page.next_cursor,
                truncated,
            });
        }
        cursor = page.next_cursor;
    }
}

/// The core search of one request and the folder filter over its pages.
struct CoreScan<'a> {
    ctx: &'a ModuleCtx,
    scope: &'a TxScope,
    principal: &'a Principal,
    search: &'a dyn Search,
    text: &'a str,
    media: Option<&'a str>,
    folder: Option<Uuid>,
}

impl ScanSource for CoreScan<'_> {
    fn scoped(&self) -> bool {
        self.folder.is_some()
    }

    fn fetch(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> BoxFuture<'_, Result<SearchPage, Problem>> {
        let mut query = SearchQuery::new(self.text);
        query.types = vec!["files/file".to_owned(), "files/folder".to_owned()];
        query.limit = Some(limit);
        query.cursor = cursor;
        if let Some(media) = self.media {
            query.facet_filters = vec![FacetFilter::new("media", [media.to_owned()])];
        }
        self.search.query(self.principal, query)
    }

    fn keep(&self, hits: Vec<SearchHit>) -> BoxFuture<'_, Result<Vec<SearchHit>, Problem>> {
        Box::pin(async move {
            match self.folder {
                Some(folder) => descendants(self.ctx, self.scope, folder, hits).await,
                None => Ok(hits),
            }
        })
    }
}

fn parse_folder_id(raw: &str) -> Result<GlobalId, Problem> {
    let id = raw
        .parse::<GlobalId>()
        .map_err(|error| Problem::validation([FieldError::new("/folder", error.to_string())]))?;
    if id.module() != "files" || id.type_name() != "folder" {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    Ok(id)
}

async fn descendants(
    ctx: &ModuleCtx,
    scope: &TxScope,
    folder: Uuid,
    hits: Vec<SearchHit>,
) -> Result<Vec<SearchHit>, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let mut kept = Vec::new();
    for hit in hits {
        if Chain::load(&mut tx, hit.id.uuid())
            .await?
            .is_some_and(|chain| {
                chain.is_live() && chain.nodes().iter().skip(1).any(|node| node.id == folder)
            })
        {
            kept.push(hit);
        }
    }
    tx.commit().await?;
    Ok(kept)
}

async fn resolve_hits(
    ctx: &ModuleCtx,
    scope: &TxScope,
    hits: &[SearchHit],
) -> Result<Vec<stube_sdk::ObjectSummary>, Problem> {
    let files: Vec<_> = hits
        .iter()
        .filter(|hit| hit.id.type_name() == "file")
        .map(|hit| hit.id.clone())
        .collect();
    let folders: Vec<_> = hits
        .iter()
        .filter(|hit| hit.id.type_name() == "folder")
        .map(|hit| hit.id.clone())
        .collect();
    let mut summaries = crate::resolvers::FileResolver
        .resolve(ctx, scope, &files)
        .await?;
    summaries.extend(
        crate::resolvers::FolderResolver
            .resolve(ctx, scope, &folders)
            .await?,
    );
    Ok(summaries)
}

/// The Files search route, scoped to indexed Files objects.
#[must_use]
pub(crate) fn routes() -> Vec<RouteSpec> {
    vec![
        RouteSpec::new(1, Method::GET, "/search", get(search_route), operation())
            .with_meta(
                RouteMeta::rest(&Method::GET)
                    .with_scope(ScopeLevel::Read)
                    .with_extra_scope("core:read"),
            )
            .with_components(components()),
    ]
}

/// The `searchFiles` operation: its query parameters and the page it answers with.
fn operation() -> Operation {
    let text = || Schema::Object(ObjectBuilder::new().schema_type(Type::String).build());
    let query = |name: &str, description: &str| {
        Parameter::builder()
            .name(name)
            .parameter_in(ParameterIn::Query)
            .required(Required::False)
            .description(Some(description))
            .schema(Some(text()))
            .build()
    };
    let mut ok = ApiResponse::new("The visible Files search results");
    ok.content.insert(
        "application/json".to_owned(),
        Content::new(Some(Ref::from_schema_name("FilesSearchResponse"))).into(),
    );
    let mut not_found = ApiResponse::new("The folder does not exist or is not visible");
    not_found.content.insert(
        "application/problem+json".to_owned(),
        Content::new(Some(Ref::from_schema_name("Problem"))).into(),
    );
    OperationBuilder::new()
        .operation_id(Some("searchFiles"))
        .tag("files")
        .parameter(query("q", "The words to search for"))
        .parameter(query(
            "folder",
            "A folder's global ID: keep only its descendants",
        ))
        .parameter(query("media", "A media type facet to filter by"))
        .parameter(query("cursor", "The `next_cursor` of the previous page"))
        .response("200", ok)
        .response("404", not_found)
        .build()
}

/// The schemas the search operation references.
fn components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    components.schemas.insert(
        "FilesSearchResponse".to_owned(),
        FilesSearchResponse::schema(),
    );
    components
        .schemas
        .insert("FilesSearchItem".to_owned(), FilesSearchItem::schema());
    components
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct IndexRequest {
    id: GlobalId,
    revision: i64,
}

impl JobPayload for IndexRequest {
    const KIND: &'static str = INDEX_JOB;
}

/// The job that updates `id`'s search document at `revision`, one pending job per node.
pub(crate) fn index_request(
    id: &GlobalId,
    revision: i64,
) -> Result<EnqueueRequest, serde_json::Error> {
    let request = IndexRequest {
        id: id.clone(),
        revision,
    };
    Ok(EnqueueRequest::typed(&request)?.dedup_key(format!("node:{}", id.uuid())))
}

/// The recurring job that removes the documents of Mac helper files indexed before they
/// were skipped.
pub(crate) const CLEANUP_JOB: &str = "files.search-helper-cleanup";

/// The most helper files one cleanup run handles.
const CLEANUP_BATCH: i64 = 500;

#[derive(Debug, Serialize, Deserialize)]
struct CleanupRequest {}

impl JobPayload for CleanupRequest {
    const KIND: &'static str = CLEANUP_JOB;
}

/// Whether `name` is a file the Mac leaves beside the one copied: an `AppleDouble` companion
/// (`._name`) or `.DS_Store`. Such a file is stored and served but never a search result;
/// other dotfiles are searchable. The same rule is in the migration's partial index.
fn is_mac_helper(name: &str) -> bool {
    name == ".DS_Store" || name.starts_with("._")
}

async fn cleanup_job(slot: Slot, job: JobCtx, _request: CleanupRequest) -> JobOutcome {
    let Some(ctx) = slot.get() else {
        return JobOutcome::Retry {
            after: Some(Duration::from_millis(500)),
            code: error_code("not-ready"),
        };
    };
    let Some(scope) = job.scope() else {
        return JobOutcome::Permanent {
            code: error_code("wrong-scope"),
        };
    };
    match cleanup(ctx, &scope).await {
        Ok(()) => JobOutcome::Done,
        Err(problem) => {
            tracing::warn!(problem = ?problem, "Files search cleanup failed");
            JobOutcome::Retry {
                after: None,
                code: error_code("cleanup-failed"),
            }
        }
    }
}

/// Removes the search documents of up to [`CLEANUP_BATCH`] helper files not handled yet and
/// marks them.
async fn cleanup(ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "SELECT id, kind, version FROM m_files.nodes \
         WHERE household_id = core.current_household() AND NOT search_dropped \
           AND (name = '.DS_Store' OR left(name, 2) = '._') \
         ORDER BY id LIMIT $1 FOR UPDATE SKIP LOCKED",
    )
    .bind(CLEANUP_BATCH)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    for (id, kind, version) in &rows {
        let id = GlobalId::from_parts("files", Kind::parse(kind)?.segment(), *id)
            .map_err(|error| Problem::internal(&error))?;
        ctx.search()
            .map_err(|error| Problem::internal(&error))?
            .remove(&mut tx, &id, *version)
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    let ids: Vec<Uuid> = rows.iter().map(|(id, _, _)| *id).collect();
    sqlx::query(
        "UPDATE m_files.nodes SET search_dropped = true \
         WHERE household_id = core.current_household() AND id = ANY($1)",
    )
    .bind(&ids)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(())
}

#[derive(Debug)]
struct IndexEvents(Slot);

impl EventHandler for IndexEvents {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(tx) = delivery.household_tx() else {
                return Err(error_code("wrong-scope"));
            };
            let Some(ctx) = self.0.get() else {
                return Err(error_code("not-ready"));
            };
            let Some(revision) = event.subject_version else {
                return Err(error_code("missing-revision"));
            };
            let jobs = ctx.jobs().map_err(|error| {
                tracing::warn!(%error, "Files search job service unavailable");
                error_code("jobs-unavailable")
            })?;
            let enqueue = index_request(&event.subject, revision)
                .map_err(|_| error_code("payload-invalid"))?;
            jobs.enqueue(tx, enqueue).await.map_err(|error| {
                tracing::warn!(%error, "Files search job enqueue failed");
                error_code("enqueue-failed")
            })?;
            Ok(())
        })
    }
}

#[derive(Debug)]
struct FilesDocuments {
    kind: Kind,
    slot: Slot,
}

impl DocumentSource for FilesDocuments {
    fn page<'a>(
        &'a self,
        scope: &'a TxScope,
        cursor: Option<String>,
    ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
        Box::pin(async move {
            let ctx = self
                .slot
                .get()
                .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
            let after = cursor
                .as_deref()
                .map(Uuid::parse_str)
                .transpose()
                .map_err(|error| {
                    Problem::validation([FieldError::new("/cursor", error.to_string())])
                })?
                .unwrap_or(Uuid::nil());
            let mut tx = ctx.begin(scope).await?;
            let rows = page_rows(&mut tx, after, self.kind).await?;
            let page_len = usize::from(PAGE_SIZE);
            let has_more = rows.len() > page_len;
            let rows: Vec<_> = rows.into_iter().take(page_len).collect();
            let next_cursor = has_more
                .then(|| rows.last().map(|row| row.id.to_string()))
                .flatten();
            let mut live = Vec::with_capacity(rows.len());
            for row in rows {
                if is_mac_helper(&row.name) {
                    continue;
                }
                if Chain::load(&mut tx, row.id)
                    .await?
                    .is_some_and(|chain| chain.is_live())
                {
                    live.push(row);
                }
            }
            tx.commit().await?;
            let mut documents = Vec::with_capacity(live.len());
            for row in live {
                documents.push(document(ctx, scope, row).await?);
            }
            Ok(DocumentPage::new(documents, next_cursor))
        })
    }
}

#[derive(Debug, sqlx::FromRow)]
struct SearchRow {
    id: Uuid,
    kind: String,
    name: String,
    version: i64,
    space_id: Uuid,
    origin: String,
    size: i64,
    media_type: Option<String>,
    blob_hash: Option<Vec<u8>>,
    created_at: OffsetDateTime,
    modified_at: OffsetDateTime,
}

async fn page_rows(
    tx: &mut stube_sdk::HouseholdTx,
    after: Uuid,
    kind: Kind,
) -> Result<Vec<SearchRow>, Problem> {
    stube_sdk::db::sqlx::query_as::<_, SearchRow>(
        "SELECT id, kind, name, version, space_id, origin, size, media_type, blob_hash, \
                created_at, modified_at FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id > $1 AND kind = $2 \
         ORDER BY id LIMIT $3",
    )
    .bind(after)
    .bind(kind.segment())
    .bind(i64::from(PAGE_SIZE) + 1)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

async fn document(
    ctx: &ModuleCtx,
    scope: &TxScope,
    row: SearchRow,
) -> Result<IndexDocument, Problem> {
    let kind = Kind::parse(&row.kind)?;
    let max_index_bytes = ctx
        .config::<FilesConfig>()
        .map_err(|error| Problem::internal(&error))?
        .max_text_index_bytes
        .min(MAX_INDEX_BYTES as u64);
    let id = GlobalId::from_parts("files", kind.segment(), row.id)
        .map_err(|error| Problem::internal(&error))?;
    let mut body = String::new();
    // A zero-byte blob has no range to read; its document keeps the title alone.
    if kind == Kind::File
        && row.origin == "managed"
        && u64::try_from(row.size).is_ok_and(|size| (1..=max_index_bytes).contains(&size))
        && row.media_type.as_deref().is_some_and(indexable_text)
        && let Some(hash) = row.blob_hash.as_deref()
    {
        let hash: [u8; 32] = hash
            .try_into()
            .map_err(|_| Problem::internal(&InvalidBlobHash))?;
        let hash = stube_sdk::BlobHash::from_bytes(hash);
        let read = ctx
            .blobs()
            .map_err(|error| Problem::internal(&error))?
            .read(
                scope,
                &id,
                &hash,
                stube_sdk::ByteRange::Bounded {
                    first: 0,
                    last: INDEX_TEXT_BYTES - 1,
                },
            )
            .await?;
        let mut bytes = Vec::with_capacity(usize::try_from(INDEX_TEXT_BYTES).unwrap_or(0));
        let mut stream = read.body;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|error| Problem::internal(&error))?;
            let remaining = usize::try_from(INDEX_TEXT_BYTES)
                .unwrap_or(usize::MAX)
                .saturating_sub(bytes.len());
            bytes.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
        }
        body = drop_invalid_utf8(&bytes);
    }
    let mut document = IndexDocument::new(
        id,
        row.version,
        row.name,
        body,
        row.created_at,
        row.modified_at,
    )
    .facet(Facet::new("kind", [kind.segment()]))
    .facet(Facet::new("origin", [row.origin]))
    .facet(Facet::new("space", [row.space_id.to_string()]));
    if let Some(media) = row.media_type.as_deref().and_then(media_major_type) {
        document = document.facet(Facet::new("media", [media]));
    }
    Ok(document)
}

fn indexable_text(media: &str) -> bool {
    media.starts_with("text/") || media == "application/json"
}

fn media_major_type(media: &str) -> Option<&str> {
    media.split_once('/').map(|(major, _)| major)
}

fn drop_invalid_utf8(bytes: &[u8]) -> String {
    let mut remaining = bytes;
    let mut text = String::new();
    while !remaining.is_empty() {
        match std::str::from_utf8(remaining) {
            Ok(valid) => {
                text.push_str(valid);
                break;
            }
            Err(error) => {
                let valid_end = error.valid_up_to();
                // `valid_up_to` ends at a character boundary.
                text.push_str(std::str::from_utf8(&remaining[..valid_end]).unwrap_or_default());
                let invalid_len = error.error_len().unwrap_or(remaining.len() - valid_end);
                remaining = &remaining[valid_end.saturating_add(invalid_len)..];
            }
        }
    }
    text
}

async fn index_job(slot: Slot, job: JobCtx, request: IndexRequest) -> JobOutcome {
    let Some(ctx) = slot.get() else {
        return JobOutcome::Retry {
            after: Some(Duration::from_millis(500)),
            code: error_code("not-ready"),
        };
    };
    let Some(scope) = job.scope() else {
        return JobOutcome::Permanent {
            code: error_code("wrong-scope"),
        };
    };
    match index_node(ctx, &scope, request).await {
        Ok(()) => JobOutcome::Done,
        Err(problem) => {
            tracing::warn!(problem = ?problem, "Files search indexing failed");
            JobOutcome::Retry {
                after: None,
                code: error_code("index-failed"),
            }
        }
    }
}

async fn index_node(
    ctx: &ModuleCtx,
    scope: &TxScope,
    request: IndexRequest,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    // FOR SHARE waits for a writer that bumped the version but has not committed: its
    // enqueue found this job pending and added none, so a read of the old version would
    // lose the wake-up.
    let row = stube_sdk::db::sqlx::query_as::<_, SearchRow>(
        "SELECT id, kind, name, version, space_id, origin, size, media_type, blob_hash, \
                created_at, modified_at FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1 FOR SHARE",
    )
    .bind(request.id.uuid())
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some(row) = row else {
        ctx.search()
            .map_err(|error| Problem::internal(&error))?
            .remove(&mut tx, &request.id, request.revision)
            .await
            .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        return Ok(());
    };
    let kind = Kind::parse(&row.kind)?;
    let id = GlobalId::from_parts("files", kind.segment(), row.id)
        .map_err(|error| Problem::internal(&error))?;
    let live = Chain::load(&mut tx, row.id)
        .await?
        .is_some_and(|chain| chain.is_live());
    if live && !is_mac_helper(&row.name) {
        let document = document(ctx, scope, row).await?;
        ctx.search()
            .map_err(|error| Problem::internal(&error))?
            .index(&mut tx, document)
            .await
            .map_err(|error| Problem::internal(&error))?;
    } else {
        ctx.search()
            .map_err(|error| Problem::internal(&error))?
            .remove(&mut tx, &id, row.version.max(request.revision))
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    tx.commit().await?;
    Ok(())
}

#[derive(Debug, thiserror::Error)]
#[error("stored blob hash must be 32 bytes")]
struct InvalidBlobHash;

fn error_code(name: &'static str) -> ErrorCode {
    ErrorCode::new(name).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_index_filter_matches_design() {
        assert!(indexable_text("text/plain"));
        assert!(indexable_text("text/markdown"));
        assert!(indexable_text("text/csv"));
        assert!(indexable_text("application/json"));
        assert!(!indexable_text("application/pdf"));
        assert!(!indexable_text("application/problem+json"));
    }

    #[test]
    fn mac_helper_names_are_exactly_these() {
        for name in [".DS_Store", "._Mietvertrag.txt", "._", "._.DS_Store"] {
            assert!(is_mac_helper(name), "{name}");
        }
        for name in [
            "Mietvertrag.txt",
            ".gitignore",
            ".env.example",
            ".DS_Store.txt",
            ".ds_store",
            "a._b",
            "_.txt",
            ".",
        ] {
            assert!(!is_mac_helper(name), "{name}");
        }
    }

    #[test]
    fn invalid_utf8_bytes_are_dropped_without_replacing_valid_text() {
        assert_eq!(drop_invalid_utf8(b"one\xfftwo\xe2\x82"), "onetwo");
        assert_eq!(drop_invalid_utf8("ok💿".as_bytes()), "ok💿");
    }

    /// A core that serves `available` hits in pages of at most `page_len`, whatever limit
    /// it is asked for, and records every request as `(hits served before it, limit)`.
    struct FakeCore {
        scoped: bool,
        available: usize,
        page_len: usize,
        keep_hits: bool,
        endless_empty_pages: bool,
        requests: std::sync::Mutex<Vec<(usize, u32)>>,
    }

    impl FakeCore {
        fn new(available: usize, page_len: usize) -> Self {
            Self {
                scoped: true,
                available,
                page_len,
                keep_hits: true,
                endless_empty_pages: false,
                requests: std::sync::Mutex::default(),
            }
        }

        fn requests(&self) -> Vec<(usize, u32)> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl ScanSource for FakeCore {
        fn scoped(&self) -> bool {
            self.scoped
        }

        fn fetch(
            &self,
            cursor: Option<String>,
            limit: u32,
        ) -> BoxFuture<'_, Result<SearchPage, Problem>> {
            Box::pin(async move {
                let start = cursor.map_or(0, |cursor| cursor.parse().unwrap());
                self.requests.lock().unwrap().push((start, limit));
                if self.endless_empty_pages {
                    return Ok(SearchPage::new(
                        Vec::new(),
                        Some("again".to_owned()),
                        vec![],
                        true,
                    ));
                }
                let served = usize::try_from(limit)
                    .unwrap()
                    .min(self.page_len)
                    .min(self.available - start);
                let items = (start..start + served)
                    .map(|n| {
                        SearchHit::new(
                            GlobalId::from_parts("files", "file", v7_id(n)).unwrap(),
                            "",
                            0.0,
                            OffsetDateTime::UNIX_EPOCH,
                        )
                    })
                    .collect();
                let next = (start + served < self.available).then(|| (start + served).to_string());
                Ok(SearchPage::new(items, next, vec![], true))
            })
        }

        fn keep(&self, hits: Vec<SearchHit>) -> BoxFuture<'_, Result<Vec<SearchHit>, Problem>> {
            Box::pin(async move { Ok(if self.keep_hits { hits } else { Vec::new() }) })
        }
    }

    /// A deterministic, distinct v7 uuid per `n` (version 7, RFC 4122 variant).
    fn v7_id(n: usize) -> Uuid {
        const VERSION_7: u128 = 0x7 << 76;
        const VARIANT_RFC_4122: u128 = 0b10 << 62;
        Uuid::from_u128(u128::try_from(n).unwrap() | VERSION_7 | VARIANT_RFC_4122)
    }

    fn assert_budget_respected(requests: &[(usize, u32)]) {
        for &(served, limit) in requests {
            assert!(
                served + usize::try_from(limit).unwrap() <= MAX_FOLDER_SCAN,
                "asked for {limit} hits after {served}: past the {MAX_FOLDER_SCAN} budget"
            );
        }
    }

    #[tokio::test]
    async fn short_core_pages_with_a_cursor_never_fetch_past_the_budget() {
        let core = FakeCore::new(1_000, 7);

        let scan = scan_core(&core, None).await.unwrap();

        assert_budget_respected(&core.requests());
        assert_eq!(scan.hits.len(), MAX_FOLDER_SCAN);
        assert!(scan.truncated);
        assert_eq!(scan.next_cursor, Some(MAX_FOLDER_SCAN.to_string()));
        assert_eq!(core.requests().last(), Some(&(196, 4)));
    }

    #[tokio::test]
    async fn full_core_pages_stop_at_the_budget() {
        let core = FakeCore::new(1_000, usize::MAX);

        let scan = scan_core(&core, None).await.unwrap();

        assert_eq!(core.requests(), [(0, 100), (100, 100)]);
        assert_eq!(scan.hits.len(), MAX_FOLDER_SCAN);
        assert!(scan.truncated);
        assert!(scan.next_cursor.is_some());
    }

    #[tokio::test]
    async fn the_budget_counts_hits_the_folder_filter_drops() {
        let mut core = FakeCore::new(1_000, 7);
        core.keep_hits = false;

        let scan = scan_core(&core, None).await.unwrap();

        assert_budget_respected(&core.requests());
        assert_eq!(scan.hits, vec![]);
        assert!(scan.truncated);
    }

    #[tokio::test]
    async fn a_scan_that_exhausts_the_core_below_the_budget_is_not_truncated() {
        let core = FakeCore::new(120, 50);

        let scan = scan_core(&core, None).await.unwrap();

        assert_eq!(scan.hits.len(), 120);
        assert!(!scan.truncated);
        assert_eq!(scan.next_cursor, None);
    }

    /// The core cannot tell exactly the budget from more, so a scan that reaches it is
    /// truncated even when the core has no cursor left.
    #[tokio::test]
    async fn a_core_with_exactly_the_budget_is_truncated_without_a_cursor() {
        let core = FakeCore::new(MAX_FOLDER_SCAN, 50);

        let scan = scan_core(&core, None).await.unwrap();

        assert_budget_respected(&core.requests());
        assert_eq!(
            core.requests(),
            [(0, 100), (50, 100), (100, 100), (150, 50)]
        );
        assert_eq!(scan.hits.len(), MAX_FOLDER_SCAN);
        assert!(scan.truncated);
        assert_eq!(scan.next_cursor, None);
    }

    #[tokio::test]
    async fn an_empty_core_page_with_a_cursor_ends_the_scan() {
        let mut core = FakeCore::new(0, 50);
        core.endless_empty_pages = true;

        let scan = scan_core(&core, None).await.unwrap();

        assert_eq!(core.requests().len(), 1);
        assert!(!scan.truncated);
        assert_eq!(scan.next_cursor.as_deref(), Some("again"));
    }

    #[tokio::test]
    async fn an_unscoped_query_is_one_core_page_with_its_cursor() {
        let mut core = FakeCore::new(1_000, usize::MAX);
        core.scoped = false;

        let scan = scan_core(&core, None).await.unwrap();

        assert_eq!(core.requests(), [(0, u32::from(PAGE_SIZE))]);
        assert_eq!(scan.hits.len(), usize::from(PAGE_SIZE));
        assert!(!scan.truncated);
        assert_eq!(scan.next_cursor, Some(PAGE_SIZE.to_string()));
    }
}

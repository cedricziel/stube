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
    EnqueueRequest, ErrorCode, JobCtx, JobError, JobKind, JobOutcome, JobPayload, typed_handler,
};
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::{
    Components, Content, ObjectBuilder, Ref, Required, Response as ApiResponse, Schema, Type,
};
use stube_sdk::route::{RouteMeta, ScopeLevel};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::search::{
    DocumentPage, DocumentSource, Facet, FacetFilter, IndexDocument, MAX_BODY_BYTES, Search,
    SearchHit, SearchPage, SearchQuery, SearchSource,
};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    BlobError, BlobHash, BoxFuture, ByteRange, CoreProblem, FieldError, GlobalId, ModuleCtx,
    ObjectResolver, Principal, Problem, RouteSpec,
};
use uuid::Uuid;

use crate::config::FilesConfig;
use crate::jobs::Slot;
use crate::paperwork::Paperwork;
use crate::tree::{Chain, Kind};

/// The job that updates one live node's search document.
pub const INDEX_JOB: &str = "files.index";
/// The most content bytes indexed from one file.
const MAX_INDEX_BYTES: i64 = 1 << 20;
/// The text stored in the core search document.
const INDEX_TEXT_BYTES: usize = 256 * 1024;
/// The versions of the documents. 1: every file and folder; 2: no Mac helper file; 3, files
/// only: `paperwork_details`. Raise one when what those documents hold changes: the core then
/// rebuilds the household's documents of that type once, by itself.
const FILE_VERSION: u32 = 3;
const FOLDER_VERSION: u32 = 2;
/// The number of nodes one source page returns.
const PAGE_SIZE: u16 = 100;
/// How many document revisions one node version spans: the words of a PDF arrive after the
/// file, and those of a scan come and go, at the same node version, and the core only
/// replaces a document by a higher revision.
const REVISIONS_PER_VERSION: i64 = 1024;

/// The revision within a node version that only a removal carries: above every document.
const REMOVAL_OFFSET: i64 = REVISIONS_PER_VERSION - 1;

/// The most times the stored text of one scan changes. With up to 15 extractor versions it
/// stays below [`REMOVAL_OFFSET`].
pub(crate) const MAX_STEP: i64 = 1007;

/// The last step from which new text may still be stored: the step after that text is kept
/// for erasing it.
pub(crate) const LAST_TEXT_STEP: i64 = MAX_STEP - 2;

/// The step of a scan whose stored text changes, at `step` before; `None` when new text no
/// longer fits and the file stays without words. Erasing always fits.
pub(crate) fn next_step(step: i64, erases: bool) -> Option<i64> {
    (erases || step <= LAST_TEXT_STEP).then(|| step + 1)
}

/// A revision outside the range of its node version. It must never be saturated or wrapped:
/// two equal revisions would leave erased words in search.
#[derive(Debug, thiserror::Error)]
#[error("a Files search revision is out of range")]
pub(crate) struct RevisionOverflow;

/// The search revision of a node at `version` whose document holds the words made by
/// extractor version `words` (0: no text layer), after `step` changes of its scan text. A
/// new node version always outranks any document of the old one.
fn search_revision(version: i64, words: i64, step: i64) -> Result<i64, RevisionOverflow> {
    let offset = words
        .checked_add(step)
        .filter(|offset| (0..REMOVAL_OFFSET).contains(offset))
        .ok_or(RevisionOverflow)?;
    revision_at(version, offset)
}

/// The revision a removal of a node last seen at `version` carries: above every document
/// revision of that version, so a queued document of it never outlives the removal.
fn removal_revision(version: i64) -> Result<i64, RevisionOverflow> {
    revision_at(version, REMOVAL_OFFSET)
}

fn revision_at(version: i64, offset: i64) -> Result<i64, RevisionOverflow> {
    version
        .checked_mul(REVISIONS_PER_VERSION)
        .and_then(|base| base.checked_add(offset))
        .ok_or(RevisionOverflow)
}

/// The most core search hits one folder query scans before reporting truncation: the core
/// serves at most this many ranked hits per query, so a scan that reaches it may have
/// missed descendants.
const MAX_FOLDER_SCAN: usize = 200;

/// Adds Files search sources, the index job, and its event subscriber, all bound to `slot`.
pub(crate) fn contribute(contributions: &mut stube_sdk::Contributions, slot: &Slot) {
    contributions.add(
        SearchSource::new(
            "files/file",
            Arc::new(FilesDocuments {
                kind: Kind::File,
                slot: Arc::clone(slot),
            }),
        )
        .version(FILE_VERSION),
    );
    contributions.add(
        SearchSource::new(
            "files/folder",
            Arc::new(FilesDocuments {
                kind: Kind::Folder,
                slot: Arc::clone(slot),
            }),
        )
        .version(FOLDER_VERSION),
    );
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

/// The job that updates `id`'s search document at `revision`, one pending job per node. For
/// changes of the node itself: [`index_node`] waits for their transaction.
pub(crate) fn index_request(
    id: &GlobalId,
    revision: i64,
) -> Result<EnqueueRequest, serde_json::Error> {
    Ok(words_index_request(id, revision)?.dedup_key(format!("node:{}", id.uuid())))
}

/// [`index_request`] for words that changed while the node did not. It is never merged into a
/// waiting job: that job may read the words before this change is committed, and nothing
/// would ask again.
pub(crate) fn words_index_request(
    id: &GlobalId,
    revision: i64,
) -> Result<EnqueueRequest, serde_json::Error> {
    EnqueueRequest::typed(&IndexRequest {
        id: id.clone(),
        revision,
    })
}

/// Whether `name` is a file the Mac leaves beside the one copied: an `AppleDouble` companion
/// (`._name`) or `.DS_Store`. Such a file is stored and served but never a search result;
/// other dotfiles are searchable.
fn is_mac_helper(name: &str) -> bool {
    name == ".DS_Store" || name.starts_with("._")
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
            // The document holds no folder path, so reading the file again changes nothing.
            if crate::events::repeats_place(event) {
                return Ok(());
            }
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
            let mut place = match cursor {
                None => Place::default(),
                Some(cursor) => Place::parse(&cursor).ok_or_else(|| {
                    Problem::validation([FieldError::new("/cursor", "is not from this source")])
                })?,
            };
            let mut tx = ctx.begin(scope).await?;
            let rows = page_rows(&mut tx, place.after, self.kind).await?;
            let page_len = usize::from(PAGE_SIZE);
            let has_more = rows.len() > page_len;
            let rows: Vec<_> = rows.into_iter().take(page_len).collect();
            if let Some(last) = rows.last() {
                place.after = last.id;
            }
            let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
            let chains = Chain::load_many(&mut tx, &ids).await?;
            let live: Vec<_> = rows
                .into_iter()
                .filter(|row| {
                    !is_mac_helper(&row.name) && chains.get(&row.id).is_some_and(Chain::is_live)
                })
                .collect();
            let mut values = crate::paperwork::load(&mut tx, &ids).await?;
            tx.commit().await?;
            let mut documents = Vec::with_capacity(live.len());
            for row in live {
                let paperwork = values.remove(&row.id);
                let indexed = document(ctx, scope, row, paperwork).await?;
                place.lost += u64::from(indexed.lost);
                documents.push(indexed.document);
            }
            if !has_more {
                report_lost(place.lost);
            }
            Ok(DocumentPage::new(
                documents,
                has_more.then(|| place.cursor()),
            ))
        })
    }
}

/// A document, and whether the text is missing because the content of the file is lost.
struct Indexed {
    document: IndexDocument,
    lost: bool,
}

/// Where a run goes on, and how many files with lost content it has met.
#[derive(Debug, Default, PartialEq)]
struct Place {
    after: Uuid,
    lost: u64,
}

impl Place {
    /// A run that began before an update has a cursor without a count.
    fn parse(cursor: &str) -> Option<Self> {
        let (after, lost) = cursor.split_once(' ').unwrap_or((cursor, "0"));
        Some(Self {
            after: after.parse().ok()?,
            lost: lost.parse().ok()?,
        })
    }

    fn cursor(&self) -> String {
        format!("{} {}", self.after, self.lost)
    }
}

#[derive(Debug, sqlx::FromRow, Clone, PartialEq)]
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
    tx: &mut HouseholdTx,
    after: Uuid,
    kind: Kind,
) -> Result<Vec<SearchRow>, Problem> {
    sqlx::query_as::<_, SearchRow>(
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
    paperwork: Option<Paperwork>,
) -> Result<Indexed, Problem> {
    let kind = Kind::parse(&row.kind)?;
    let max_index_bytes = ctx
        .config::<FilesConfig>()
        .map_err(|error| Problem::internal(&error))?
        .max_text_index_bytes
        .min(MAX_INDEX_BYTES as u64);
    let id = GlobalId::from_parts("files", kind.segment(), row.id)
        .map_err(|error| Problem::internal(&error))?;
    let mut body = String::new();
    let mut words = 0;
    let mut step = 0;
    let mut lost = false;
    if kind == Kind::File
        && row.origin == "managed"
        && (row.media_type.as_deref() == Some("application/pdf")
            || crate::document_text::readable(
                row.media_type.as_deref().unwrap_or_default(),
                &row.name,
            ))
        && let Some(hash) = row.blob_hash.as_deref()
    {
        let mut tx = ctx.begin(scope).await?;
        let stored = crate::content_text::text(&mut tx, hash).await?;
        let scan = crate::scan_text::scanned(&mut tx, hash).await?;
        tx.commit().await?;
        if let Some(scan) = scan {
            body = scan.text;
            step = scan.step;
        }
        if let Some(stored) = stored {
            words = stored.step();
            body = stored.text;
        }
    }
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
        let hash = BlobHash::from_bytes(hash);
        match stored_text(ctx, scope, &id, &hash).await? {
            Some(text) => body = text,
            None => lost = true,
        }
    }
    if let Some(values) = &paperwork {
        body = with_values(&values.words(), body);
    }
    let mut document = IndexDocument::new(
        id,
        search_revision(row.version, words, step).map_err(|error| Problem::internal(&error))?,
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
    if let Some(values) = paperwork {
        document = document.facet(Facet::new("paperwork", ["yes"]));
        if let Some(year) = values.year() {
            document = document.facet(Facet::new("paperwork_year", [year.to_string()]));
        }
        if values == Paperwork::default() {
            document = document.facet(Facet::new("paperwork_details", ["none"]));
        }
    }
    Ok(Indexed { document, lost })
}

/// The start of a text file's stored content; `None` when the content is lost for good. A
/// storage that cannot be read now is an error, so that the caller tries again and nothing
/// loses its text.
async fn stored_text(
    ctx: &ModuleCtx,
    scope: &TxScope,
    id: &GlobalId,
    hash: &BlobHash,
) -> Result<Option<String>, Problem> {
    let blobs = ctx.blobs().map_err(|error| Problem::internal(&error))?;
    let read = async || {
        // The whole content, because only then the store checks it.
        let mut stream = blobs.read(scope, id, hash, ByteRange::Full).await?.body;
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|error| BlobError::Backend(error.to_string()))?;
            let room = INDEX_TEXT_BYTES.saturating_sub(bytes.len());
            bytes.extend_from_slice(&chunk[..chunk.len().min(room)]);
        }
        Ok::<_, BlobError>(drop_invalid_utf8(&bytes))
    };
    let mut result = read().await;
    // Content that fails its check ends like a broken read. The store remembers it, and the
    // next read says so.
    if matches!(result, Err(BlobError::Backend(_))) {
        result = read().await;
    }
    match result {
        Ok(text) => Ok(Some(text)),
        Err(BlobError::NotFound | BlobError::Corrupted) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Reports files whose content is lost, without their names.
fn report_lost(files: u64) {
    if files > 0 {
        tracing::warn!(
            files,
            "the content of files is lost; they are found by name, without their text"
        );
    }
}

/// `values` in front of `body`, whose end makes room: a longer document is refused.
fn with_values(values: &str, mut body: String) -> String {
    let room = MAX_BODY_BYTES.saturating_sub(values.len() + 1);
    if body.len() > room {
        crate::pdf_text::cut(&mut body, room);
        // Whole words only, so that half a number is never found.
        body.truncate(body.rfind(char::is_whitespace).unwrap_or_default());
    }
    if values.is_empty() {
        return body;
    }
    format!("{values}\n{body}")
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
    let search = ctx.search().map_err(|error| Problem::internal(&error))?;
    let mut tx = ctx.begin(scope).await?;
    let Some(node) = read_node(&mut tx, request.id.uuid()).await? else {
        search
            .remove(
                &mut tx,
                &request.id,
                removal_revision(request.revision).map_err(|error| Problem::internal(&error))?,
            )
            .await
            .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        return Ok(());
    };
    let kind = Kind::parse(&node.row.kind)?;
    let id = GlobalId::from_parts("files", kind.segment(), node.row.id)
        .map_err(|error| Problem::internal(&error))?;
    if !node.live || is_mac_helper(&node.row.name) {
        search
            .remove(
                &mut tx,
                &id,
                removal_revision(node.row.version.max(request.revision))
                    .map_err(|error| Problem::internal(&error))?,
            )
            .await
            .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        return Ok(());
    }
    tx.commit().await?;
    // Outside a transaction: reading the file takes connections of its own, and a writer of
    // the node need not wait for it.
    let Indexed { document, lost } =
        document(ctx, scope, node.row.clone(), node.paperwork.clone()).await?;
    let mut tx = ctx.begin(scope).await?;
    if read_node(&mut tx, node.row.id).await?.as_ref() == Some(&node) {
        report_lost(u64::from(lost));
        search
            .index(&mut tx, document)
            .await
            .map_err(|error| Problem::internal(&error))?;
    } else {
        // What was read no longer holds, and not every change need have asked for a run.
        // Where the change's own job still waits, this is merged into it.
        let again = index_request(&request.id, request.revision)
            .map_err(|error| Problem::internal(&error))?;
        ctx.jobs()
            .map_err(|error| Problem::internal(&error))?
            .enqueue(&mut tx, again)
            .await
            .map_err(JobError::into_problem)?;
    }
    tx.commit().await?;
    Ok(())
}

/// What a node's document is made of, as one transaction saw it.
#[derive(PartialEq)]
struct Node {
    row: SearchRow,
    live: bool,
    paperwork: Option<Paperwork>,
}

/// The node `id` as it is now, or `None` once it is gone.
async fn read_node(tx: &mut HouseholdTx, id: Uuid) -> Result<Option<Node>, Problem> {
    // FOR SHARE waits for a writer that bumped the version but has not committed: its
    // enqueue found this job pending and added none, so a read of the old version would
    // lose the wake-up.
    let row = sqlx::query_as::<_, SearchRow>(
        "SELECT id, kind, name, version, space_id, origin, size, media_type, blob_hash, \
                created_at, modified_at FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1 FOR SHARE",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let live = Chain::load(tx, row.id)
        .await?
        .is_some_and(|chain| chain.is_live());
    // The lock above keeps the values at the version of the row.
    let paperwork = crate::paperwork::load(tx, &[row.id]).await?.remove(&row.id);
    Ok(Some(Node {
        row,
        live,
        paperwork,
    }))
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

    fn revision(version: i64, words: i64, step: i64) -> i64 {
        search_revision(version, words, step).unwrap()
    }

    /// A node version after a restore: at least the time in microseconds.
    const RESTORED: i64 = 1_800_000_000_000_000;

    #[test]
    fn a_new_revision_outranks_every_old_one_of_the_same_version() {
        // The old scheme used `version * 16 + extractor version`, removals at 15.
        for version in [1, 7, RESTORED] {
            assert!(revision(version, 0, 0) > version * 16 + 15, "{version}");
        }
    }

    #[test]
    fn each_change_of_the_scan_text_outranks_the_one_before() {
        assert!(revision(7, 1, 0) > revision(7, 0, 0));
        assert!(revision(7, 0, 2) > revision(7, 0, 1));
        assert!(revision(7, 2, 1) > revision(7, 1, 1));
        assert!(removal_revision(7).unwrap() > revision(7, 15, MAX_STEP));
        assert!(revision(8, 0, 0) > removal_revision(7).unwrap());
    }

    #[test]
    fn after_a_restore_an_erasure_and_the_next_version_still_outrank_the_words() {
        let indexed = revision(RESTORED, 0, 1);
        let erased = revision(RESTORED, 0, 2);
        let next = revision(RESTORED + 1, 0, 2);
        assert!(indexed < erased && erased < next && next < i64::MAX);
    }

    #[test]
    fn a_revision_that_does_not_fit_is_an_error() {
        let largest = i64::MAX / 1024;
        assert!(search_revision(largest, 15, MAX_STEP).is_ok());
        assert!(removal_revision(largest).is_ok());
        assert!(search_revision(largest + 1, 0, 0).is_err());
        assert!(removal_revision(largest + 1).is_err());
        // Nor may an offset reach the removal revision or the next version's room.
        assert!(search_revision(1, 15, MAX_STEP + 1).is_err());
        assert!(search_revision(1, 0, i64::MAX).is_err());
    }

    #[test]
    fn the_last_step_is_kept_for_erasing() {
        let (text, erased) = (false, true);
        assert_eq!(next_step(0, text), Some(1));
        assert_eq!(next_step(1005, text), Some(1006));
        assert_eq!(next_step(1006, text), None, "the text stays erased");
        assert_eq!(next_step(1006, erased), Some(MAX_STEP));
        assert!(search_revision(7, 15, MAX_STEP).unwrap() < removal_revision(7).unwrap());
    }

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
    fn the_document_versions_are_raised_only_where_needed() {
        // Letters from before `paperwork_details` lack it; folders have nothing new, and a
        // household should not build their documents again for it.
        assert_eq!((FILE_VERSION, FOLDER_VERSION), (3, 2));
    }

    #[test]
    fn values_stand_in_front_and_the_text_makes_room_for_them() {
        assert_eq!(with_values("84.20", "Zaun".to_owned()), "84.20\nZaun");
        assert_eq!(with_values("", "Zaun".to_owned()), "Zaun");
        let full = format!("{}1234", "wort ".repeat((MAX_BODY_BYTES - 4) / 5));
        let body = with_values("84.20", full);
        assert!(body.len() <= MAX_BODY_BYTES);
        assert!(body.starts_with("84.20\nwort") && body.ends_with("wort"));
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
    fn a_run_counts_lost_files_from_page_to_page() {
        let place = Place {
            after: v7_id(3),
            lost: 7,
        };

        assert_eq!(Place::parse(&place.cursor()), Some(place));
        let old = Place {
            after: Uuid::from_u128(7),
            lost: 0,
        };
        assert_eq!(Place::parse(&Uuid::from_u128(7).to_string()), Some(old));
        assert_eq!(Place::parse("nonsense"), None);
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

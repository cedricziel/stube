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
    EnqueueRequest, ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload, typed_handler,
};
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::{
    Components, Content, ObjectBuilder, Ref, Required, Response as ApiResponse, Schema, Type,
};
use stube_sdk::route::{RouteMeta, ScopeLevel};
use stube_sdk::scope::TxScope;
use stube_sdk::search::{
    DocumentPage, DocumentSource, Facet, FacetFilter, IndexDocument, SearchHit, SearchQuery,
    SearchSource,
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

    let search = ctx.search().map_err(|error| Problem::internal(&error))?;
    let mut cursor = request.cursor;
    let mut scanned = 0;
    let mut hits = Vec::new();
    let mut next_cursor = None;
    let mut truncated = false;
    loop {
        let mut query = SearchQuery::new(request.q.clone());
        query.types = vec!["files/file".to_owned(), "files/folder".to_owned()];
        query.limit = Some(u32::from(PAGE_SIZE));
        query.cursor = cursor.take();
        if let Some(media) = &request.media {
            query.facet_filters = vec![FacetFilter::new("media", [media.clone()])];
        }
        let page = search.query(&principal, query).await?;
        scanned += page.items.len();
        let page_cursor = page.next_cursor;
        let candidates = if let Some(folder) = &folder {
            descendants(&ctx, &scope, folder.uuid(), page.items).await?
        } else {
            page.items
        };
        hits.extend(candidates);
        if folder.is_none() {
            next_cursor = page_cursor;
            break;
        }
        if scanned >= MAX_FOLDER_SCAN {
            next_cursor = page_cursor;
            truncated = true;
            break;
        }
        if page_cursor.is_none() {
            break;
        }
        cursor = page_cursor;
    }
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
    let row = stube_sdk::db::sqlx::query_as::<_, SearchRow>(
        "SELECT id, kind, name, version, space_id, origin, size, media_type, blob_hash, \
                created_at, modified_at FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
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
    if live {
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
    fn invalid_utf8_bytes_are_dropped_without_replacing_valid_text() {
        assert_eq!(drop_invalid_utf8(b"one\xfftwo\xe2\x82"), "onetwo");
        assert_eq!(drop_invalid_utf8("ok💿".as_bytes()), "ok💿");
    }
}

//! Files search documents and indexing job (files design D16).

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload, typed_handler,
};
use stube_sdk::scope::TxScope;
use stube_sdk::search::{DocumentPage, DocumentSource, Facet, IndexDocument, SearchSource};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{BoxFuture, CoreProblem, GlobalId, ModuleCtx, Problem};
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
                    Problem::validation([stube_sdk::FieldError::new("/cursor", error.to_string())])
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

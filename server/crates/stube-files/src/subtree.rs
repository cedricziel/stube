//! Subtree events (files design D10): trashing or restoring a folder publishes the same
//! verb for every file below it, in batches, according to each file's current state. A
//! trash that is reverted before the job runs therefore converges on `restored`. Folders
//! below it get no event; their version moves and their search document is re-queued, so
//! they leave and rejoin search with their files (D16).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::JobError;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload, typed_handler,
};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{GlobalId, ModuleCtx, Problem};
use uuid::Uuid;

use crate::events::{self, NodeData, Verb};
use crate::items::hex;
use crate::jobs::Slot;
use crate::tree::{Chain, Kind};

/// The job kind that publishes a folder's trashed/restored events file by file.
pub const KIND: &str = "files.subtree-sync";

/// The most nodes one batch publishes and commits.
pub const BATCH: usize = 500;

/// What a `files.subtree-sync` run walks: the folder whose subtree changed, from the file
/// id `after` so a retry resumes where the last committed batch stopped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncRequest {
    /// The folder that was trashed or restored.
    pub folder: Uuid,
    /// The last file id a committed batch published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Uuid>,
}

impl SyncRequest {
    /// The run over all of `folder`'s files.
    #[must_use]
    pub const fn folder(folder: Uuid) -> Self {
        Self {
            folder,
            after: None,
        }
    }
}

impl JobPayload for SyncRequest {
    const KIND: &'static str = KIND;
}

/// The job kind, contributed by the module and bound to its host's context `slot`.
#[must_use]
pub(crate) fn kind(slot: &Slot) -> JobKind {
    let slot = Arc::clone(slot);
    JobKind::new(
        SyncRequest::KIND,
        typed_handler(move |ctx, request| job(Arc::clone(&slot), ctx, request)),
    )
    .lease(Duration::from_secs(300))
}

/// Enqueues the run for `folder`, deduplicated so a trash and its quick restore share one
/// batch of work.
///
/// # Errors
///
/// `500 internal` when the jobs service is missing or fails.
pub async fn enqueue(ctx: &ModuleCtx, tx: &mut HouseholdTx, folder: Uuid) -> Result<(), Problem> {
    let payload = serde_json::to_string(&SyncRequest::folder(folder))
        .map_err(|error| Problem::internal(&error))?;
    ctx.jobs()
        .map_err(|error| Problem::internal(&error))?
        .enqueue(
            tx,
            EnqueueRequest::new(KIND, payload).dedup_key(format!("subtree:{folder}")),
        )
        .await
        .map_err(JobError::into_problem)?;
    Ok(())
}

/// Syncs one batch of `request`, up to `limit` nodes, and answers the last node id when more
/// remain.
///
/// # Errors
///
/// `internal` when the events service, the database or the transaction fails.
pub async fn step(
    ctx: &ModuleCtx,
    scope: &TxScope,
    request: &SyncRequest,
    limit: usize,
) -> Result<Option<Uuid>, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let Some(chain) = Chain::load(&mut tx, request.folder).await? else {
        // The folder was purged before the job ran; its files are gone too.
        tx.commit().await?;
        return Ok(None);
    };
    let (root, folder_path) = folder_scope(&chain);
    let folder_live = chain.is_live();
    let after = request.after.unwrap_or(Uuid::nil());
    let rows = batch(&mut tx, request.folder, after, limit).await?;
    if rows.is_empty() {
        tx.commit().await?;
        return Ok(None);
    }
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    // The versions the pump committed, not `row.version + 1`: a concurrent writer may have
    // bumped the row between the batch's `SELECT` and this `UPDATE`.
    let bumped: Vec<(Uuid, i64)> = sqlx::query_as(
        "UPDATE m_files.nodes SET version = core.next_version(version) \
          WHERE household_id = core.current_household() AND id = ANY($1) \
          RETURNING id, version",
    )
    .bind(&ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let versions: HashMap<Uuid, i64> = bumped.into_iter().collect();
    // Every node below a folder is in the folder's space.
    let account = events::home_account(&mut tx, rows[0].space).await?;
    for row in &rows {
        let version = versions.get(&row.id).copied().unwrap_or(row.version);
        if row.kind == Kind::Folder {
            enqueue_index(ctx, &mut tx, row.id, version).await?;
            continue;
        }
        let live = folder_live && !row.trashed;
        let mut data = row.data(root, &folder_path, live, version);
        data.account = account;
        let verb = if live { Verb::Restored } else { Verb::Trashed };
        events::publish(
            ctx,
            &mut tx,
            None,
            &data,
            events::verb(Kind::File, verb),
            &[],
        )
        .await?;
    }
    tx.commit().await?;
    Ok((rows.len() == limit).then(|| ids[ids.len() - 1]))
}

/// Queues the search update of the folder `id` at the version the sync just gave it.
async fn enqueue_index(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    id: Uuid,
    version: i64,
) -> Result<(), Problem> {
    let id = GlobalId::from_parts(crate::MODULE_ID, Kind::Folder.segment(), id)
        .map_err(|error| Problem::internal(&error))?;
    let request =
        crate::search::index_request(&id, version).map_err(|error| Problem::internal(&error))?;
    ctx.jobs()
        .map_err(|error| Problem::internal(&error))?
        .enqueue(tx, request)
        .await
        .map_err(JobError::into_problem)?;
    Ok(())
}

/// The space root and the space-relative path of the folder a run starts at.
fn folder_scope(chain: &Chain) -> (Uuid, String) {
    let nodes = chain.nodes();
    let root = nodes.last().map_or_else(Uuid::nil, |node| node.id);
    // Node first, root last: neither the node nor the root belongs to its ancestors.
    let above = nodes
        .get(1..nodes.len().saturating_sub(1))
        .unwrap_or_default();
    let mut names: Vec<&str> = above.iter().map(|node| node.name.as_str()).collect();
    names.reverse();
    names.push(chain.node().name.as_str());
    (root, names.join("/"))
}

/// One node below the folder as the batch needs it.
struct SubtreeRow {
    id: Uuid,
    kind: Kind,
    space: Uuid,
    parent: Option<Uuid>,
    name: String,
    size: i64,
    media_type: Option<String>,
    modified_at: time::OffsetDateTime,
    origin: String,
    blob_hash: Option<Vec<u8>>,
    mount: Option<Uuid>,
    content_version: i64,
    version: i64,
    trashed: bool,
    rel: String,
    by_account: bool,
}

impl SubtreeRow {
    /// The file's event data, `live` and `version` as the caller decided.
    fn data(&self, root: Uuid, folder_path: &str, live: bool, version: i64) -> NodeData {
        let path = if folder_path.is_empty() {
            self.rel.clone()
        } else {
            format!("{folder_path}/{}", self.rel)
        };
        NodeData {
            id: self.id,
            kind: Kind::File,
            root,
            space: self.space,
            account: None,
            parent: self.parent,
            name: self.name.clone(),
            path,
            size: self.size,
            media_type: self.media_type.clone(),
            modified_at: self.modified_at,
            origin: self.origin.clone(),
            blake3: self.blob_hash.as_deref().map(hex),
            mount: self.mount,
            content_version: self.content_version,
            version,
            live,
            by_account: self.by_account,
        }
    }
}

/// The columns one batched node row keeps, in query order.
type Row = (
    Uuid,
    String,
    Uuid,
    Option<Uuid>,
    String,
    i64,
    Option<String>,
    time::OffsetDateTime,
    String,
    Option<Vec<u8>>,
    Option<Uuid>,
    i64,
    i64,
    bool,
    String,
    bool,
);

/// The nodes below `folder` after `after`, `limit` of them in id order, each with its path
/// inside the folder and whether the folder's trash reaches it.
async fn batch(
    tx: &mut HouseholdTx,
    folder: Uuid,
    after: Uuid,
    limit: usize,
) -> Result<Vec<SubtreeRow>, Problem> {
    let rows: Vec<Row> = sqlx::query_as(
        "WITH RECURSIVE sub AS ( \
           SELECT n.id, n.parent_id, n.name, n.trashed_at IS NOT NULL AS trashed, \
                  n.name::text AS rel, 1 AS depth \
             FROM m_files.nodes n \
            WHERE n.household_id = core.current_household() AND n.parent_id = $1 \
           UNION ALL \
           SELECT n.id, n.parent_id, n.name, s.trashed OR n.trashed_at IS NOT NULL, \
                  s.rel || '/' || n.name, s.depth + 1 \
             FROM sub s JOIN m_files.nodes n \
               ON n.household_id = core.current_household() AND n.parent_id = s.id \
            WHERE s.depth < $2) \
         SELECT n.id, n.kind, n.space_id, n.parent_id, n.name, n.size, n.media_type, \
                n.modified_at, n.origin, n.blob_hash, n.mount_id, n.content_version, \
                n.version, s.trashed, s.rel, \
                n.origin = 'managed' AND (n.created_by IS NOT NULL OR n.content_version > 1) \
           FROM sub s JOIN m_files.nodes n ON n.id = s.id \
          WHERE n.id > $3 \
          ORDER BY n.id LIMIT $4",
    )
    .bind(folder)
    .bind(i64::try_from(crate::tree::MAX_DEPTH + 1).unwrap_or(i64::MAX))
    .bind(after)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    rows.into_iter()
        .map(
            |(
                id,
                kind,
                space,
                parent,
                name,
                size,
                media_type,
                modified_at,
                origin,
                blob_hash,
                mount,
                content_version,
                version,
                trashed,
                rel,
                by_account,
            )| {
                Ok(SubtreeRow {
                    id,
                    kind: Kind::parse(&kind)?,
                    space,
                    parent,
                    name,
                    size,
                    media_type,
                    modified_at,
                    origin,
                    blob_hash,
                    mount,
                    content_version,
                    version,
                    trashed,
                    rel,
                    by_account,
                })
            },
        )
        .collect()
}

/// The `files.subtree-sync` handler: batch after batch until the subtree is done.
async fn job(slot: Slot, ctx: JobCtx, mut request: SyncRequest) -> JobOutcome {
    let Some(module) = slot.get() else {
        return retry("not-ready");
    };
    let Some(scope) = ctx.scope() else {
        return JobOutcome::Permanent {
            code: error_code("not-household"),
        };
    };
    let mut cancelled = std::pin::pin!(ctx.cancelled());
    loop {
        tokio::select! {
            () = &mut cancelled => {
                return JobOutcome::Retry {
                    after: None,
                    code: ErrorCode::CANCELLED,
                };
            }
            step = step(module, &scope, &request, BATCH) => match step {
                Ok(None) => return JobOutcome::Done,
                Ok(Some(after)) => request.after = Some(after),
                Err(error) => {
                    tracing::warn!(?error, folder = %request.folder, "subtree sync failed");
                    return retry("subtree-sync-failed");
                }
            },
        }
    }
}

/// A failure worth another attempt.
fn retry(slug: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: error_code(slug),
    }
}

/// A fixed error code for `slug`; the constants above are valid.
fn error_code(slug: &'static str) -> ErrorCode {
    ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED)
}

//! Copy Files nodes. A managed file's copy shares its blob; the bytes of a file on a mounted
//! folder are read through the safe opener and stored before the transaction that uses them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use futures_util::TryStreamExt as _;
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::jobs::JobError;
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload};
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::{
    Components, Content, Ref, RefOr, Required, Response as ApiResponse,
};
use stube_sdk::scope::Actor;
use stube_sdk::{
    BlobHash, BlobMeta, ByteRange, ByteStream, ChangeKind, CoreProblem, FieldError, GlobalId,
    Grant, HouseholdTx, ModuleCtx, Principal, PrincipalKind, Problem, PutReceipt, RouteSpec,
    TxScope,
};
use uuid::Uuid;

use crate::items::NodeItem;
use crate::names::Name;
use crate::tree::{AuthzView, Chain, Kind, OnConflict, Resolved, lock_nodes};

/// A request to copy a node below a managed folder.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyRequest {
    /// The destination folder's global ID.
    pub parent: String,
    /// The copy's name; defaults to the source name.
    pub name: Option<String>,
    /// How to resolve a sibling name conflict.
    #[serde(default)]
    pub on_conflict: OnConflict,
}

struct CopyRow {
    id: Uuid,
    kind: String,
    parent: Option<Uuid>,
    name: String,
    origin: String,
    blob_hash: Option<Vec<u8>>,
    media_type: Option<String>,
    size: i64,
    written_by: Option<String>,
    depth: i32,
}

impl CopyRow {
    fn read(row: &sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row as _;

        Ok(Self {
            id: row.try_get("id")?,
            kind: row.try_get("kind")?,
            parent: row.try_get("parent_id")?,
            name: row.try_get("name")?,
            origin: row.try_get("origin")?,
            blob_hash: row.try_get("blob_hash")?,
            media_type: row.try_get("media_type")?,
            size: row.try_get("size")?,
            written_by: row.try_get("written_by")?,
            depth: row.try_get("depth")?,
        })
    }

    fn is_external(&self) -> bool {
        self.origin == "external"
    }

    /// Whether its bytes are on a mounted folder instead of in the blob store.
    fn is_mounted_file(&self) -> bool {
        self.is_external() && self.kind == Kind::File.segment()
    }

    /// The name its copy starts from. A disk may hold names that Files does not take.
    fn copy_name(&self) -> Result<Name, Problem> {
        Name::parse(&self.name, "/name").or_else(|invalid| {
            if !self.is_external() {
                return Err(invalid);
            }
            let name: String = self
                .name
                .chars()
                .map(|c| {
                    if matches!(c, '/' | '\\') || c.is_control() {
                        '_'
                    } else {
                        c
                    }
                })
                .collect();
            Name::parse(name.trim(), "/name").or_else(|_| Name::parse("_", "/name"))
        })
    }
}

/// The bytes of a mounted file, stored for its copy and not yet referenced.
pub(crate) struct Staged {
    meta: BlobMeta,
    receipt: PutReceipt,
}

impl Staged {
    pub(crate) const fn hash(&self) -> BlobHash {
        self.meta.hash
    }
}

/// What is copied: a row, with the bytes read from its disk when it is a mounted file.
#[derive(Clone, Copy)]
struct Source<'a> {
    row: &'a CopyRow,
    staged: Option<&'a Staged>,
}

impl<'a> Source<'a> {
    /// The blob and the size of its copy, and the right to that blob when it is a new one.
    fn content(self) -> Result<Stored<'a>, Problem> {
        if self.row.is_mounted_file() {
            let staged = self
                .staged
                .ok_or_else(|| Problem::internal(&MissingBytes))?;
            let size = i64::try_from(staged.meta.size).map_err(|e| Problem::internal(&e))?;
            return Ok((Some(staged.meta.hash), size, Some(&staged.receipt)));
        }
        let bytes = self.row.blob_hash.as_deref().map(<[u8; 32]>::try_from);
        let hash = bytes
            .transpose()
            .map_err(|error| Problem::internal(&error))?
            .map(BlobHash::from_bytes);
        Ok((hash, self.row.size, None))
    }
}

type Stored<'a> = (Option<BlobHash>, i64, Option<&'a PutReceipt>);

/// A row that was added for a copy, whose content is not attached yet.
struct Copied<'a> {
    id: Uuid,
    kind: Kind,
    source: Uuid,
    hash: Option<BlobHash>,
    /// The right to `hash` when it was read from a disk, and not shared with `source`.
    receipt: Option<&'a PutReceipt>,
    name: Name,
}

/// Who copies: a person in a request, or the job that goes on for them.
enum Copier<'a> {
    Person(&'a Principal),
    Job(&'a TxScope),
}

impl<'a> Copier<'a> {
    /// The job may only use the scoped writes, and a `WebDAV` request, which copies the
    /// batches itself, only the principal's.
    fn of(scope: &'a TxScope) -> Self {
        match scope.actor() {
            Actor::Principal(principal) => Self::Person(principal),
            _ => Self::Job(scope),
        }
    }
}

/// Why a background copy leaves out a mounted file.
#[derive(Clone, Copy)]
enum Skipped {
    Unreadable,
    NoRoom,
}

impl Skipped {
    fn of(problem: &Problem) -> Option<Self> {
        match problem.status() {
            StatusCode::NOT_FOUND | StatusCode::SERVICE_UNAVAILABLE => Some(Self::Unreadable),
            StatusCode::INSUFFICIENT_STORAGE | StatusCode::PAYLOAD_TOO_LARGE => Some(Self::NoRoom),
            _ => None,
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Unreadable => "unreadable",
            Self::NoRoom => "no-room",
        }
    }
}

impl<'row> sqlx::FromRow<'row, sqlx::postgres::PgRow> for CopyRow {
    fn from_row(row: &'row sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        Self::read(row)
    }
}

struct CopyBatchRow {
    source: CopyRow,
    destination_parent: Uuid,
}

impl<'row> sqlx::FromRow<'row, sqlx::postgres::PgRow> for CopyBatchRow {
    fn from_row(row: &'row sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row as _;

        Ok(Self {
            source: CopyRow::read(row)?,
            destination_parent: row.try_get("destination_parent")?,
        })
    }
}

pub(crate) struct CopyPlan {
    root_source: Uuid,
    destination_parent: Uuid,
    destination_space: Uuid,
    root_name: Name,
    rows: Vec<CopyRow>,
}

impl CopyPlan {
    pub(crate) fn is_file(&self) -> bool {
        self.rows
            .iter()
            .any(|row| row.id == self.root_source && row.kind == Kind::File.segment())
    }

    /// The mounted file to copy, when the source is one.
    fn mounted_file(&self) -> Option<&CopyRow> {
        self.rows.first().filter(|row| row.is_mounted_file())
    }

    /// Whether the job copies what is in the folder: it is large, or bytes must be read
    /// from a disk.
    fn in_background(&self) -> bool {
        self.rows.len() > COPY_BATCH
            || (self.mounted_file().is_none() && self.rows.iter().any(CopyRow::is_external))
    }
}

/// A resumable background copy. Durable source-to-target rows make each committed batch
/// safe to retry without copying caller-created nodes with matching names.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CopyPayload {
    /// The account that authorized the copy. Older payloads lack an accepted scope.
    pub requester: stube_sdk::AccountId,
    /// The live folder being copied.
    pub source: Uuid,
    /// The folder created by the request.
    pub target: Uuid,
}

impl JobPayload for CopyPayload {
    const KIND: &'static str = "files.copy-tree";
}

/// A large folder copy accepted for background work.
#[derive(Debug, Serialize)]
pub struct CopyAccepted {
    /// The destination folder, visible while its descendants are copied.
    pub folder: NodeItem,
    /// The job that fills the folder. It cannot be looked up; the folder shows the state.
    pub job: String,
}

enum CopyOutcome {
    Created(NodeItem),
    Accepted(CopyAccepted),
}

pub(crate) async fn prepare_dav_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    source: Uuid,
    parent: Uuid,
    name: &str,
) -> Result<CopyPlan, Problem> {
    let request = CopyRequest {
        parent: crate::tree::global_id(Kind::Folder, parent),
        name: Some(name.to_owned()),
        on_conflict: OnConflict::Fail,
    };
    let mut plan = prepare(ctx, tx, principal, source, parent, &request).await?;
    if plan.rows.len() > 500 {
        plan.rows = subtree_with_limit(tx, source, 10_001).await?;
        if plan.rows.len() > 10_000 {
            return Err(dav_copy_too_large());
        }
    }
    Ok(plan)
}

/// Reads the mounted file `source` for a copy into `parent`, after checking that the caller
/// may copy it there; `None` when `source` is something else.
pub(crate) async fn stage_dav(
    ctx: &ModuleCtx,
    mut tx: HouseholdTx,
    scope: &TxScope,
    principal: &Principal,
    source: Uuid,
    parent: Uuid,
) -> Result<Option<Staged>, Problem> {
    let row = subtree_with_limit(&mut tx, source, 1).await?.pop();
    let Some(row) = row.filter(CopyRow::is_mounted_file) else {
        return Ok(None);
    };
    allowed_chains(ctx, &mut tx, principal, source, parent).await?;
    tx.rollback().await?;
    stage(ctx, scope, &row).await.map(Some)
}

pub(crate) async fn check_dav_limit(tx: &mut HouseholdTx, source: Uuid) -> Result<(), Problem> {
    if subtree_with_limit(tx, source, 10_001).await?.len() > 10_000 {
        return Err(dav_copy_too_large());
    }
    Ok(())
}

fn dav_copy_too_large() -> Problem {
    Problem::module(
        "files",
        "copy-too-large",
        StatusCode::FORBIDDEN,
        "This folder is too large to copy over WebDAV",
    )
}

pub(crate) async fn copy_dav_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    plan: CopyPlan,
    staged: Option<&Staged>,
) -> Result<(Uuid, Option<CopyPayload>), Problem> {
    if !plan.in_background() {
        return Ok((copy_rows(ctx, tx, principal, plan, staged).await?, None));
    }
    let CopyPlan {
        root_source,
        destination_parent,
        destination_space,
        root_name,
        rows,
    } = plan;
    let Some(root) = rows.first() else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    let target = copy_node(
        ctx,
        tx,
        principal,
        destination_space,
        destination_parent,
        root,
        &root_name,
    )
    .await?;
    record_copy_node(tx, target, root_source, target).await?;
    accept_sources(ctx, tx, principal, root_source, target).await?;
    let requester = principal.account_id().ok_or_else(forbidden)?;
    let payload = CopyPayload {
        requester,
        source: root_source,
        target,
    };
    Ok((target, Some(payload)))
}

/// Copies a visible file or folder. What is not copied in the request, a job copies.
///
/// # Errors
///
/// `not-found` for a missing, invisible or trashed source or destination, `forbidden` when
/// the destination is view-only, `files:read-only` for a destination on a mounted folder,
/// `files:mount-unavailable` when a mounted file cannot be read, `files:name-conflict` for
/// a taken name, and validation for a bad request.
async fn copy(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    request: CopyRequest,
) -> Result<(StatusCode, CopyOutcome), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let parent = crate::nodes::node_id(&request.parent)?;
    let mut plan = prepare(ctx, &mut tx, principal, id, parent, &request).await?;
    let mut staged = None;
    if let Some(file) = plan.mounted_file() {
        tx.rollback().await?;
        staged = Some(stage(ctx, &scope, file).await?);
        tx = ctx.begin(&scope).await?;
        plan = prepare(ctx, &mut tx, principal, id, parent, &request).await?;
    }
    let result = if plan.in_background() {
        let CopyPlan {
            root_source,
            destination_parent,
            destination_space,
            root_name,
            rows,
        } = plan;
        let root_id = copy_node(
            ctx,
            &mut tx,
            principal,
            destination_space,
            destination_parent,
            &rows[0],
            &root_name,
        )
        .await?;
        let authz = ctx.authz()?;
        crate::nodes::allow(
            authz,
            &mut tx,
            principal,
            "edit",
            ObjectRef::new("files/folder", destination_parent),
        )
        .await?;
        crate::nodes::allow(
            authz,
            &mut tx,
            principal,
            "view",
            ObjectRef::new("files/folder", root_source),
        )
        .await?;
        record_copy_node(&mut tx, root_id, root_source, root_id).await?;
        accept_sources(ctx, &mut tx, principal, root_source, root_id).await?;
        let payload = CopyPayload {
            requester: principal.account_id().ok_or_else(forbidden)?,
            source: root_source,
            target: root_id,
        };
        let request = EnqueueRequest::typed(&payload)
            .map_err(|error| Problem::internal(&error))?
            .dedup_key(format!("copy:{root_id}"));
        let job = ctx
            .jobs()
            .map_err(|error| Problem::internal(&error))?
            .enqueue(&mut tx, request)
            .await
            .map_err(JobError::into_problem)?;
        let folder = crate::nodes::item_in(ctx, &mut tx, principal, root_id).await?;
        (
            StatusCode::ACCEPTED,
            CopyOutcome::Accepted(CopyAccepted {
                folder,
                job: job.to_string(),
            }),
        )
    } else {
        let root_id = copy_rows(ctx, &mut tx, principal, plan, staged.as_ref()).await?;
        let item = crate::nodes::item_in(ctx, &mut tx, principal, root_id).await?;
        (StatusCode::CREATED, CopyOutcome::Created(item))
    };
    tx.commit().await?;
    Ok(result)
}

async fn prepare(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    source_id: Uuid,
    parent: Uuid,
    request: &CopyRequest,
) -> Result<CopyPlan, Problem> {
    if request.on_conflict == OnConflict::Replace {
        return Err(Problem::validation([FieldError::new(
            "/on_conflict",
            "replace applies only to uploaded file content",
        )]));
    }
    let (source_chain, target_chain) =
        allowed_chains(ctx, tx, principal, source_id, parent).await?;
    if source_chain.node().kind == Kind::Folder
        && target_chain
            .nodes()
            .iter()
            .any(|ancestor| ancestor.id == source_id)
    {
        return Err(crate::tree::cycle());
    }
    let rows = subtree(tx, source_id).await?;
    if rows.is_empty() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let large = rows.len() > 500;
    // A share link reads no file of a mounted folder.
    if principal.kind() == PrincipalKind::Link && contains_external(tx, source_id).await? {
        return Err(crate::mounts::read_only());
    }
    let height = if large {
        usize::try_from(subtree_depth(tx, source_id).await?)
            .unwrap_or_default()
            .saturating_add(1)
    } else {
        rows.iter()
            .map(|row| usize::try_from(row.depth).unwrap_or_default() + 1)
            .max()
            .unwrap_or(1)
    };
    target_chain.check_room_below(height)?;
    let root_kind = Kind::parse(&rows[0].kind)?;
    let root_name = match request.name.as_deref() {
        Some(name) => Name::parse(name, "/name")?,
        None => rows[0].copy_name()?,
    };
    let Resolved::Free(root_name) = crate::tree::resolve_name(
        tx,
        parent,
        root_name,
        None,
        request.on_conflict,
        root_kind == Kind::File,
    )
    .await?
    else {
        return Err(Problem::internal(&UnexpectedReplace));
    };
    let destination_space: Uuid = sqlx::query_scalar(
        "SELECT space_id FROM m_files.nodes WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(parent)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(CopyPlan {
        root_source: source_id,
        destination_parent: parent,
        destination_space,
        root_name,
        rows,
    })
}

/// The source the caller may view and the folder it may change.
async fn allowed_chains(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    source: Uuid,
    parent: Uuid,
) -> Result<(Chain, Chain), Problem> {
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    let source = live_chain(tx, source, &view).await?;
    crate::nodes::allow(authz, tx, principal, "view", source.node().object()).await?;
    if source.node().parent.is_none() {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let target = live_chain(tx, parent, &view).await?;
    if target.node().kind != Kind::Folder {
        return Err(not_a_folder());
    }
    crate::nodes::allow(authz, tx, principal, "edit", target.node().object()).await?;
    if crate::mounts::external(tx, parent).await? {
        return Err(crate::mounts::read_only());
    }
    Ok((source, target))
}

/// Stores the bytes of the mounted file `source`. The caller must have checked that the
/// person may view it.
async fn stage(ctx: &ModuleCtx, scope: &TxScope, source: &CopyRow) -> Result<Staged, Problem> {
    let (_, body) = crate::external::open(ctx, scope, source.id)
        .await?
        .read(ByteRange::Full)
        .await?;
    let broke = Arc::new(AtomicBool::new(false));
    let noted = Arc::clone(&broke);
    let body = body.inspect_err(move |_| noted.store(true, Ordering::Relaxed));
    store(ctx, scope, Box::pin(body), source.media_type.as_deref())
        .await
        .map_err(|problem| {
            // The disk failed, not the blob store.
            if broke.load(Ordering::Relaxed) {
                crate::external::unavailable()
            } else {
                problem
            }
        })
}

async fn store(
    ctx: &ModuleCtx,
    scope: &TxScope,
    body: ByteStream,
    media_type: Option<&str>,
) -> Result<Staged, Problem> {
    let (meta, receipt) = ctx
        .blobs()
        .map_err(|error| Problem::internal(&error))?
        .put(scope, body, None, media_type)
        .await?;
    Ok(Staged { meta, receipt })
}

async fn live_chain(
    tx: &mut HouseholdTx,
    id: Uuid,
    view: &AuthzView<'_>,
) -> Result<Chain, Problem> {
    let chain = Chain::load(tx, id)
        .await?
        .filter(Chain::is_live)
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    if chain.visible(tx, view).await?.is_none() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    Ok(chain)
}

async fn copy_rows(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    plan: CopyPlan,
    staged: Option<&Staged>,
) -> Result<Uuid, Problem> {
    let CopyPlan {
        root_source,
        destination_parent,
        destination_space,
        root_name,
        rows,
    } = plan;
    let mut copies = BTreeMap::new();
    let mut inserted = Vec::with_capacity(rows.len());
    for row in &rows {
        let parent = match row.parent {
            Some(source_parent) if row.id != root_source => *copies
                .get(&source_parent)
                .ok_or_else(|| Problem::internal(&MissingCopiedParent))?,
            _ => destination_parent,
        };
        let name = if row.id == root_source {
            root_name.clone()
        } else {
            row.copy_name()?
        };
        let source = Source { row, staged };
        let copy = insert_copy(ctx, tx, principal, destination_space, parent, source, name).await?;
        copies.insert(row.id, copy.id);
        inserted.push(copy);
    }
    publish_copies(ctx, tx, &Copier::Person(principal), &inserted).await?;
    copies
        .get(&root_source)
        .copied()
        .ok_or_else(|| Problem::internal(&MissingCopiedRoot))
}

async fn copy_node(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    space: Uuid,
    parent: Uuid,
    source: &CopyRow,
    name: &Name,
) -> Result<Uuid, Problem> {
    let source = Source {
        row: source,
        staged: None,
    };
    let copy = insert_copy(ctx, tx, principal, space, parent, source, name.clone()).await?;
    let id = copy.id;
    publish_copies(ctx, tx, &Copier::Person(principal), &[copy]).await?;
    Ok(id)
}

/// Adds the copy of one row and its permission. [`publish_copies`] has to follow.
async fn insert_copy<'a>(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    space: Uuid,
    parent: Uuid,
    source: Source<'a>,
    name: Name,
) -> Result<Copied<'a>, Problem> {
    let (hash, size, receipt) = source.content()?;
    let source = source.row;
    let kind = Kind::parse(&source.kind)?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
         name_key, origin, blob_hash, media_type, size, created_by, modified_by, written_by) \
         VALUES (core.current_household(), $1, $2, $3, $4, $5, $6, 'managed', $7, $8, \
         $9, $10, $10, $11)",
    )
    .bind(id)
    .bind(kind.segment())
    .bind(space)
    .bind(parent)
    .bind(name.as_str())
    .bind(name.key())
    .bind(hash.map(|blob| blob.as_bytes().to_vec()))
    .bind(&source.media_type)
    .bind(size)
    .bind(principal.account_id().map(|account| account.uuid()))
    .bind(&source.written_by)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    ctx.authz()?
        .write(
            tx,
            principal,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::new(kind.type_name(), id),
                "parent",
                SubjectRef::new("files/folder", parent),
            ))],
            &[],
        )
        .await?;
    Ok(Copied {
        id,
        kind,
        source: source.id,
        hash,
        receipt,
        name,
    })
}

/// Attaches the contents of `copies` and publishes them.
///
/// This comes after every permission of the transaction, and takes all contents at once, as
/// the lock order in [`crate::tree`] asks for.
async fn publish_copies(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    author: &Copier<'_>,
    copies: &[Copied<'_>],
) -> Result<(), Problem> {
    let contents: Vec<BlobHash> = copies.iter().filter_map(|copy| copy.hash).collect();
    let blobs = ctx.blobs().map_err(|error| Problem::internal(&error))?;
    blobs.lock(tx, &contents).await?;
    for copy in copies {
        let Some(hash) = &copy.hash else { continue };
        let global = |id| {
            GlobalId::from_parts("files", "file", id).map_err(|error| Problem::internal(&error))
        };
        let (source, owner) = (global(copy.source)?, global(copy.id)?);
        let name = Some(copy.name.as_str());
        match author {
            Copier::Person(principal) => {
                let grant = copy.receipt.map_or(Grant::Via(&source), Grant::Receipt);
                blobs
                    .reference(tx, principal, hash, &owner, grant, name)
                    .await?;
            }
            Copier::Job(scope) => match copy.receipt {
                Some(receipt) => {
                    blobs
                        .reference_scoped(tx, scope, hash, &owner, receipt, name)
                        .await?;
                }
                None => {
                    blobs
                        .reference_from_scoped(tx, scope, hash, &source, &owner, name)
                        .await?;
                }
            },
        }
    }
    let principal = match author {
        Copier::Person(principal) => Some(*principal),
        Copier::Job(_) => None,
    };
    for copy in copies {
        crate::events::node(
            ctx,
            tx,
            principal,
            crate::events::verb(copy.kind, crate::events::Verb::Created),
            ChangeKind::Created,
            copy.id,
            &[],
        )
        .await?;
    }
    Ok(())
}

async fn subtree(tx: &mut HouseholdTx, id: Uuid) -> Result<Vec<CopyRow>, Problem> {
    subtree_with_limit(tx, id, 501).await
}

async fn subtree_with_limit(
    tx: &mut HouseholdTx,
    id: Uuid,
    limit: i64,
) -> Result<Vec<CopyRow>, Problem> {
    sqlx::query_as(
        "WITH RECURSIVE tree AS ( \
           SELECT id, kind, parent_id, name, origin, blob_hash, media_type, size, written_by, 0 AS depth, \
                  ARRAY[id] AS path FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = $1 AND trashed_at IS NULL \
           UNION ALL \
           SELECT child.id, child.kind, child.parent_id, child.name, child.origin, \
                  child.blob_hash, child.media_type, child.size, child.written_by, tree.depth + 1, \
                  array_append(tree.path, child.id) FROM tree \
             JOIN m_files.nodes child ON child.household_id = core.current_household() \
               AND child.parent_id = tree.id AND child.trashed_at IS NULL \
            WHERE tree.kind = 'folder' AND tree.depth < 32) \
         SELECT id, kind, parent_id, name, origin, blob_hash, media_type, size, written_by, depth \
           FROM tree ORDER BY path LIMIT $2",
    )
    .bind(id)
    .bind(limit)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

async fn contains_external(tx: &mut HouseholdTx, id: Uuid) -> Result<bool, Problem> {
    sqlx::query_scalar(
        "WITH RECURSIVE tree AS ( \
           SELECT id, kind, origin, 0 AS depth FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = $1 AND trashed_at IS NULL \
           UNION ALL \
           SELECT child.id, child.kind, child.origin, tree.depth + 1 FROM tree \
             JOIN m_files.nodes child ON child.household_id = core.current_household() \
               AND child.parent_id = tree.id AND child.trashed_at IS NULL \
            WHERE tree.kind = 'folder' AND tree.depth < 32) \
         SELECT COALESCE(bool_or(origin = 'external'), false) FROM tree",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

async fn subtree_depth(tx: &mut HouseholdTx, id: Uuid) -> Result<i32, Problem> {
    sqlx::query_scalar(
        "WITH RECURSIVE tree AS ( \
           SELECT id, kind, 0 AS depth FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = $1 AND trashed_at IS NULL \
           UNION ALL \
           SELECT child.id, child.kind, tree.depth + 1 FROM tree \
             JOIN m_files.nodes child ON child.household_id = core.current_household() \
               AND child.parent_id = tree.id AND child.trashed_at IS NULL \
            WHERE tree.kind = 'folder' AND tree.depth < 32) \
         SELECT COALESCE(max(depth), 0)::int FROM tree",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

fn forbidden() -> Problem {
    Problem::core(CoreProblem::Forbidden)
}

async fn accept_sources(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    source: Uuid,
    target: Uuid,
) -> Result<(), Problem> {
    sqlx::query(
        "WITH RECURSIVE tree AS ( \
           SELECT id, 0 AS depth FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = $1 AND trashed_at IS NULL \
           UNION ALL \
           SELECT n.id, tree.depth + 1 FROM tree JOIN m_files.nodes n \
             ON n.household_id = core.current_household() AND n.parent_id = tree.id \
            WHERE n.trashed_at IS NULL AND tree.depth < 32) \
         INSERT INTO m_files.copy_nodes (household_id, target_root, source_id) \
         SELECT core.current_household(), $2, id FROM tree WHERE id <> $1",
    )
    .bind(source)
    .bind(target)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;

    let mut after = Uuid::nil();
    loop {
        let page: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT n.id, n.kind FROM m_files.copy_nodes p JOIN m_files.nodes n \
               ON (n.household_id, n.id) = (p.household_id, p.source_id) \
              WHERE p.household_id = core.current_household() AND p.target_root = $1 \
                AND p.target_id IS NULL AND p.source_id > $2 ORDER BY p.source_id LIMIT 500",
        )
        .bind(target)
        .bind(after)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        let Some((last, _)) = page.last() else {
            return Ok(());
        };
        after = *last;
        let mut objects = Vec::with_capacity(page.len());
        for (id, kind) in page {
            objects.push(ObjectRef::new(Kind::parse(&kind)?.type_name(), id));
        }
        let allowed = ctx
            .authz()?
            .check_batch(tx, principal, "view", &objects)
            .await?;
        if allowed.len() != objects.len() || allowed.contains(&false) {
            return Err(forbidden());
        }
    }
}

const COPY_BATCH: usize = 500;
static COPY_CONTEXT: OnceLock<ModuleCtx> = OnceLock::new();

/// Installs the module context used by background copy handlers.
pub fn install(ctx: &ModuleCtx) {
    let _ = COPY_CONTEXT.set(ctx.clone());
}

/// The `files.copy-tree` background job.
#[must_use]
pub fn job_kind() -> JobKind {
    JobKind::typed(copy_job).lease(Duration::from_secs(300))
}

/// Bytes read from a disk before a batch commits, so that a stopped copy repeats little.
const STAGE_BYTES: u64 = 1 << 30;

/// What reading the mounted files of a batch gave, by source.
type StagedBatch = BTreeMap<Uuid, Result<Staged, Skipped>>;

/// Copies one committed batch of a folder tree. Durable source-to-target rows let the same
/// payload resume after a worker crash. Files on a mounted folder are read before the
/// transaction that writes their copies. The last batch lists what could not be copied.
///
/// # Errors
///
/// `forbidden` when the requester has lost access, or `internal` on a service failure.
pub async fn step(
    ctx: &ModuleCtx,
    scope: &TxScope,
    request: &CopyPayload,
) -> Result<bool, Problem> {
    Box::pin(step_within(ctx, scope, request, STAGE_BYTES)).await
}

/// [`step`], which stops reading from a disk once it has read `stage_bytes`.
///
/// # Errors
///
/// As [`step`].
pub async fn step_within(
    ctx: &ModuleCtx,
    scope: &TxScope,
    request: &CopyPayload,
    stage_bytes: u64,
) -> Result<bool, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let mut space = lock_target(&mut tx, request).await?;
    let mut rows = copy_batch(&mut tx, request).await?;
    let mut staged = StagedBatch::new();
    if rows.iter().any(|row| row.source.is_mounted_file()) {
        // Nothing is read for someone who may not see it any more.
        authorize_batch(ctx, &mut tx, request, &rows).await?;
        tx.rollback().await?;
        staged = stage_batch(ctx, scope, &rows, stage_bytes).await?;
        tx = ctx.begin(scope).await?;
        space = lock_target(&mut tx, request).await?;
        rows = copy_batch(&mut tx, request).await?;
        rows.retain(|row| !row.source.is_mounted_file() || staged.contains_key(&row.source.id));
    } else if rows.is_empty() {
        let left_out = left_out(&mut tx, request).await?;
        tx.rollback().await?;
        if !left_out.is_empty() {
            list_left_out(ctx, scope, request, left_out).await?;
        }
        return Ok(true);
    }
    let parents: BTreeSet<_> = rows.iter().map(|row| row.destination_parent).collect();
    lock_nodes(&mut tx, &Vec::from_iter(parents)).await?;
    let author = Copier::of(scope);
    let mut copies = Vec::with_capacity(rows.len());
    for batch_row in &rows {
        let source = &batch_row.source;
        let bytes = match staged.get(&source.id) {
            Some(Ok(bytes)) => Some(bytes),
            Some(Err(why)) => {
                skip(&mut tx, request, source.id, *why).await?;
                continue;
            }
            None => None,
        };
        let parent = batch_row.destination_parent;
        let mut name = source.copy_name()?;
        if source.is_external() {
            // Names on a disk may differ only in case, or have become equal above.
            name = free_name(&mut tx, parent, name, Kind::parse(&source.kind)?).await?;
        }
        let from = Source {
            row: source,
            staged: bytes,
        };
        let copy = insert_in_batch(ctx, &mut tx, &author, space, parent, from, name).await?;
        sqlx::query(
            "UPDATE m_files.copy_nodes SET target_id = $3 WHERE household_id = core.current_household() \
             AND target_root = $1 AND source_id = $2 AND target_id IS NULL",
        )
        .bind(request.target)
        .bind(source.id)
        .bind(copy.id)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        copies.push(copy);
    }
    publish_copies(ctx, &mut tx, &author, &copies).await?;
    // The parent tuple writes above serialize this transaction with ACL updates.
    // Check while holding that lock so a denial rolls back the entire batch.
    authorize_batch(ctx, &mut tx, request, &rows).await?;
    tx.commit().await?;
    Ok(false)
}

/// Locks the copy that `request` fills, and returns its space.
async fn lock_target(tx: &mut HouseholdTx, request: &CopyPayload) -> Result<Uuid, Problem> {
    sqlx::query_scalar(
        "SELECT n.space_id FROM m_files.copy_nodes root JOIN m_files.nodes n \
           ON (n.household_id, n.id) = (root.household_id, root.target_id) \
          WHERE root.household_id = core.current_household() AND root.target_root = $1 \
            AND root.target_id = $1 AND root.source_id = $2 AND n.created_by = $3 FOR UPDATE OF root",
    )
    .bind(request.target)
    .bind(request.source)
    .bind(request.requester.uuid())
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?
    .ok_or_else(forbidden)
}

/// Reads the mounted files among `rows`, in their order, until `limit` bytes are read.
async fn stage_batch(
    ctx: &ModuleCtx,
    scope: &TxScope,
    rows: &[CopyBatchRow],
    limit: u64,
) -> Result<StagedBatch, Problem> {
    let mut staged = StagedBatch::new();
    let mut bytes = 0;
    for row in rows.iter().map(|row| &row.source) {
        if !row.is_mounted_file() {
            continue;
        }
        let read = match stage(ctx, scope, row).await {
            Ok(read) => Ok(read),
            Err(problem) => Err(Skipped::of(&problem).ok_or(problem)?),
        };
        if let Ok(read) = &read {
            bytes += read.meta.size;
        }
        staged.insert(row.id, read);
        if bytes >= limit {
            break;
        }
    }
    Ok(staged)
}

async fn free_name(
    tx: &mut HouseholdTx,
    parent: Uuid,
    name: Name,
    kind: Kind,
) -> Result<Name, Problem> {
    let resolved = crate::tree::resolve_name(
        tx,
        parent,
        name,
        None,
        OnConflict::Rename,
        kind == Kind::File,
    )
    .await?;
    match resolved {
        Resolved::Free(name) => Ok(name),
        Resolved::Replace(_) => Err(Problem::internal(&UnexpectedReplace)),
    }
}

/// Adds the copy of one row with the writes `author` may use. [`publish_copies`] has to
/// follow.
async fn insert_in_batch<'a>(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    author: &Copier<'_>,
    space: Uuid,
    parent: Uuid,
    source: Source<'a>,
    name: Name,
) -> Result<Copied<'a>, Problem> {
    match author {
        Copier::Person(principal) => {
            insert_copy(ctx, tx, principal, space, parent, source, name).await
        }
        Copier::Job(scope) => insert_copy_scoped(ctx, tx, scope, space, parent, source, name).await,
    }
}

async fn skip(
    tx: &mut HouseholdTx,
    request: &CopyPayload,
    source: Uuid,
    why: Skipped,
) -> Result<(), Problem> {
    sqlx::query(
        "UPDATE m_files.copy_nodes SET skipped = $3 WHERE household_id = core.current_household() \
         AND target_root = $1 AND source_id = $2 AND target_id IS NULL",
    )
    .bind(request.target)
    .bind(source)
    .bind(why.as_str())
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(())
}

/// The path of each file the copy left out, from its top folder, and why.
async fn left_out(
    tx: &mut HouseholdTx,
    request: &CopyPayload,
) -> Result<Vec<(String, String)>, Problem> {
    sqlx::query_as(
        "WITH RECURSIVE up AS ( \
           SELECT n.id AS file, c.skipped, n.parent_id, n.name AS path, 0 AS depth \
             FROM m_files.copy_nodes c JOIN m_files.nodes n \
               ON (n.household_id, n.id) = (c.household_id, c.source_id) \
            WHERE c.household_id = core.current_household() AND c.target_root = $1 \
              AND c.skipped IS NOT NULL \
           UNION ALL \
           SELECT up.file, up.skipped, n.parent_id, n.name || '/' || up.path, up.depth + 1 \
             FROM up JOIN m_files.nodes n \
               ON n.household_id = core.current_household() AND n.id = up.parent_id \
            WHERE up.parent_id <> $2 AND up.depth < 32) \
         SELECT path, skipped FROM up WHERE parent_id = $2 ORDER BY path",
    )
    .bind(request.target)
    .bind(request.source)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))
}

/// Removes the notes about the files `request` left out, and answers how many there were.
async fn forget_left_out(tx: &mut HouseholdTx, request: &CopyPayload) -> Result<u64, Problem> {
    let forgotten = sqlx::query(
        "DELETE FROM m_files.copy_nodes WHERE household_id = core.current_household() \
         AND target_root = $1 AND skipped IS NOT NULL",
    )
    .bind(request.target)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(forgotten.rows_affected())
}

/// Puts a text file into the finished copy that names what it left out. Without room for it,
/// a job finishes the copy without the list, and a person who waits gets the problem.
async fn list_left_out(
    ctx: &ModuleCtx,
    scope: &TxScope,
    request: &CopyPayload,
    left_out: Vec<(String, String)>,
) -> Result<(), Problem> {
    let mut text = String::new();
    for (path, why) in left_out {
        // A name on a disk may hold a line break.
        text.extend(path.chars().map(|c| if c.is_control() { '_' } else { c }));
        text.push_str(if why == Skipped::NoRoom.as_str() {
            ": not enough space\n"
        } else {
            ": could not be read\n"
        });
    }
    let list = CopyRow {
        // Its bytes come from no other file, but every source has an ID.
        id: Uuid::now_v7(),
        kind: Kind::File.segment().to_owned(),
        parent: None,
        name: "_stube-skipped.txt".to_owned(),
        origin: "external".to_owned(),
        blob_hash: None,
        media_type: Some("text/plain".to_owned()),
        size: 0,
        written_by: None,
        depth: 0,
    };
    let body = Box::pin(futures_util::stream::iter([Ok(text.into())]));
    let stored = store(ctx, scope, body, list.media_type.as_deref()).await;
    let mut tx = ctx.begin(scope).await?;
    let space = lock_target(&mut tx, request).await?;
    let author = Copier::of(scope);
    let bytes = match stored {
        Ok(bytes) => bytes,
        Err(problem) if matches!(Skipped::of(&problem), Some(Skipped::NoRoom)) => {
            let files = forget_left_out(&mut tx, request).await?;
            tx.commit().await?;
            tracing::warn!(target_folder = %request.target, files, "no room to list what a copy left out");
            return match author {
                Copier::Job(_) => Ok(()),
                Copier::Person(_) => Err(problem),
            };
        }
        Err(problem) => return Err(problem),
    };
    if forget_left_out(&mut tx, request).await? == 0 {
        // Another run of the job wrote the list.
        return Ok(());
    }
    lock_nodes(&mut tx, &[request.target]).await?;
    let name = free_name(&mut tx, request.target, list.copy_name()?, Kind::File).await?;
    let source = Source {
        row: &list,
        staged: Some(&bytes),
    };
    let copy = insert_in_batch(ctx, &mut tx, &author, space, request.target, source, name).await?;
    publish_copies(ctx, &mut tx, &author, &[copy]).await?;
    authorize_batch(ctx, &mut tx, request, &[]).await?;
    tx.commit().await
}

async fn authorize_batch(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    request: &CopyPayload,
    rows: &[CopyBatchRow],
) -> Result<(), Problem> {
    let authz = ctx.authz()?;
    let account = SubjectRef::new("core/account", request.requester.uuid());
    let household = ObjectRef::new("core/household", tx.household().uuid());
    if !authz
        .list_subjects(tx, &household, "view")
        .await?
        .contains(&account)
    {
        return Err(forbidden());
    }
    let source = Chain::load(tx, request.source)
        .await?
        .filter(Chain::is_live)
        .ok_or_else(forbidden)?;
    let mut views = vec![source.node().object()];
    for row in rows {
        views.push(ObjectRef::new(
            Kind::parse(&row.source.kind)?.type_name(),
            row.source.id,
        ));
    }
    for object in views {
        if !authz
            .list_subjects(tx, &object, "view")
            .await?
            .contains(&account)
        {
            return Err(forbidden());
        }
    }
    let mut parents: BTreeSet<_> = rows.iter().map(|row| row.destination_parent).collect();
    parents.insert(request.target);
    for id in parents {
        let chain = Chain::load(tx, id)
            .await?
            .filter(Chain::is_live)
            .ok_or_else(forbidden)?;
        if !chain
            .nodes()
            .iter()
            .any(|ancestor| ancestor.id == request.target)
            || !authz
                .list_subjects(tx, &chain.node().object(), "edit")
                .await?
                .contains(&account)
        {
            return Err(forbidden());
        }
    }
    Ok(())
}

async fn copy_batch(
    tx: &mut HouseholdTx,
    request: &CopyPayload,
) -> Result<Vec<CopyBatchRow>, Problem> {
    sqlx::query_as::<_, CopyBatchRow>(
        "WITH RECURSIVE source_tree AS ( \
           SELECT id, kind, parent_id, name, origin, blob_hash, media_type, size, written_by, \
                  0 AS depth FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = $1 AND trashed_at IS NULL \
           UNION ALL \
           SELECT child.id, child.kind, child.parent_id, child.name, child.origin, \
                  child.blob_hash, child.media_type, child.size, child.written_by, source_tree.depth + 1 \
             FROM source_tree JOIN m_files.nodes child \
               ON child.household_id = core.current_household() AND child.parent_id = source_tree.id \
              AND child.trashed_at IS NULL \
             JOIN m_files.copy_nodes accepted ON accepted.household_id = child.household_id \
              AND accepted.target_root = $2 AND accepted.source_id = child.id \
              AND accepted.skipped IS NULL \
            WHERE source_tree.kind = 'folder' AND source_tree.depth < 32) \
         SELECT source_tree.id, source_tree.kind, source_tree.parent_id, source_tree.name, \
                source_tree.origin, source_tree.blob_hash, source_tree.media_type, \
                source_tree.size, source_tree.written_by, source_tree.depth, \
                parent_copy.target_id AS destination_parent \
           FROM source_tree \
           JOIN m_files.copy_nodes parent_copy \
             ON parent_copy.household_id = core.current_household() \
            AND parent_copy.target_root = $2 AND parent_copy.source_id = source_tree.parent_id \
            AND parent_copy.target_id IS NOT NULL \
          WHERE source_tree.id <> $1 AND NOT EXISTS ( \
              SELECT 1 FROM m_files.copy_nodes mapped \
               WHERE mapped.household_id = core.current_household() \
                 AND mapped.target_root = $2 AND mapped.source_id = source_tree.id \
                 AND mapped.target_id IS NOT NULL) \
          ORDER BY source_tree.depth, source_tree.name, source_tree.id LIMIT $3",
    )
    .bind(request.source)
    .bind(request.target)
    .bind(i64::try_from(COPY_BATCH).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

async fn record_copy_node(
    tx: &mut HouseholdTx,
    target_root: Uuid,
    source: Uuid,
    target: Uuid,
) -> Result<(), Problem> {
    sqlx::query(
        "INSERT INTO m_files.copy_nodes (household_id, target_root, source_id, target_id) \
         VALUES (core.current_household(), $1, $2, $3)",
    )
    .bind(target_root)
    .bind(source)
    .bind(target)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// Like [`insert_copy`], for the job.
async fn insert_copy_scoped<'a>(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    space: Uuid,
    parent: Uuid,
    source: Source<'a>,
    name: Name,
) -> Result<Copied<'a>, Problem> {
    let (hash, size, receipt) = source.content()?;
    let source = source.row;
    let kind = Kind::parse(&source.kind)?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
         name_key, origin, blob_hash, media_type, size, written_by) \
         VALUES (core.current_household(), $1, $2, $3, $4, $5, $6, 'managed', $7, $8, $9, $10)",
    )
    .bind(id)
    .bind(kind.segment())
    .bind(space)
    .bind(parent)
    .bind(name.as_str())
    .bind(name.key())
    .bind(hash.map(|blob| blob.as_bytes().to_vec()))
    .bind(&source.media_type)
    .bind(size)
    .bind(&source.written_by)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let object = ObjectRef::new(kind.type_name(), id);
    let tuple = TupleWrite::permanent(TupleKey::new(
        object,
        "parent",
        SubjectRef::new("files/folder", parent),
    ));
    ctx.authz()?.write_scoped(tx, scope, &[tuple], &[]).await?;
    Ok(Copied {
        id,
        kind,
        source: source.id,
        hash,
        receipt,
        name,
    })
}

async fn copy_job(ctx: JobCtx, request: CopyPayload) -> JobOutcome {
    let Some(scope) = ctx.scope() else {
        return JobOutcome::Permanent {
            code: ErrorCode::PAYLOAD_INVALID,
        };
    };
    let Some(module) = COPY_CONTEXT.get() else {
        return copy_retry("not-ready");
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
            result = step(module, &scope, &request) => match result {
                Ok(true) => return JobOutcome::Done,
                Ok(false) => {}
                Err(error) if error.status() == StatusCode::FORBIDDEN => {
                    return JobOutcome::Permanent { code: ErrorCode::new("copy-access-revoked").unwrap_or(ErrorCode::PAYLOAD_INVALID) };
                }
                Err(error) => {
                    tracing::warn!(?error, job = %ctx.job_id(), "copy-tree batch failed");
                    return copy_retry("copy-tree-failed");
                }
            }
        }
    }
}

fn copy_retry(slug: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED),
    }
}

async fn copy_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, Problem> {
    let request: CopyRequest = serde_json::from_slice(&body)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    let (status, outcome) = copy(&ctx, &principal, id, request).await?;
    let body = match outcome {
        CopyOutcome::Created(item) => {
            Json(serde_json::to_value(item).map_err(|error| Problem::internal(&error))?)
        }
        CopyOutcome::Accepted(accepted) => {
            Json(serde_json::to_value(accepted).map_err(|error| Problem::internal(&error))?)
        }
    };
    Ok((status, body).into_response())
}

#[must_use]
/// Routes managed node copy mutations.
pub fn routes() -> Vec<RouteSpec> {
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            "/nodes/{id}/copy",
            post(copy_route),
            copy_operation(),
        )
        .with_components(copy_components()),
    ]
}

fn copy_operation() -> stube_sdk::openapi::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("copyNode"))
        .tag("files")
        .request_body(Some(
            RequestBody::builder()
                .description(Some(
                    "The destination folder, optional name and conflict policy",
                ))
                .required(Some(Required::True))
                .content(
                    "application/json",
                    Content::new(Some(RefOr::Ref(Ref::from_schema_name("FilesCopyRequest")))),
                )
                .build(),
        ))
        .response(
            "201",
            ApiResponse::builder()
                .description("The copied node")
                .content(
                    "application/json",
                    Content::new(Some(RefOr::Ref(Ref::from_schema_name("FilesNode")))),
                )
                .build(),
        )
        .response(
            "202",
            ApiResponse::builder()
                .description("The folder copy is running as a job")
                .content(
                    "application/json",
                    Content::new(Some(RefOr::Ref(Ref::from_schema_name("FilesCopyAccepted")))),
                )
                .build(),
        )
        .build()
}

fn copy_components() -> Components {
    let value = serde_json::json!({
        "schemas": {
            "FilesCopyRequest": {
                "type": "object",
                "additionalProperties": false,
                "required": ["parent"],
                "properties": {
                    "parent": { "type": "string" },
                    "name": { "type": "string" },
                    "on_conflict": { "$ref": "#/components/schemas/FilesCopyConflict" }
                }
            },
            "FilesCopyConflict": {
                "type": "string",
                "enum": ["fail", "rename"]
            },
            "FilesCopyAccepted": {
                "type": "object",
                "additionalProperties": false,
                "required": ["folder", "job"],
                "properties": {
                    "folder": { "$ref": "#/components/schemas/FilesNode" },
                    "job": {
                        "type": "string",
                        "description": "The job that fills the folder. It cannot be looked up; the folder shows the state."
                    }
                }
            }
        }
    });
    serde_json::from_value(value).unwrap_or_default()
}

fn not_a_folder() -> Problem {
    Problem::module(
        "files",
        "not-a-folder",
        StatusCode::CONFLICT,
        "This item is not a folder",
    )
}

#[derive(Debug, thiserror::Error)]
#[error("replace outcome is not valid for a copy")]
struct UnexpectedReplace;

#[derive(Debug, thiserror::Error)]
#[error("copied parent was not copied before its child")]
struct MissingCopiedParent;

#[derive(Debug, thiserror::Error)]
#[error("copy root was not produced")]
struct MissingCopiedRoot;

#[derive(Debug, thiserror::Error)]
#[error("a mounted file is copied without its bytes")]
struct MissingBytes;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_operation_documents_request_and_response() {
        let operation = copy_operation();
        assert!(operation.request_body.is_some());
        assert!(operation.responses.responses.contains_key("201"));
        assert!(copy_components().schemas.contains_key("FilesCopyRequest"));
    }
}

//! Creating and replacing a file's content (files tasks 8.1 to 8.3, design D7): a managed
//! file from a completed upload, the in-place replace, and the server-side write that MCP
//! and `WebDAV` stream into.
//!
//! Blob storage has no metadata lookup, only [`Blobs::read`](stube_sdk::Blobs::read), so a
//! file created from an upload gets its size and media type from a read once the
//! reference has committed: the row is written with size zero and completed in a second
//! transaction within the same request. An SDK `Blobs::meta` would make it one write.

mod budget;
mod guarded;
mod submissions;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{post, put};
use axum::{Extension, Json};
use http::{Method, StatusCode};
use serde::Deserialize;
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::ToSchema;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    BlobHash, BlobMeta, ByteRange, ByteStream, ChangeKind, CoreProblem, ETag, FieldError, GlobalId,
    Grant, HouseholdTx, IdError, IfMatch, IfNoneMatch, IfNoneMatchFailed, ModuleCtx, Principal,
    Problem, PutReceipt, RouteMeta, RouteSpec, TxScope, UPLOAD_SCOPE,
};
use uuid::Uuid;

use crate::describe::{answer, body, exchanged};
use crate::events::{self, Verb};
use crate::items::NodeItem;
use crate::names::Name;
use crate::scan::problem_response;
use crate::tree::{Chain, Kind, OnConflict, Resolved, global_id, resolve_name};

/// The fallback media type of a file whose name and upload say nothing.
const OCTET_STREAM: &str = "application/octet-stream";

/// The body of `POST /files`: a file from a completed upload.
#[derive(Debug, Deserialize, ToSchema)]
#[schema(as = FilesNewFile)]
#[serde(deny_unknown_fields)]
pub struct NewFile {
    /// Require a fresh creation in the caller's private Home.
    #[serde(default)]
    pub private_home_only: bool,
    /// The parent folder's global ID.
    pub parent: String,
    /// The new file's name.
    pub name: String,
    /// The BLAKE3 hash of the uploaded blob.
    pub blob: String,
    /// The media type; the upload's, the name's guess and `octet-stream` fill in.
    pub media_type: Option<String>,
    /// What to do when a live sibling holds the name.
    #[serde(default)]
    pub on_conflict: OnConflict,
    /// Write nothing when the folder has a file of that name with these bytes that the caller may
    /// view. The answer is `200` with that file, also for a hash the caller uploaded nothing of.
    #[serde(default)]
    pub skip_same: bool,
    /// When the file was last modified on the client.
    #[serde(default, with = "stube_sdk::time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub modified_at: Option<OffsetDateTime>,
}

/// The body of `PUT /files/{id}/content`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplaceContent {
    /// The BLAKE3 hash of the uploaded blob that replaces the content.
    pub blob: String,
    /// The media type; the upload's, the file's name and `octet-stream` fill in.
    pub media_type: Option<String>,
    /// When the file was last modified on the client.
    #[serde(default, with = "stube_sdk::time::serde::rfc3339::option")]
    pub modified_at: Option<OffsetDateTime>,
}

/// `POST /files`: creates a managed file that references an uploaded blob.
///
/// # Errors
///
/// `not-found` for an invisible parent or a blob the caller holds no claim on,
/// `forbidden` without `edit` on the parent, `409 files:not-a-folder`, `409 files:too-deep`,
/// `409 files:name-conflict` and `validation` for a malformed body or hash.
pub async fn create(
    ctx: &ModuleCtx,
    principal: &Principal,
    request: NewFile,
) -> Result<(StatusCode, NodeItem), Problem> {
    create_with_ticket(ctx, principal, request, None).await
}

async fn create_with_ticket(
    ctx: &ModuleCtx,
    principal: &Principal,
    request: NewFile,
    ticket: Option<&stube_sdk::IdempotencyCompletion>,
) -> Result<(StatusCode, NodeItem), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let hash = blob_hash(&request.blob)?;
    let parent = crate::nodes::creation_parent(&request.parent, request.private_home_only)?;
    let name = Name::parse(&request.name, "/name")?;

    let mut tx = ctx.begin(&scope).await?;
    let before = look(ctx, &mut tx, principal, &request, parent, &name, &hash).await?;
    if let Some((existing, version)) = before.unsettled {
        tx.rollback().await?;
        let item = settle(
            ctx,
            &scope,
            principal,
            existing,
            &hash,
            version,
            request.media_type.as_deref(),
            Verb::Created,
        )
        .await?;
        return Ok((StatusCode::OK, item));
    }
    if let Some(item) = before.same {
        tx.rollback().await?;
        return Ok((StatusCode::OK, item));
    }
    let (status, id, verb) =
        match resolve_name(&mut tx, parent, name, None, request.on_conflict, true).await? {
            Resolved::Free(name) => {
                crate::dav::locks::check_rest_lock(&mut tx, principal, parent).await?;
                let id = insert_file(
                    ctx,
                    &mut tx,
                    principal,
                    parent,
                    &name,
                    &hash,
                    request.modified_at,
                )
                .await?;
                let hint = hint(&mut tx, &before.chain, name.as_str()).await?;
                attach(
                    ctx,
                    &mut tx,
                    principal,
                    id,
                    &hash,
                    Grant::Claim,
                    &hint,
                    request.modified_at,
                    None,
                )
                .await?;
                remember_media_type(&mut tx, id, request.media_type.as_deref()).await?;
                (StatusCode::CREATED, id, Verb::Created)
            }
            Resolved::Replace(existing) => {
                let file = writable_file(ctx, &mut tx, principal, existing).await?;
                crate::dav::locks::check_rest_lock(&mut tx, principal, existing).await?;
                if file.origin != "managed" {
                    return Err(read_only());
                }
                attach(
                    ctx,
                    &mut tx,
                    principal,
                    existing,
                    &hash,
                    Grant::Claim,
                    &file.hint,
                    request.modified_at,
                    file.previous
                        .as_ref()
                        .map(|hash| (hash, request.media_type.as_deref())),
                )
                .await?;
                (StatusCode::OK, existing, Verb::Updated)
            }
        };
    let version = content_version(&mut tx, id).await?;
    if request.private_home_only {
        let marker = PrivateFile::record(&mut tx, id, version, ticket).await?;
        tx.commit().await?;
        return Ok((status, marker.finish(ctx, principal, &request).await?));
    }
    tx.commit().await?;
    let item = settle(
        ctx,
        &scope,
        principal,
        id,
        &hash,
        version,
        request.media_type.as_deref(),
        verb,
    )
    .await?;
    Ok((status, item))
}

/// `skip_same`, which a private Home import must not ask for.
pub(crate) fn skips(skip_same: bool, private_home_only: bool) -> Result<bool, Problem> {
    if skip_same && private_home_only {
        return Err(Problem::validation([FieldError::new(
            "/skip_same",
            "must not be used with private_home_only",
        )]));
    }
    Ok(skip_same)
}

/// What an upload finds before it writes anything.
struct Before {
    chain: Chain,
    /// What a create of these bytes left that failed before it settled, with its version.
    unsettled: Option<(Uuid, i64)>,
    /// What `skip_same` answers.
    same: Option<NodeItem>,
}

async fn look(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    request: &NewFile,
    parent: Uuid,
    name: &Name,
    hash: &BlobHash,
) -> Result<Before, Problem> {
    let skip = skips(request.skip_same, request.private_home_only)?;
    if request.private_home_only {
        private_parent(ctx, tx, principal, parent, request.on_conflict).await?;
    }
    if skip {
        crate::dav::locks::lock_node(tx, parent).await?;
    }
    let chain = editable_parent(ctx, tx, principal, parent).await?;
    let same = if skip {
        same_file(ctx, tx, principal, parent, name, hash).await?
    } else {
        None
    };
    // A create that committed its row and reference but failed before settling leaves a
    // file with no size or media type. The same request retried completes it instead of
    // reporting a name conflict, so a `500` here is recoverable (design D7's settle step).
    let unsettled = if request.private_home_only || (skip && same.is_none()) {
        None
    } else {
        pending(tx, parent, name.key(), hash).await?
    };
    Ok(Before {
        chain,
        unsettled,
        same,
    })
}

/// The key names only this committed reference. Never infer ownership of an
/// unfinished upload from a matching sibling or identical bytes.
#[derive(serde::Serialize, Deserialize)]
struct PrivateFile {
    id: String,
    // Earlier hosts saved the whole settled item.
    version: Option<i64>,
    content_version: i64,
}

impl PrivateFile {
    async fn record(
        tx: &mut HouseholdTx,
        id: Uuid,
        version: i64,
        ticket: Option<&stube_sdk::IdempotencyCompletion>,
    ) -> Result<Self, Problem> {
        sqlx::query(
            "UPDATE m_files.nodes SET guarded_version=0 \
             WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        let marker = PrivateFile {
            id: global_id(Kind::File, id),
            content_version: version,
            version: None,
        };
        if let Some(ticket) = ticket {
            crate::nodes::save_creation(tx, ticket, &marker).await?;
        }
        Ok(marker)
    }

    async fn finish(
        &self,
        ctx: &ModuleCtx,
        principal: &Principal,
        request: &NewFile,
    ) -> Result<NodeItem, Problem> {
        let scope = TxScope::from_principal(principal)?;
        let id = crate::nodes::node_id(&self.id)?;
        let hash = blob_hash(&request.blob)?;
        let mut metadata = None;
        loop {
            let mut tx = ctx.begin(&scope).await?;
            crate::nodes::require_private(ctx, &mut tx, principal, id).await?;
            let item = crate::nodes::item_in(ctx, &mut tx, principal, id).await?;
            if item.parent.as_ref() != Some(&request.parent)
                || item.name != Name::parse(&request.name, "/name")?.as_str()
                || item.content_version != self.content_version
                || item.blake3.as_ref() != Some(&request.blob)
            {
                return Err(Problem::core(CoreProblem::Conflict));
            }
            let publication: Option<i64> = sqlx::query_scalar(
                "SELECT guarded_version FROM m_files.nodes \
                 WHERE household_id=core.current_household() AND id=$1",
            )
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            if publication != Some(0) {
                if publication.or(self.version) != Some(item.version) {
                    return Err(Problem::core(CoreProblem::Conflict));
                }
                tx.commit().await?;
                return Ok(item);
            }
            if let Some(meta) = metadata {
                crate::dav::locks::check_rest_lock(&mut tx, principal, id).await?;
                store_meta(
                    &mut tx,
                    id,
                    &meta,
                    self.content_version,
                    request.media_type.as_deref(),
                )
                .await?;
                sqlx::query(
                    "UPDATE m_files.nodes SET guarded_version=version \
                     WHERE household_id=core.current_household() AND id=$1 AND guarded_version=0",
                )
                .bind(id)
                .execute(tx.conn())
                .await
                .map_err(|e| Problem::internal(&e))?;
                published(ctx, &mut tx, principal, id, Verb::Created).await?;
                let item = crate::nodes::item_in(ctx, &mut tx, principal, id).await?;
                tx.commit().await?;
                return Ok(item);
            }
            // Read outside the path lock and recheck before publication.
            tx.rollback().await?;
            metadata = Some(blob_meta(ctx, &scope, id, &hash).await?);
        }
    }
}

/// `PUT /files/{id}/content`: replaces a managed file's content in place, releasing the
/// previous blob and bumping the content version (files design D7). Answers the file and
/// the content version this call left it at; identical bytes bump nothing.
///
/// # Errors
///
/// `not-found` for an invisible, trashed or missing file or an unclaimed blob,
/// `forbidden` without `edit` and `403 files:read-only` for an external file,
/// `412 precondition-failed` for a stale `If-Match`, `validation` for a malformed hash.
pub async fn replace(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    request: ReplaceContent,
    if_match: &IfMatch,
) -> Result<(NodeItem, i64), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let hash = blob_hash(&request.blob)?;
    let mut tx = ctx.begin(&scope).await?;
    let file = replaceable(ctx, &mut tx, principal, id).await?;
    // The condition is checked after the permission check, so an invisible file is `404`.
    if_match.check(&ETag::strong(
        u64::try_from(file.content_version).unwrap_or_default(),
    ))?;
    if request.modified_at.is_none() && file.holds(&hash, request.media_type.as_deref()) {
        let item = crate::nodes::item_in(ctx, &mut tx, principal, id).await?;
        tx.commit().await?;
        return Ok((item, file.content_version));
    }
    publish(ctx, principal, id, tx, file, request, hash).await
}

/// The file `id` whose content `principal` may replace, the check REST and MCP share.
async fn replaceable(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<Writable, Problem> {
    let file = writable_file(ctx, tx, principal, id).await?;
    if file.origin != "managed" {
        return Err(read_only());
    }
    crate::dav::locks::check_rest_lock(tx, principal, id).await?;
    Ok(file)
}

/// MCP `files_replace`: [`replace`] with the bytes given inline and the replay record
/// committing with them. Answers the file with its new `content_etag`. `if_match` must be
/// the current one exactly, never `*`.
pub(crate) async fn replace_inline(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    if_match: &str,
    bytes: Bytes,
    media_type: Option<&str>,
    replay: Option<&stube_sdk::mcp::ToolReplay>,
) -> Result<serde_json::Value, Problem> {
    let current = |file: &Writable| {
        if if_match == format!("\"{}\"", file.content_version) {
            Ok(())
        } else {
            Err(Problem::core(CoreProblem::PreconditionFailed))
        }
    };
    let scope = TxScope::from_principal(principal)?;
    // Refuse before storing any bytes, and recheck when they are attached.
    let mut tx = ctx.begin(&scope).await?;
    let file = replaceable(ctx, &mut tx, principal, id).await?;
    if let Some(stube_sdk::mcp::ToolReplay::Stored(value)) = replay {
        tx.commit().await?;
        return Ok(value.clone());
    }
    current(&file)?;
    tx.rollback().await?;
    let body = Box::pin(futures_util::stream::iter([Ok(bytes)]));
    let (meta, receipt) = ctx
        .blobs()
        .map_err(|e| Problem::internal(&e))?
        .put(&scope, body, None, media_type)
        .await
        .map_err(Problem::from)?;

    let mut tx = ctx.begin(&scope).await?;
    let file = replaceable(ctx, &mut tx, principal, id).await?;
    current(&file)?;
    let put = put_in(
        ctx, &mut tx, principal, id, &file, media_type, &meta, &receipt,
    )
    .await?;
    if put.is_some() {
        published(ctx, &mut tx, principal, id, Verb::Updated).await?;
    }
    let version = put.unwrap_or(file.content_version);
    let item = crate::nodes::item_in(ctx, &mut tx, principal, id).await?;
    let mut value = serde_json::to_value(item).map_err(|e| Problem::internal(&e))?;
    value["content_etag"] = format!("\"{version}\"").into();
    if let Some(replay) = replay {
        replay.complete(&mut tx, &value).await?;
    }
    tx.commit().await?;
    Ok(value)
}

/// Replaces the content of file `id` in `tx` while it is still at `version`, else
/// `precondition-failed`. `false` when the file has this content already. The caller records
/// the change.
pub(crate) async fn replace_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    version: i64,
    meta: &BlobMeta,
    receipt: &PutReceipt,
) -> Result<bool, Problem> {
    let file = replaceable(ctx, tx, principal, id).await?;
    if file.content_version != version {
        return Err(Problem::core(CoreProblem::PreconditionFailed));
    }
    let put = put_in(ctx, tx, principal, id, &file, None, meta, receipt).await?;
    Ok(put.is_some())
}

/// Puts stored bytes into the locked `file`; answers its new content version, or `None` when
/// it has them already. The caller records the change.
#[expect(
    clippy::too_many_arguments,
    reason = "one call site each for an inline replace and a replace in a larger change"
)]
async fn put_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    file: &Writable,
    media_type: Option<&str>,
    meta: &BlobMeta,
    receipt: &PutReceipt,
) -> Result<Option<i64>, Problem> {
    let kept = media_type
        .map(str::to_owned)
        .or_else(|| file.media_type.clone());
    if file.holds(&meta.hash, kept.as_deref()) {
        return Ok(None);
    }
    let previous = file.previous.as_ref();
    let grant = Grant::Receipt(receipt);
    refer(
        ctx, tx, principal, id, &meta.hash, grant, &file.hint, previous,
    )
    .await?;
    let media_type = settled_type(tx, id, meta, kept.as_deref()).await?;
    let content = Settled {
        hash: &meta.hash,
        size: i64::try_from(meta.size).unwrap_or(i64::MAX),
        media_type: Some(&media_type),
        written_by: writer(principal),
    };
    put_settled(tx, principal, id, content).await.map(Some)
}

/// The content a file gets together with its size and media type.
pub(crate) struct Settled<'a> {
    pub(crate) hash: &'a BlobHash,
    pub(crate) size: i64,
    pub(crate) media_type: Option<&'a str>,
    pub(crate) written_by: Option<String>,
}

/// Gives the locked file `id` new content and answers its content version.
///
/// One update of the row, not `attach` and a second one: at the second update in a transaction
/// the database checks the foreign key to the folder again and locks the folder, after the
/// file (see "Lock order" in [`crate::tree`]).
pub(crate) async fn put_settled(
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    content: Settled<'_>,
) -> Result<i64, Problem> {
    sqlx::query_scalar(
        "UPDATE m_files.nodes SET blob_hash = $2, size = $3, media_type = $4, \
             pending_media_type = NULL, unsettled = false, \
             content_version = core.next_version(content_version), \
             version = core.next_version(version), \
             modified_at = now(), modified_by = $5, written_by = $6 \
         WHERE household_id = core.current_household() AND id = $1 RETURNING content_version",
    )
    .bind(id)
    .bind(content.hash.as_bytes().as_slice())
    .bind(content.size)
    .bind(content.media_type)
    .bind(principal.account_id().map(|a| a.uuid()))
    .bind(content.written_by)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))
}

async fn publish(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    mut tx: HouseholdTx,
    file: Writable,
    request: ReplaceContent,
    hash: BlobHash,
) -> Result<(NodeItem, i64), Problem> {
    let scope = TxScope::from_principal(principal)?;
    attach(
        ctx,
        &mut tx,
        principal,
        id,
        &hash,
        Grant::Claim,
        &file.hint,
        request.modified_at,
        file.previous
            .as_ref()
            .map(|hash| (hash, request.media_type.as_deref())),
    )
    .await?;
    let version = content_version(&mut tx, id).await?;
    tx.commit().await?;
    let item = settle(
        ctx,
        &scope,
        principal,
        id,
        &hash,
        version,
        request.media_type.as_deref(),
        Verb::Updated,
    )
    .await?;
    Ok((item, version))
}

/// Creates `name` below `parent` from `body`, streaming the bytes into blob storage first
/// (files task 8.3): MCP `files_write` and `WebDAV` `PUT` write this way.
///
/// # Errors
///
/// `not-found` for an invisible parent, `forbidden` without `edit` on it,
/// `507 insufficient-storage` or `413 payload-too-large` from the store (which create
/// nothing), `409 files:name-conflict` and `validation` for a bad name.
pub async fn write(
    ctx: &ModuleCtx,
    principal: &Principal,
    parent: Uuid,
    name: &str,
    media_type: Option<&str>,
    on_conflict: OnConflict,
    body: ByteStream,
) -> Result<(StatusCode, NodeItem), Problem> {
    write_inner(
        ctx,
        principal,
        WriteOptions {
            parent,
            name,
            media_type,
            on_conflict,
            skip_same: false,
            if_match: None,
            private_home_only: false,
            if_none_match: None,
        },
        body,
        None,
        None,
        None,
    )
    .await
}

/// The request settings for streaming file creation or replacement.
#[derive(Debug)]
pub struct WriteOptions<'a> {
    /// Require a fresh private destination.
    pub private_home_only: bool,
    /// The destination folder.
    pub parent: Uuid,
    /// The new file's name.
    pub name: &'a str,
    /// The media type reported by the client.
    pub media_type: Option<&'a str>,
    /// How to resolve an existing sibling.
    pub on_conflict: OnConflict,
    /// Write nothing when the same file is there, as [`NewFile::skip_same`] says.
    pub skip_same: bool,
    /// The `If-Match` condition, when the protocol supplies one.
    pub if_match: Option<&'a IfMatch>,
    /// The `If-None-Match` condition, when the protocol supplies one.
    pub if_none_match: Option<&'a IfNoneMatch>,
}

/// Conditioned variant of [`write()`]. Conditions are checked before staging the
/// body and rechecked with the serialized sibling write before the new blob is attached.
///
/// # Errors
///
/// As [`write()`], plus `412 precondition-failed` when either condition does not match.
pub async fn write_with_conditions(
    ctx: &ModuleCtx,
    principal: &Principal,
    options: WriteOptions<'_>,
    body: ByteStream,
) -> Result<(StatusCode, NodeItem), Problem> {
    write_inner(ctx, principal, options, body, None, None, None).await
}

pub(crate) async fn write_dav(
    ctx: &ModuleCtx,
    principal: &Principal,
    options: WriteOptions<'_>,
    body: ByteStream,
    conditions: &crate::dav::conditions::DavIf,
    grant: Option<&crate::dav::locks::Grant>,
) -> Result<(StatusCode, NodeItem), Problem> {
    write_inner(ctx, principal, options, body, Some(conditions), grant, None).await
}

pub(crate) async fn write_mcp(
    ctx: &ModuleCtx,
    principal: &Principal,
    options: WriteOptions<'_>,
    body: ByteStream,
    replay: Option<&stube_sdk::mcp::ToolReplay>,
) -> Result<(StatusCode, NodeItem), Problem> {
    write_inner(ctx, principal, options, body, None, None, replay).await
}

async fn write_inner(
    ctx: &ModuleCtx,
    principal: &Principal,
    options: WriteOptions<'_>,
    body: ByteStream,
    dav: Option<&crate::dav::conditions::DavIf>,
    grant: Option<&crate::dav::locks::Grant>,
    replay: Option<&stube_sdk::mcp::ToolReplay>,
) -> Result<(StatusCode, NodeItem), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let name = Name::parse(options.name, "/name")?;
    preflight_write(ctx, principal, &scope, &options, &name, dav).await?;
    let (meta, receipt) = ctx
        .blobs()
        .map_err(|e| Problem::internal(&e))?
        .put(&scope, body, None, options.media_type)
        .await
        .map_err(Problem::from)?;

    let mut tx = ctx.begin(&scope).await?;
    lock_write_parent(ctx, &mut tx, principal, &options).await?;
    let chain = editable_parent(ctx, &mut tx, principal, options.parent).await?;
    let submitted = evaluate_dav_if(dav, ctx, &mut tx, principal).await?;
    let parent = options.parent;
    if options.skip_same
        && let Some(item) = same_file(ctx, &mut tx, principal, parent, &name, &meta.hash).await?
    {
        complete(&mut tx, replay, &item).await?;
        tx.commit().await?;
        return Ok((StatusCode::OK, item));
    }
    let resolved = resolve_name(&mut tx, parent, name, None, options.on_conflict, true).await?;
    let (status, id, verb) = match resolved {
        Resolved::Free(name) => {
            crate::dav::locks::check_write_access(&mut tx, principal, parent, submitted.as_ref())
                .await?;
            check_conditions(options.if_match, options.if_none_match, None)?;
            let id = insert_file(ctx, &mut tx, principal, parent, &name, &meta.hash, None).await?;
            let hint = hint(&mut tx, &chain, name.as_str()).await?;
            attach(
                ctx,
                &mut tx,
                principal,
                id,
                &meta.hash,
                Grant::Receipt(&receipt),
                &hint,
                None,
                None,
            )
            .await?;
            if let Some(grant) = grant {
                let owner = principal
                    .account_id()
                    .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
                grant.insert(&mut tx, owner.uuid(), id).await?;
            }
            (StatusCode::CREATED, id, Verb::Created)
        }
        Resolved::Replace(existing) => {
            let file = writable_file(ctx, &mut tx, principal, existing).await?;
            if file.origin != "managed" {
                return Err(read_only());
            }
            crate::dav::locks::check_write_access(&mut tx, principal, existing, submitted.as_ref())
                .await?;
            check_conditions(
                options.if_match,
                options.if_none_match,
                Some(file.content_version),
            )?;
            attach(
                ctx,
                &mut tx,
                principal,
                existing,
                &meta.hash,
                Grant::Receipt(&receipt),
                &file.hint,
                None,
                file.previous
                    .as_ref()
                    .map(|hash| (hash, options.media_type)),
            )
            .await?;
            (StatusCode::OK, existing, Verb::Updated)
        }
    };
    // The store already returned the metadata, so this is the only write it needs.
    let version = content_version(&mut tx, id).await?;
    store_meta(&mut tx, id, &meta, version, options.media_type).await?;
    published(ctx, &mut tx, principal, id, verb).await?;
    let item = NodeItem::from_row(crate::nodes::row(&mut tx, id).await?)?;
    complete(&mut tx, replay, &item).await?;
    tx.commit().await?;
    Ok((status, item))
}

/// Keeps `item` as the answer to a tool call that is sent again.
async fn complete(
    tx: &mut HouseholdTx,
    replay: Option<&stube_sdk::mcp::ToolReplay>,
    item: &NodeItem,
) -> Result<(), Problem> {
    if let Some(replay) = replay {
        let value = serde_json::to_value(item).map_err(|e| Problem::internal(&e))?;
        replay.complete(tx, &value).await?;
    }
    Ok(())
}

async fn evaluate_dav_if(
    dav: Option<&crate::dav::conditions::DavIf>,
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
) -> Result<Option<crate::dav::conditions::Submitted>, Problem> {
    match dav {
        Some(conditions) => conditions.evaluate(ctx, tx, principal).await.map(Some),
        None => Ok(None),
    }
}

async fn private_parent(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    parent: Uuid,
    conflict: OnConflict,
) -> Result<(), Problem> {
    if conflict != OnConflict::Fail {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    crate::nodes::require_private(ctx, tx, principal, parent).await
}

async fn lock_write_parent(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    options: &WriteOptions<'_>,
) -> Result<(), Problem> {
    if options.private_home_only {
        private_parent(ctx, tx, principal, options.parent, options.on_conflict).await?;
    } else {
        crate::dav::locks::lock_node(tx, options.parent).await?;
    }
    Ok(())
}

async fn preflight_write(
    ctx: &ModuleCtx,
    principal: &Principal,
    scope: &TxScope,
    options: &WriteOptions<'_>,
    name: &Name,
    dav: Option<&crate::dav::conditions::DavIf>,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    lock_write_parent(ctx, &mut tx, principal, options).await?;
    editable_parent(ctx, &mut tx, principal, options.parent).await?;
    let submitted = evaluate_dav_if(dav, ctx, &mut tx, principal).await?;
    if options.on_conflict == OnConflict::Replace {
        check_write_lock(&mut tx, principal, options.parent, name, submitted.as_ref()).await?;
    }
    if options.if_match.is_some() || options.if_none_match.is_some() {
        check_write_conditions(
            ctx,
            &mut tx,
            principal,
            options.parent,
            name,
            options.if_match,
            options.if_none_match,
        )
        .await?;
    }
    tx.rollback().await
}

/// Checks a write condition against a missing target or the existing content version.
fn check_conditions(
    if_match: Option<&IfMatch>,
    if_none_match: Option<&IfNoneMatch>,
    content_version: Option<i64>,
) -> Result<(), Problem> {
    let Some(content_version) = content_version else {
        if let Some(if_match) = if_match {
            if_match.check_missing()?;
        }
        return Ok(());
    };
    let etag = ETag::strong(u64::try_from(content_version).unwrap_or_default());
    if let Some(if_match) = if_match {
        if_match.check(&etag)?;
    }
    if let Some(if_none_match) = if_none_match {
        match if_none_match.check(&etag) {
            Ok(()) => {}
            Err(IfNoneMatchFailed::PreconditionFailed(problem)) => return Err(problem),
            Err(IfNoneMatchFailed::NotModified(_)) => {
                return Err(Problem::core(CoreProblem::PreconditionFailed));
            }
        }
    }
    Ok(())
}

/// Resolves the target while the parent is locked and checks its current `ETag`.
async fn check_write_conditions(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    parent: Uuid,
    name: &Name,
    if_match: Option<&IfMatch>,
    if_none_match: Option<&IfNoneMatch>,
) -> Result<(), Problem> {
    match resolve_name(tx, parent, name.clone(), None, OnConflict::Replace, true).await? {
        Resolved::Free(_) => check_conditions(if_match, if_none_match, None),
        Resolved::Replace(existing) => {
            let file = writable_file(ctx, tx, principal, existing).await?;
            if file.origin != "managed" {
                return Err(read_only());
            }
            check_conditions(if_match, if_none_match, Some(file.content_version))
        }
    }
}

async fn check_write_lock(
    tx: &mut HouseholdTx,
    principal: &Principal,
    parent: Uuid,
    name: &Name,
    submitted: Option<&crate::dav::conditions::Submitted>,
) -> Result<(), Problem> {
    if let Resolved::Replace(existing) =
        resolve_name(tx, parent, name.clone(), None, OnConflict::Replace, true).await?
    {
        crate::dav::locks::check_write_access(tx, principal, existing, submitted).await?;
    }
    Ok(())
}

/// An existing file a content write replaces.
pub(crate) struct Writable {
    /// `managed` or `external`.
    origin: String,
    /// The content version the `If-Match` is checked against.
    content_version: i64,
    /// The blob the file holds now.
    pub(crate) previous: Option<BlobHash>,
    /// The media type, `None` until a write has settled.
    media_type: Option<String>,
    /// The reference hint of the file's current location.
    pub(crate) hint: String,
}

impl Writable {
    /// Whether the file already is `hash` with the requested type, settled.
    fn holds(&self, hash: &BlobHash, requested: Option<&str>) -> bool {
        self.previous.as_ref() == Some(hash)
            && self
                .media_type
                .as_deref()
                .is_some_and(|current| requested.is_none_or(|wanted| wanted == current))
    }
}

/// `origin`, `blob_hash`, `content_version` and `media_type` of a file row.
type WritableRow = (String, Option<Vec<u8>>, i64, Option<String>);

/// The file `id` a content write may replace, checked for liveness and `edit`.
pub(crate) async fn writable_file(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<Writable, Problem> {
    let Some(chain) = Chain::load(tx, id).await? else {
        return Err(not_found());
    };
    if !chain.is_live() || chain.node().kind != Kind::File {
        return Err(not_found());
    }
    ctx.authz()?
        .access(tx, principal, "edit", &node_object(id))
        .await?
        .require()?;
    // The lock makes a concurrent replace wait here and re-read the version, so two
    // requests cannot both pass the same `If-Match`. Only the private retry can
    // publish a guarded reference, including when a new editor has gained access.
    let row: Option<WritableRow> = sqlx::query_as(
        "SELECT origin, blob_hash, content_version, media_type FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1 \
           AND guarded_version IS DISTINCT FROM 0 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let Some((origin, previous, content_version, media_type)) = row else {
        return Err(not_found());
    };
    Ok(Writable {
        origin,
        content_version,
        media_type,
        previous: previous.as_deref().and_then(blake3_of),
        hint: file_hint(tx, &chain).await?,
    })
}

/// The editable parent chain of `parent`, or the problem that refuses it.
async fn editable_parent(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    parent: Uuid,
) -> Result<Chain, Problem> {
    let Some(chain) = Chain::load(tx, parent).await? else {
        return Err(not_found());
    };
    if !chain.is_live() {
        return Err(not_found());
    }
    // Visibility first: a file the caller cannot see as a parent is the same `404` as a
    // missing one, not a `409` that would confirm it exists (files design D27).
    ctx.authz()?
        .access(tx, principal, "view", &chain.node().object())
        .await?
        .require()?;
    if chain.node().kind == Kind::File {
        return Err(Problem::module(
            "files",
            "not-a-folder",
            StatusCode::CONFLICT,
            "This item is a file, not a folder",
        ));
    }
    ctx.authz()?
        .access(tx, principal, "edit", &folder_object(parent))
        .await?
        .require()?;
    chain.check_room_below(1)?;
    Ok(chain)
}

/// Who writes content as `principal`, the way `nodes.written_by` names it.
fn writer(principal: &Principal) -> Option<String> {
    let account = principal
        .account_id()
        .map(|account| format!("stube:core:account:{}", account.uuid()));
    account.or_else(|| principal.link_id().map(ToString::to_string))
}

/// Inserts a managed file `name` below `parent` that will reference `hash`, and writes its
/// `parent` tuple.
async fn insert_file(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    parent: Uuid,
    name: &Name,
    hash: &BlobHash,
    modified_at: Option<OffsetDateTime>,
) -> Result<Uuid, Problem> {
    if crate::mounts::external(tx, parent).await? {
        return Err(crate::mounts::read_only());
    }
    let space: Uuid = sqlx::query_scalar(
        "SELECT space_id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(parent)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, blob_hash, modified_at, created_by, written_by, unsettled) \
         VALUES (core.current_household(), $1, 'file', $2, $3, $4, $5, 'managed', $6, \
         coalesce($7, now()), $8, $9, true)",
    )
    .bind(id)
    .bind(space)
    .bind(parent)
    .bind(name.as_str())
    .bind(name.key())
    .bind(hash.as_bytes().as_slice())
    .bind(modified_at)
    .bind(principal.account_id().map(|a| a.uuid()))
    .bind(writer(principal))
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    ctx.authz()?
        .write(
            tx,
            principal,
            &[stube_sdk::authz::TupleWrite::permanent(
                stube_sdk::authz::TupleKey::new(
                    node_object(id),
                    "parent",
                    stube_sdk::authz::SubjectRef::new("files/folder", parent),
                ),
            )],
            &[],
        )
        .await?;
    Ok(id)
}

/// Refers file `id` to `hash`, and keeps `previous` as an earlier version.
#[expect(
    clippy::too_many_arguments,
    reason = "one call site each for `attach`, `put_in` and restoring a version"
)]
pub(crate) async fn refer(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    hash: &BlobHash,
    grant: Grant<'_>,
    hint: &str,
    previous: Option<&BlobHash>,
) -> Result<(), Problem> {
    let owner = owner_of(id)?;
    let displaced = previous.filter(|previous| *previous != hash);
    if displaced.is_some() {
        // A rename holds these already, with those of its other notes.
        crate::history::lock_for_save(ctx, tx, &[id], [*hash]).await?;
    }
    ctx.blobs()
        .map_err(|e| Problem::internal(&e))?
        .reference(tx, principal, hash, &owner, grant, Some(hint))
        .await
        .map_err(Problem::from)?;
    if let Some(previous) = displaced {
        crate::history::retain(ctx, tx, principal, &owner, previous).await?;
        ctx.blobs()
            .map_err(|e| Problem::internal(&e))?
            .release(tx, &owner, Some(previous))
            .await
            .map_err(Problem::from)?;
    }
    Ok(())
}

/// References `hash` for file `id`, releases `previous` and bumps the content version: the
/// attach half of a create or replace, in `tx`.
#[expect(
    clippy::too_many_arguments,
    reason = "one call site each for create, replace, write and the replace-on-create path"
)]
pub(crate) async fn attach(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    hash: &BlobHash,
    grant: Grant<'_>,
    hint: &str,
    modified_at: Option<OffsetDateTime>,
    previous: Option<(&BlobHash, Option<&str>)>,
) -> Result<(), Problem> {
    let replaced = previous.map(|(previous, _)| previous);
    refer(ctx, tx, principal, id, hash, grant, hint, replaced).await?;
    if let Some((_, requested)) = previous {
        sqlx::query(
            "UPDATE m_files.nodes SET blob_hash = $2, size = 0, media_type = $5, pending_media_type = NULL, \
             unsettled = false, content_version = core.next_version(content_version), \
             version = core.next_version(version), \
             modified_at = coalesce($3, now()), modified_by = $4, written_by = $6 \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(id)
        .bind(hash.as_bytes().as_slice())
        .bind(modified_at)
        .bind(principal.account_id().map(|a| a.uuid()))
        .bind(requested)
        .bind(writer(principal))
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    }
    Ok(())
}

/// Fills in the size and media type of the file whose reference committed in `version`,
/// and answers with it as `principal` may see it.
///
/// The write is bound to `hash` and `version`, so a content write that landed between the
/// reference commit and this call keeps its own metadata: reading the blob's metadata
/// cannot see the row's newer content.
///
/// The item is projected through `nodes::item_in`, so `parent` is `null` when the caller
/// cannot view the parent folder: a direct `files/file#editor` grant allows the replace
/// without granting `view` on the folder, whose ID must not leak (design D27).
///
/// # Errors
///
/// `not-found` when the file is gone or invisible to `principal`, `internal` on a store
/// failure.
#[expect(
    clippy::too_many_arguments,
    reason = "one call site each for the create and replace routes"
)]
pub async fn settle(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
    hash: &BlobHash,
    version: i64,
    requested: Option<&str>,
    verb: Verb,
) -> Result<NodeItem, Problem> {
    let meta = blob_meta(ctx, scope, id, hash).await?;
    let mut tx = ctx.begin(scope).await?;
    crate::dav::locks::check_rest_lock(&mut tx, principal, id).await?;
    store_meta(&mut tx, id, &meta, version, requested).await?;
    published(ctx, &mut tx, principal, id, verb).await?;
    let item = crate::nodes::item_in(ctx, &mut tx, principal, id).await?;
    tx.commit().await?;
    Ok(item)
}

/// Publishes a file's event for `verb` and records it in its space's changes: content that
/// committed in the same transaction as its change and event (files design D7, D10).
pub(crate) async fn published(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    verb: Verb,
) -> Result<(), Problem> {
    let (changed, change): (&[&str], ChangeKind) = match verb {
        Verb::Created => (&[], ChangeKind::Created),
        _ => (&["content"], ChangeKind::Updated),
    };
    events::node(
        ctx,
        tx,
        Some(principal),
        events::verb(Kind::File, verb),
        change,
        id,
        changed,
    )
    .await
}

/// Preserve an explicit type if a replacement arrives before settlement.
async fn remember_media_type(
    tx: &mut HouseholdTx,
    id: Uuid,
    requested: Option<&str>,
) -> Result<(), Problem> {
    if let Some(media_type) = requested {
        sqlx::query("UPDATE m_files.nodes SET pending_media_type=$2 WHERE id=$1")
            .bind(id)
            .bind(media_type)
            .execute(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
    }
    Ok(())
}

/// The file `name` below `parent` when it holds the bytes of `hash` and the caller may view it.
/// None for a hidden file too: the caller then gets what a taken name gives, and learns no more.
/// The caller holds the lock of `parent`. A mounted file has no stored hash, so it never matches.
async fn same_file(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    parent: Uuid,
    name: &Name,
    hash: &BlobHash,
) -> Result<Option<NodeItem>, Problem> {
    let same: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND parent_id = $1 AND name_key = $2 \
           AND trashed_at IS NULL AND NOT purging AND kind = 'file' AND origin = 'managed' \
           AND blob_hash = $3 AND guarded_version IS DISTINCT FROM 0",
    )
    .bind(parent)
    .bind(name.key())
    .bind(hash.as_bytes().as_slice())
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let Some(id) = same else {
        return Ok(None);
    };
    let seen = ctx
        .authz()?
        .check(tx, principal, "view", &node_object(id))
        .await?;
    if !seen {
        return Ok(None);
    }
    crate::nodes::item_in(ctx, tx, principal, id)
        .await
        .map(Some)
}

/// The file a create left in the pre-settlement state: same parent and name, same blob, no
/// size or media type yet. `settle` always writes both, so this state only exists between
/// the insert and the settlement of one create.
async fn pending(
    tx: &mut HouseholdTx,
    parent: Uuid,
    key: &str,
    hash: &BlobHash,
) -> Result<Option<(Uuid, i64)>, Problem> {
    sqlx::query_as(
        "SELECT id, content_version FROM m_files.nodes \
         WHERE household_id = core.current_household() AND parent_id = $1 AND name_key = $2 \
           AND trashed_at IS NULL AND origin = 'managed' AND blob_hash = $3 \
           AND (unsettled OR content_version = 1) AND size = 0 AND media_type IS NULL AND guarded_version IS NULL",
    )
    .bind(parent)
    .bind(key)
    .bind(hash.as_bytes().as_slice())
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))
}

/// The content version file `id` holds in `tx`.
async fn content_version(tx: &mut HouseholdTx, id: Uuid) -> Result<i64, Problem> {
    sqlx::query_scalar(
        "SELECT content_version FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))
}

/// The media type file `id` gets with the content `meta`.
async fn settled_type(
    tx: &mut HouseholdTx,
    id: Uuid,
    meta: &BlobMeta,
    requested: Option<&str>,
) -> Result<String, Problem> {
    let name: Option<String> = sqlx::query_scalar(
        "SELECT name FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let name = name.ok_or_else(not_found)?;
    // The request's media type wins over the upload's; the name's guess fills in last.
    Ok(requested.map_or_else(
        || media_type(meta.media_type.as_deref(), &name),
        str::to_owned,
    ))
}

/// Writes `meta`'s size and media type onto file `id`, in `tx`.
async fn store_meta(
    tx: &mut HouseholdTx,
    id: Uuid,
    meta: &BlobMeta,
    version: i64,
    requested: Option<&str>,
) -> Result<(), Problem> {
    let media_type = settled_type(tx, id, meta, requested).await?;
    // Only the content this settlement read the metadata for: a replace that committed in
    // between moved the content version (a same-hash replace may only change the media
    // type) and must keep its own metadata.
    sqlx::query(
        "UPDATE m_files.nodes SET size = $2, media_type = $3, pending_media_type = NULL, \
             unsettled = false, \
             version = core.next_version(version) \
         WHERE household_id = core.current_household() AND id = $1 \
           AND blob_hash = $4 AND content_version = $5",
    )
    .bind(id)
    .bind(i64::try_from(meta.size).unwrap_or(i64::MAX))
    .bind(&media_type)
    .bind(meta.hash.as_bytes().as_slice())
    .bind(version)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(())
}

/// The metadata of blob `hash`, read through file `id`.
///
/// The SDK has no metadata lookup, so this is a read whose body is dropped: the reference
/// the create committed is what lets the store answer for the blob.
async fn blob_meta(
    ctx: &ModuleCtx,
    scope: &TxScope,
    id: Uuid,
    hash: &BlobHash,
) -> Result<BlobMeta, Problem> {
    let read = ctx
        .blobs()
        .map_err(|e| Problem::internal(&e))?
        .read(scope, &owner_of(id)?, hash, ByteRange::Full)
        .await
        .map_err(Problem::from)?;
    Ok(read.meta)
}

/// The media type of a new file (files design D7): the upload's, else the name's guess,
/// else `application/octet-stream`.
pub(crate) fn media_type(uploaded: Option<&str>, name: &str) -> String {
    uploaded
        .map(str::to_owned)
        .or_else(|| mime_guess::from_path(name).first_raw().map(str::to_owned))
        .unwrap_or_else(|| OCTET_STREAM.to_owned())
}

/// The recovery hint of an *existing* file: its own path, without the file's name repeated
/// the way [`hint`] would for a chain that already ends at the node.
async fn file_hint(tx: &mut HouseholdTx, chain: &Chain) -> Result<String, Problem> {
    let path = hint(tx, chain, "").await?;
    Ok(path.trim_end_matches('/').to_owned())
}

/// The recovery hint of a reference, `<space>/<path>` (files design D7), so the bytes stay
/// findable without Stube. `name` is the leaf below the chain's node.
async fn hint(tx: &mut HouseholdTx, chain: &Chain, name: &str) -> Result<String, Problem> {
    let space: (String, String, Option<Uuid>) = sqlx::query_as(
        "SELECT s.kind, s.name, s.account_id FROM m_files.spaces s \
         JOIN m_files.nodes n ON n.space_id = s.id \
         WHERE n.household_id = core.current_household() AND n.id = $1",
    )
    .bind(chain.node().id)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let label = match space.0.as_str() {
        "home" => space
            .2
            .map_or_else(|| "home".to_owned(), |account| format!("home-{account}")),
        _ => space.1,
    };
    let mut parts = vec![label];
    // The chain runs from the node up to the space root; the hint runs from the space
    // down, and the root's own name is the space's label.
    let mut ancestors: Vec<String> = chain
        .nodes()
        .iter()
        .rev()
        .skip(1)
        .map(|ancestor| ancestor.name.clone())
        .collect();
    parts.append(&mut ancestors);
    parts.push(name.to_owned());
    Ok(parts.join("/"))
}

/// The 32 bytes of a stored `blob_hash` column.
pub(crate) fn blake3_of(bytes: &[u8]) -> Option<BlobHash> {
    <[u8; 32]>::try_from(bytes).ok().map(BlobHash::from_bytes)
}

/// The parsed [`NewFile::blob`].
fn blob_hash(raw: &str) -> Result<BlobHash, Problem> {
    raw.parse()
        .map_err(|_| Problem::validation([FieldError::new("/blob", "not a BLAKE3 hash")]))
}

/// `stube:files:file:<id>`, the reference owner.
fn owner_of(id: Uuid) -> Result<GlobalId, Problem> {
    global_id(Kind::File, id)
        .parse()
        .map_err(|e: IdError| Problem::internal(&e))
}

/// The authorization object of a file.
fn node_object(id: Uuid) -> ObjectRef {
    ObjectRef::new("files/file", id)
}

/// The authorization object of a folder.
fn folder_object(id: Uuid) -> ObjectRef {
    ObjectRef::new("files/folder", id)
}

/// The same `404` an invisible or missing node gets.
fn not_found() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

/// `403 files:read-only`: an external file's bytes belong to its mount.
fn read_only() -> Problem {
    Problem::module(
        "files",
        "read-only",
        StatusCode::FORBIDDEN,
        "Files on an external mount are read-only",
    )
}

/// `POST /files`.
async fn create_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    completion: Option<Extension<stube_sdk::IdempotencyCompletion>>,
    replay: Option<Extension<stube_sdk::StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let request: NewFile = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    if let Some(Extension(stored)) = replay {
        if !request.private_home_only || stored.status != 201 {
            return crate::nodes::original(stored);
        }
        let marker: PrivateFile =
            serde_json::from_slice(&stored.body).map_err(|e| Problem::internal(&e))?;
        let item = marker.finish(&ctx, &principal, &request).await?;
        let mut response = (StatusCode::CREATED, Json(item)).into_response();
        response.extensions_mut().insert(stored);
        return Ok(response);
    }
    let (status, item) =
        create_with_ticket(&ctx, &principal, request, completion.as_deref()).await?;
    Ok((status, Json(item)).into_response())
}

/// The content-write routes of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    // Both attach a blob the caller uploaded, so both need the upload scope too.
    let create_meta = RouteMeta::rest(&Method::POST)
        .with_extra_scope(UPLOAD_SCOPE)
        .with_idempotency(stube_sdk::route::IdempotencyMode::ReplayAuthorized);
    let replace_meta = RouteMeta::rest(&Method::PUT)
        .with_extra_scope(UPLOAD_SCOPE)
        .with_idempotency(stube_sdk::route::IdempotencyMode::ReplayAuthorized);
    vec![
        submissions::route(),
        RouteSpec::new(
            1,
            Method::POST,
            "/files",
            post(create_route),
            OperationBuilder::new()
                .operation_id(Some("createFile"))
                .description(Some("Set private_home_only to true to require a fresh file under the caller’s private Home with on_conflict fail."))
                .tag("files")
                .request_body(Some(body::<NewFile>()))
                .response(
                    "200",
                    answer::<NodeItem>("With `on_conflict` `replace`, the file with its new content. With `skip_same`, the file that was there"),
                )
                .response("201", answer::<NodeItem>("The new file"))
                .response("403", problem_response("The caller may not add to the folder"))
                .response("404", problem_response("No such folder"))
                .response("409", problem_response("The name is taken, or the parent is a file"))
                .build(),
        )
        .with_components(exchanged::<NewFile, NodeItem>())
        .with_meta(create_meta),
        RouteSpec::new(
            1,
            Method::PUT,
            "/files/{id}/content",
            put(guarded::replace_route),
            guarded::operation(),
        )
        .with_meta(replace_meta),
    ]
}

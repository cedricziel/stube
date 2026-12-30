//! `WebDAV` write methods (Files tasks 22.1 to 22.3, design D13).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::response::Response;
use futures_util::{StreamExt, TryStreamExt};
use http::{HeaderMap, HeaderValue, StatusCode};
use stube_dav::{Multistatus, PropPatchOp, PropStat, Property, Response as DavResponse};
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::{ByteStream, HouseholdTx, ModuleCtx, Principal, Problem, TxScope};
use tokio::time::Instant;
use uuid::Uuid;

use crate::folders::NewFolder;
use crate::names::Name;
use crate::tree::{Kind, OnConflict, global_id};
use crate::{copy, folders, nodes, trash, uploads};

use super::conditions::{DavIf, Submitted};
use super::{Conditions, layout, locks, raw, xml};

#[derive(Clone, Copy)]
struct TransferOptions<'a> {
    if_match: Option<&'a stube_sdk::IfMatch>,
    overwrite: stube_dav::Overwrite,
    dav_if: &'a DavIf,
    /// The bytes of the mounted file that is copied.
    staged: Option<&'a copy::Staged>,
}

/// Writes one file through `Blobs::put` and applies entity-tag conditions before staging
/// and again in the transaction that attaches the new blob.
pub(super) async fn put(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    dav_if: &DavIf,
    media_type: Option<&str>,
    conditions: &Conditions,
    body: Body,
) -> Response {
    let Some((name, parent_segments)) = segments.split_last() else {
        return raw(StatusCode::CONFLICT);
    };
    if Name::parse(name, "/name").is_err() {
        return raw(StatusCode::BAD_REQUEST);
    }
    let parent = match parent_id(ctx, principal, parent_segments, StatusCode::CONFLICT).await {
        Ok(parent) => parent,
        Err(response) => return response,
    };
    let blobs = match ctx.blobs() {
        Ok(blobs) => blobs,
        Err(error) => return raw_problem(&Problem::internal(&error)),
    };
    let stalled = Arc::new(AtomicBool::new(false));
    let stream = bounded(
        Box::pin(body.into_data_stream().map_err(std::io::Error::other)),
        IDLE_TIMEOUT,
        blobs.upload_expiry(),
        Arc::clone(&stalled),
    );
    match uploads::write_dav(
        ctx,
        principal,
        uploads::WriteOptions {
            parent,
            name,
            media_type,
            on_conflict: OnConflict::Replace,
            skip_same: false,
            if_match: Some(&conditions.if_match),
            private_home_only: false,
            if_none_match: Some(&conditions.if_none_match),
        },
        stream,
        dav_if,
        None,
    )
    .await
    {
        Ok((status, _)) => {
            if status == StatusCode::CREATED {
                raw(status)
            } else {
                raw(StatusCode::NO_CONTENT)
            }
        }
        Err(_) if stalled.load(Ordering::Relaxed) => raw(StatusCode::REQUEST_TIMEOUT),
        Err(problem) => raw_problem(&problem),
    }
}

/// How long a `PUT` may go without receiving a byte.
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);

/// `body`, failing once no chunk arrives within `idle`, or `total` has passed since now,
/// and setting `stalled`. A `PUT` has no request time limit, so without this an open and
/// silent connection would hold its staged file and reserved quota for good.
fn bounded(
    body: ByteStream,
    idle: Duration,
    total: Duration,
    stalled: Arc<AtomicBool>,
) -> ByteStream {
    let started = Instant::now();
    let state = Some((body, stalled));
    Box::pin(futures_util::stream::unfold(
        state,
        move |state| async move {
            let (mut body, stalled) = state?;
            let left = total.saturating_sub(started.elapsed());
            let next = if left.is_zero() {
                None
            } else {
                tokio::time::timeout(idle.min(left), body.next()).await.ok()
            };
            let Some(next) = next else {
                stalled.store(true, Ordering::Relaxed);
                let error = std::io::Error::from(std::io::ErrorKind::TimedOut);
                return Some((Err(error), None));
            };
            next.map(|chunk| (chunk, Some((body, stalled))))
        },
    ))
}

/// Creates one folder below an existing collection.
pub(super) async fn mkcol(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    dav_if: &DavIf,
) -> Response {
    let Some((name, parent_segments)) = segments.split_last() else {
        return raw(StatusCode::CONFLICT);
    };
    if Name::parse(name, "/name").is_err() {
        return raw(StatusCode::BAD_REQUEST);
    }
    let parent = match parent_id(ctx, principal, parent_segments, StatusCode::CONFLICT).await {
        Ok(parent) => parent,
        Err(response) => return response,
    };
    let request = NewFolder {
        private_home_only: false,
        parent: Some(global_id(Kind::Folder, parent)),
        name: Some(name.clone()),
        space: None,
        path: None,
        ensure: false,
    };
    let result = async {
        let mut tx = ctx.begin(&TxScope::from_principal(principal)?).await?;
        let submitted = dav_if.evaluate(ctx, &mut tx, principal).await?;
        locks::check_write_access(&mut tx, principal, parent, Some(&submitted)).await?;
        let (status, _) = folders::create_in(ctx, &mut tx, principal, request).await?;
        tx.commit().await?;
        Ok::<_, Problem>(status)
    }
    .await;
    result.map_or_else(|p| raw_problem(&p), raw)
}

/// Trashes one visible node.
pub(super) async fn delete(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    dav_if: &DavIf,
    conditions: &Conditions,
) -> Response {
    let scope = match TxScope::from_principal(principal) {
        Ok(scope) => scope,
        Err(problem) => return raw_problem(&problem),
    };
    let mut tx = match ctx.begin(&scope).await {
        Ok(tx) => tx,
        Err(problem) => return raw_problem(&problem),
    };
    let resource = match layout::resolve(ctx, &mut tx, principal, segments, false).await {
        Ok(Some(resource)) => resource,
        Ok(None) => return raw(StatusCode::NOT_FOUND),
        Err(problem) => return raw_problem(&problem),
    };
    let Some(node) = resource.node else {
        return raw(StatusCode::CONFLICT);
    };
    let id = match nodes::node_id(&node.id) {
        Ok(id) => id,
        Err(problem) => return raw_problem(&problem),
    };
    let chain = match trash::lock_trash_target(&mut tx, id).await {
        Ok(chain) => chain,
        Err(problem) => return raw_problem(&problem),
    };
    let submitted = match dav_if.evaluate(ctx, &mut tx, principal).await {
        Ok(tokens) => tokens,
        Err(p) => return raw_problem(&p),
    };
    if let Err(problem) = trash::trash_in(
        ctx,
        &mut tx,
        principal,
        &chain,
        Some(&conditions.if_match),
        Some(&submitted),
    )
    .await
    {
        return raw_problem(&problem);
    }
    match tx.commit().await {
        Ok(()) => raw(StatusCode::NO_CONTENT),
        Err(problem) => raw_problem(&problem),
    }
}

/// Moves one node to a same-host DAV destination, optionally replacing its target.
pub(super) async fn move_node(
    ctx: &ModuleCtx,
    principal: &Principal,
    origin: Option<&http::Uri>,
    headers: &HeaderMap,
    segments: &[String],
    conditions: &Conditions,
    dav_if: &DavIf,
) -> Response {
    transfer(
        ctx,
        principal,
        origin,
        headers,
        segments,
        Some(&conditions.if_match),
        dav_if,
    )
    .await
}

/// Copies one node to a same-host DAV destination, refusing trees above 10,000 nodes.
pub(super) async fn copy_node(
    ctx: &ModuleCtx,
    principal: &Principal,
    origin: Option<&http::Uri>,
    headers: &HeaderMap,
    segments: &[String],
    dav_if: &DavIf,
) -> Response {
    transfer(ctx, principal, origin, headers, segments, None, dav_if).await
}

async fn transfer(
    ctx: &ModuleCtx,
    principal: &Principal,
    origin: Option<&http::Uri>,
    headers: &HeaderMap,
    source_segments: &[String],
    if_match: Option<&stube_sdk::IfMatch>,
    dav_if: &DavIf,
) -> Response {
    let Some(destination_header) = headers.get("destination").and_then(|v| v.to_str().ok()) else {
        return raw(StatusCode::BAD_REQUEST);
    };
    let Some(origin) = origin else {
        return raw(StatusCode::BAD_REQUEST);
    };
    let destination = match stube_dav::parse_destination(destination_header, origin) {
        Ok(destination) => destination.0,
        Err(stube_dav::HeaderError::ForeignHost) => return raw(StatusCode::BAD_GATEWAY),
        Err(_) => return raw(StatusCode::BAD_REQUEST),
    };
    let Some(destination_segments) = super::segments(destination.path()) else {
        return raw(StatusCode::BAD_REQUEST);
    };
    let Some((name, _parent_segments)) = destination_segments.split_last() else {
        return raw(StatusCode::CONFLICT);
    };
    if Name::parse(name, "/name").is_err() {
        return raw(StatusCode::BAD_REQUEST);
    }
    let overwrite = match headers.get("overwrite").and_then(|v| v.to_str().ok()) {
        Some(value) => match stube_dav::parse_overwrite(Some(value)) {
            Ok(value) => value,
            Err(_) => return raw(StatusCode::BAD_REQUEST),
        },
        None => stube_dav::Overwrite::Yes,
    };
    let scope = match TxScope::from_principal(principal) {
        Ok(scope) => scope,
        Err(problem) => return raw_problem(&problem),
    };
    let mut options = TransferOptions {
        if_match,
        overwrite,
        dav_if,
        staged: None,
    };
    let staged = if if_match.is_none() {
        match stage_source(
            ctx,
            &scope,
            principal,
            source_segments,
            &destination_segments,
            options,
        )
        .await
        {
            Ok(staged) => staged,
            Err(response) => return response,
        }
    } else {
        None
    };
    options.staged = staged.as_ref();
    let tx = match ctx.begin(&scope).await {
        Ok(tx) => tx,
        Err(problem) => return raw_problem(&problem),
    };
    transfer_in(
        ctx,
        tx,
        principal,
        source_segments,
        &destination_segments,
        destination.path(),
        options,
    )
    .await
}

/// Reads the mounted file a copy starts from, before the transaction that writes the copy
/// and only when that would be allowed; `None` for any other source.
async fn stage_source(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    source_segments: &[String],
    destination_segments: &[String],
    options: TransferOptions<'_>,
) -> Result<Option<copy::Staged>, Response> {
    let mut tx = ctx.begin(scope).await.map_err(|p| raw_problem(&p))?;
    let target = resolve_transfer(
        ctx,
        &mut tx,
        principal,
        source_segments,
        destination_segments,
        false,
    )
    .await?;
    let taken = target
        .destination_resource
        .is_some_and(|r| r.node.is_some());
    if taken && options.overwrite == stube_dav::Overwrite::No {
        return Err(raw(StatusCode::PRECONDITION_FAILED));
    }
    let (source, parent) = (target.source_id, target.parent);
    check_transfer_locks(ctx, &mut tx, principal, parent, source, options)
        .await
        .map_err(|p| raw_problem(&p))?;
    copy::stage_dav(ctx, tx, scope, principal, source, parent)
        .await
        .map_err(|p| raw_problem(&p))
}

async fn transfer_in(
    ctx: &ModuleCtx,
    mut tx: HouseholdTx,
    principal: &Principal,
    source_segments: &[String],
    destination_segments: &[String],
    destination_href: &str,
    options: TransferOptions<'_>,
) -> Response {
    let Some((name, _)) = destination_segments.split_last() else {
        return raw(StatusCode::CONFLICT);
    };
    let TransferTarget {
        source_id,
        parent,
        destination_resource,
        move_rows,
    } = match resolve_transfer(
        ctx,
        &mut tx,
        principal,
        source_segments,
        destination_segments,
        options.if_match.is_some(),
    )
    .await
    {
        Ok(resolved) => resolved,
        Err(response) => return response,
    };
    let replaced = destination_resource
        .as_ref()
        .and_then(|r| r.node.as_ref())
        .and_then(|n| nodes::node_id(&n.id).ok());
    let replacing = replaced.is_some_and(|id| id != source_id);
    if replacing && options.overwrite == stube_dav::Overwrite::No {
        return raw(StatusCode::PRECONDITION_FAILED);
    }
    let submitted =
        match check_transfer_locks(ctx, &mut tx, principal, parent, source_id, options).await {
            Ok(tokens) => tokens,
            Err(p) => return raw_problem(&p),
        };
    if options.if_match.is_none()
        && let Err(response) = check_dav_copy_limit(&mut tx, source_id).await
    {
        return response;
    }
    if options.if_match.is_some()
        && let Some(replaced) = replaced
        && let Err(problem) =
            crate::history::follow_rename(ctx, &mut tx, principal, replaced, source_id).await
    {
        return raw_problem(&problem);
    }
    if let Err(response) = trash_replaced_target(
        ctx,
        &mut tx,
        principal,
        destination_resource,
        source_id,
        &submitted,
    )
    .await
    {
        return response;
    }
    let copy_payload = if let Some(if_match) = options.if_match {
        let place = (parent, name.as_str());
        if let Err(problem) = move_into(
            ctx, &mut tx, principal, source_id, if_match, place, move_rows,
        )
        .await
        {
            return raw_problem(&problem);
        }
        None
    } else {
        match copy_into(
            ctx,
            &mut tx,
            principal,
            source_id,
            parent,
            name,
            replaced,
            options.staged,
        )
        .await
        {
            Ok(payload) => payload,
            Err(response) => return response,
        }
    };
    if let Err(problem) = tx.commit().await {
        return raw_problem(&problem);
    }
    if let Some(payload) = copy_payload
        && let Err(response) = run_dav_copy(ctx, principal, &payload, destination_href).await
    {
        return response;
    }
    raw(if replacing {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::CREATED
    })
}

async fn move_into(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    source: Uuid,
    if_match: &stube_sdk::IfMatch,
    (parent, name): (Uuid, &str),
    rows: Option<nodes::MoveRows>,
) -> Result<(), Problem> {
    let change = nodes::PatchNode {
        name: Some(name.to_owned()),
        parent: Some(global_id(Kind::Folder, parent)),
        on_conflict: OnConflict::Fail,
    };
    nodes::patch_in(ctx, tx, principal, source, Some(if_match), change, rows)
        .await
        .map(drop)
}

#[expect(
    clippy::too_many_arguments,
    reason = "the caller's transaction and rights, both places, and the bytes"
)]
async fn copy_into(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    source: Uuid,
    parent: Uuid,
    name: &str,
    replaced: Option<Uuid>,
    staged: Option<&copy::Staged>,
) -> Result<Option<copy::CopyPayload>, Response> {
    let plan = copy::prepare_dav_in(ctx, tx, principal, source, parent, name)
        .await
        .map_err(|problem| {
            if problem.type_uri() == "urn:stube:problem:files:copy-too-large" {
                copy_too_large()
            } else {
                raw_problem(&problem)
            }
        })?;
    let bytes = staged.map(copy::Staged::hash);
    // Before the copy takes the content of `source`, or the two are locked one by one.
    if let Some(replaced) = replaced
        && plan.is_file()
    {
        crate::history::lock_for_handover(ctx, tx, principal, replaced, source, bytes)
            .await
            .map_err(|problem| raw_problem(&problem))?;
    }
    let (copy, payload) = copy::copy_dav_in(ctx, tx, principal, plan, staged)
        .await
        .map_err(|problem| raw_problem(&problem))?;
    // A copy over a note takes its saves, as a move does.
    if let Some(replaced) = replaced {
        crate::history::follow_rename(ctx, tx, principal, replaced, copy)
            .await
            .map_err(|problem| raw_problem(&problem))?;
    }
    Ok(payload)
}

async fn check_transfer_locks(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    parent: Uuid,
    source: Uuid,
    options: TransferOptions<'_>,
) -> Result<Submitted, Problem> {
    let submitted = options.dav_if.evaluate(ctx, tx, principal).await?;
    locks::check_write_access(tx, principal, parent, Some(&submitted)).await?;
    if options.if_match.is_some() {
        locks::check_subtree(tx, principal, source, Some(&submitted)).await?;
        if let Some(chain) = crate::tree::Chain::load(tx, source).await?
            && let Some(parent) = chain.node().parent
        {
            locks::check_write_access(tx, principal, parent, Some(&submitted)).await?;
        }
    }
    Ok(submitted)
}

async fn trash_replaced_target(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    resource: Option<layout::Resource>,
    source_id: Uuid,
    tokens: &Submitted,
) -> Result<(), Response> {
    let Some(node) = resource.and_then(|resource| resource.node) else {
        return Ok(());
    };
    let id = nodes::node_id(&node.id).map_err(|problem| raw_problem(&problem))?;
    if id != source_id {
        let chain = trash::lock_trash_target(tx, id)
            .await
            .map_err(|problem| raw_problem(&problem))?;
        trash::trash_in(ctx, tx, principal, &chain, None, Some(tokens))
            .await
            .map_err(|problem| raw_problem(&problem))?;
    }
    Ok(())
}

async fn check_dav_copy_limit(tx: &mut HouseholdTx, source_id: Uuid) -> Result<(), Response> {
    copy::check_dav_limit(tx, source_id)
        .await
        .map_err(|problem| {
            if problem.type_uri() == "urn:stube:problem:files:copy-too-large" {
                copy_too_large()
            } else {
                raw_problem(&problem)
            }
        })
}

async fn run_dav_copy(
    ctx: &ModuleCtx,
    principal: &Principal,
    payload: &copy::CopyPayload,
    href: &str,
) -> Result<(), Response> {
    let scope = TxScope::from_principal(principal)
        .map_err(|problem| copy_partial_failure(href, problem.status()))?;
    loop {
        match copy::step(ctx, &scope, payload).await {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(problem) => return Err(copy_partial_failure(href, problem.status())),
        }
    }
}

struct TransferTarget {
    source_id: Uuid,
    parent: Uuid,
    destination_resource: Option<layout::Resource>,
    move_rows: Option<nodes::MoveRows>,
}

async fn resolve_transfer(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    source_segments: &[String],
    destination_segments: &[String],
    moving: bool,
) -> Result<TransferTarget, Response> {
    let source = layout::resolve(ctx, tx, principal, source_segments, false)
        .await
        .map_err(|problem| raw_problem(&problem))?
        .ok_or_else(|| raw(StatusCode::NOT_FOUND))?;
    let Some(source_node) = source.node else {
        return Err(raw(StatusCode::CONFLICT));
    };
    let source_id = nodes::node_id(&source_node.id).map_err(|problem| raw_problem(&problem))?;
    let Some((_, parent_segments)) = destination_segments.split_last() else {
        return Err(raw(StatusCode::CONFLICT));
    };
    let parent = resolve_folder(ctx, tx, principal, parent_segments).await?;
    let move_rows = if moving {
        Some(
            nodes::lock_move(tx, source_id, Some(parent))
                .await
                .map_err(|p| raw_problem(&p))?,
        )
    } else {
        locks::lock_node(tx, parent)
            .await
            .map_err(|p| raw_problem(&p))?;
        None
    };
    let destination_resource = layout::resolve(ctx, tx, principal, destination_segments, false)
        .await
        .map_err(|problem| raw_problem(&problem))?;
    Ok(TransferTarget {
        source_id,
        parent,
        destination_resource,
        move_rows,
    })
}

fn copy_too_large() -> Response {
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:error xmlns:D=\"DAV:\" xmlns:S=\"{}\"><S:copy-too-large/></D:error>",
        super::STUBE_NS
    );
    xml(StatusCode::FORBIDDEN, body)
}

fn copy_partial_failure(href: &str, status: StatusCode) -> Response {
    let mut document = Multistatus::new();
    document.push(DavResponse::status(href, status));
    xml(StatusCode::MULTI_STATUS, document.render())
}

async fn resolve_folder(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    segments: &[String],
) -> Result<Uuid, Response> {
    let resource = layout::resolve(ctx, tx, principal, segments, false)
        .await
        .map_err(|problem| raw_problem(&problem))?
        .ok_or_else(|| raw(StatusCode::CONFLICT))?;
    let Some(node) = resource.node else {
        return Err(raw(StatusCode::CONFLICT));
    };
    if node.kind != "folder" {
        return Err(raw(StatusCode::CONFLICT));
    }
    nodes::node_id(&node.id).map_err(|problem| raw_problem(&problem))
}

/// Applies bounded dead-property changes and returns per-property status.
pub(super) async fn proppatch(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    dav_if: &DavIf,
    body: &[u8],
) -> Response {
    let patch = match stube_dav::parse_proppatch(body) {
        Ok(patch) if patch.ops.len() <= 64 => patch,
        _ => return raw(StatusCode::BAD_REQUEST),
    };
    let scope = match TxScope::from_principal(principal) {
        Ok(scope) => scope,
        Err(problem) => return raw_problem(&problem),
    };
    let mut tx = match ctx.begin(&scope).await {
        Ok(tx) => tx,
        Err(problem) => return raw_problem(&problem),
    };
    let resource = match layout::resolve(ctx, &mut tx, principal, segments, false).await {
        Ok(Some(resource)) => resource,
        Ok(None) => return raw(StatusCode::NOT_FOUND),
        Err(problem) => return raw_problem(&problem),
    };
    let Some(node) = resource.node else {
        return raw(StatusCode::CONFLICT);
    };
    let id = match nodes::node_id(&node.id) {
        Ok(id) => id,
        Err(problem) => return raw_problem(&problem),
    };
    let kind = if node.kind == "folder" {
        Kind::Folder
    } else {
        Kind::File
    };
    let authz = match ctx.authz() {
        Ok(authz) => authz,
        Err(problem) => return raw_problem(&problem),
    };
    if let Err(problem) = nodes::allow(
        authz,
        &mut tx,
        principal,
        "edit",
        ObjectRef::new(kind.type_name(), id),
    )
    .await
    {
        return raw_problem(&problem);
    }
    let submitted = match dav_if.evaluate(ctx, &mut tx, principal).await {
        Ok(tokens) => tokens,
        Err(p) => return raw_problem(&p),
    };
    if let Err(p) = locks::check_write_access(&mut tx, principal, id, Some(&submitted)).await {
        return raw_problem(&p);
    }
    let mut ok = Vec::new();
    let mut forbidden = Vec::new();
    for op in patch.ops {
        let (name, value) = match op {
            PropPatchOp::Set { name, value } => (name, Some(value.0)),
            PropPatchOp::Remove { name } => (name, None),
        };
        if super::propfind::is_live_property(&name) {
            forbidden.push(Property::empty(name));
            continue;
        }
        if value.as_ref().is_some_and(|value| value.len() > 4096) {
            return raw(StatusCode::BAD_REQUEST);
        }
        let result = if let Some(value) = value {
            sqlx::query(
                "INSERT INTO m_files.dav_props (household_id, node_id, namespace, name, value) \
                 VALUES (core.current_household(), $1, $2, $3, $4) \
                 ON CONFLICT (household_id, node_id, namespace, name) DO UPDATE SET value = EXCLUDED.value",
            )
            .bind(id).bind(&name.namespace).bind(&name.name).bind(value).execute(tx.conn()).await
        } else {
            sqlx::query("DELETE FROM m_files.dav_props WHERE household_id = core.current_household() AND node_id = $1 AND namespace = $2 AND name = $3")
                .bind(id).bind(&name.namespace).bind(&name.name).execute(tx.conn()).await
        };
        if let Err(error) = result {
            return raw_problem(&Problem::internal(&error));
        }
        ok.push(Property::empty(name));
    }
    if let Err(problem) = tx.commit().await {
        return raw_problem(&problem);
    }
    let mut stats = Vec::new();
    if !ok.is_empty() {
        stats.push(PropStat::ok(ok));
    }
    if !forbidden.is_empty() {
        stats.push(PropStat::failed(StatusCode::FORBIDDEN, forbidden));
    }
    let mut response = Multistatus::new();
    response.push(DavResponse::props(resource.href, stats));
    xml(StatusCode::MULTI_STATUS, response.render())
}

/// Resolves an existing visible folder from the DAV layout to its module-local ID.
async fn parent_id(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    missing: StatusCode,
) -> Result<Uuid, Response> {
    let scope = TxScope::from_principal(principal).map_err(|problem| raw_problem(&problem))?;
    let mut tx = ctx
        .begin(&scope)
        .await
        .map_err(|problem| raw_problem(&problem))?;
    let resource = layout::resolve(ctx, &mut tx, principal, segments, false)
        .await
        .map_err(|problem| raw_problem(&problem))?
        .ok_or_else(|| raw(missing))?;
    let Some(node) = resource.node else {
        return Err(raw(missing));
    };
    if node.kind != "folder" {
        return Err(raw(StatusCode::CONFLICT));
    }
    let id = nodes::node_id(&node.id).map_err(|problem| raw_problem(&problem))?;
    tx.commit().await.map_err(|problem| raw_problem(&problem))?;
    Ok(id)
}

/// A raw `WebDAV` error response.
fn raw_problem(problem: &Problem) -> Response {
    let mut response = raw(problem.status());
    if problem.status() == StatusCode::METHOD_NOT_ALLOWED {
        response.headers_mut().insert(
            http::header::ALLOW,
            HeaderValue::from_static(
                "OPTIONS, PROPFIND, GET, HEAD, PUT, MKCOL, DELETE, COPY, MOVE, PROPPATCH",
            ),
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use futures_util::stream;

    use super::*;

    const IDLE: Duration = Duration::from_secs(60);

    /// `chunks` one-byte chunks, `every` apart, then nothing forever.
    fn drip(chunks: u32, every: Duration) -> ByteStream {
        let sent = stream::iter(0..chunks).then(move |_| async move {
            tokio::time::sleep(every).await;
            Ok(bytes::Bytes::from_static(b"x"))
        });
        Box::pin(sent.chain(stream::pending()))
    }

    /// How many chunks pass, and after how long the body fails.
    async fn run(body: ByteStream, total: Duration) -> (usize, u64) {
        let started = Instant::now();
        let stalled = Arc::new(AtomicBool::new(false));
        let mut body = bounded(body, IDLE, total, Arc::clone(&stalled));
        let mut passed = 0;
        while let Some(Ok(_)) = body.next().await {
            passed += 1;
        }
        assert!(stalled.load(Ordering::Relaxed));
        (passed, started.elapsed().as_secs())
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_body_ends_after_the_idle_limit() {
        let day = Duration::from_secs(86_400);
        assert_eq!(run(drip(0, IDLE), day).await, (0, 60));
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_but_steady_body_outlasts_the_request_time_limit() {
        let day = Duration::from_secs(86_400);
        let every = Duration::from_secs(45);
        // Ten chunks over 450 s, then silence.
        assert_eq!(run(drip(10, every), day).await, (10, 510));
    }

    #[tokio::test(start_paused = true)]
    async fn a_body_that_never_stops_ends_at_the_total_limit() {
        let every = Duration::from_secs(20);
        let total = Duration::from_secs(90);
        assert_eq!(run(drip(100, every), total).await, (4, 90));
    }
}

//! `WebDAV` write methods (Files tasks 22.1 to 22.3, design D13).

use axum::body::Body;
use axum::response::Response;
use futures_util::TryStreamExt;
use http::{HeaderMap, HeaderValue, StatusCode};
use stube_dav::{Multistatus, PropPatchOp, PropStat, Property, Response as DavResponse};
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::{HouseholdTx, ModuleCtx, Principal, Problem, TxScope};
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
    moving: bool,
    overwrite: stube_dav::Overwrite,
    dav_if: &'a DavIf,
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
    let stream = Box::pin(body.into_data_stream().map_err(std::io::Error::other));
    match uploads::write_dav(
        ctx,
        principal,
        uploads::WriteOptions {
            parent,
            name,
            media_type,
            on_conflict: OnConflict::Replace,
            if_match: Some(&conditions.if_match),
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
        Err(problem) => raw_problem(&problem),
    }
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
    let submitted = match dav_if.evaluate(ctx, &mut tx, principal).await {
        Ok(tokens) => tokens,
        Err(p) => return raw_problem(&p),
    };
    if let Err(problem) = trash::trash_in(
        ctx,
        &mut tx,
        principal,
        id,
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
    uri: &http::Uri,
    headers: &HeaderMap,
    segments: &[String],
    conditions: &Conditions,
    dav_if: &DavIf,
) -> Response {
    transfer(
        ctx,
        principal,
        uri,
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
    uri: &http::Uri,
    headers: &HeaderMap,
    segments: &[String],
    dav_if: &DavIf,
) -> Response {
    transfer(ctx, principal, uri, headers, segments, None, dav_if).await
}

async fn transfer(
    ctx: &ModuleCtx,
    principal: &Principal,
    uri: &http::Uri,
    headers: &HeaderMap,
    source_segments: &[String],
    if_match: Option<&stube_sdk::IfMatch>,
    dav_if: &DavIf,
) -> Response {
    let Some(destination_header) = headers.get("destination").and_then(|v| v.to_str().ok()) else {
        return raw(StatusCode::BAD_REQUEST);
    };
    let authority = uri.authority().map(ToString::to_string).or_else(|| {
        headers
            .get(http::header::HOST)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    });
    let Some(authority) = authority else {
        return raw(StatusCode::BAD_REQUEST);
    };
    let origin_text = format!("{}://{}", uri.scheme_str().unwrap_or("http"), authority);
    let Ok(origin) = origin_text.parse::<http::Uri>() else {
        return raw(StatusCode::BAD_REQUEST);
    };
    let destination = match stube_dav::parse_destination(destination_header, &origin) {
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
        TransferOptions {
            if_match,
            moving: if_match.is_some(),
            overwrite,
            dav_if,
        },
    )
    .await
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
    let TransferOptions {
        if_match,
        moving,
        overwrite,
        ..
    } = options;
    let Some((name, _)) = destination_segments.split_last() else {
        return raw(StatusCode::CONFLICT);
    };
    let (source_id, parent, destination_resource) = match resolve_transfer(
        ctx,
        &mut tx,
        principal,
        source_segments,
        destination_segments,
    )
    .await
    {
        Ok(resolved) => resolved,
        Err(response) => return response,
    };
    let replacing = destination_resource
        .as_ref()
        .and_then(|r| r.node.as_ref())
        .and_then(|n| nodes::node_id(&n.id).ok())
        .is_some_and(|id| id != source_id);
    if replacing && overwrite == stube_dav::Overwrite::No {
        return raw(StatusCode::PRECONDITION_FAILED);
    }
    let submitted =
        match check_transfer_locks(ctx, &mut tx, principal, parent, source_id, options).await {
            Ok(tokens) => tokens,
            Err(p) => return raw_problem(&p),
        };
    if !moving && let Err(response) = check_dav_copy_limit(&mut tx, source_id).await {
        return response;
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
    let copy_payload = if moving {
        let Some(if_match) = if_match else {
            return raw(StatusCode::INTERNAL_SERVER_ERROR);
        };
        if let Err(problem) = nodes::patch_in(
            ctx,
            &mut tx,
            principal,
            source_id,
            if_match,
            nodes::PatchNode {
                name: Some(name.clone()),
                parent: Some(global_id(Kind::Folder, parent)),
                on_conflict: OnConflict::Fail,
            },
        )
        .await
        {
            return raw_problem(&problem);
        }
        None
    } else {
        let plan =
            match copy::prepare_dav_in(ctx, &mut tx, principal, source_id, parent, name).await {
                Ok(plan) => plan,
                Err(problem) => {
                    return if problem.type_uri() == "urn:stube:problem:files:copy-too-large" {
                        copy_too_large()
                    } else {
                        raw_problem(&problem)
                    };
                }
            };
        match copy::copy_dav_in(ctx, &mut tx, principal, plan).await {
            Ok(payload) => payload,
            Err(problem) => return raw_problem(&problem),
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
    if options.moving {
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
        trash::trash_in(ctx, tx, principal, id, None, Some(tokens))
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

async fn resolve_transfer(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    source_segments: &[String],
    destination_segments: &[String],
) -> Result<(Uuid, Uuid, Option<layout::Resource>), Response> {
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
    locks::lock_node(tx, parent)
        .await
        .map_err(|p| raw_problem(&p))?;
    let destination_resource = layout::resolve(ctx, tx, principal, destination_segments, false)
        .await
        .map_err(|problem| raw_problem(&problem))?;
    Ok((source_id, parent, destination_resource))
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

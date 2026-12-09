//! `PUT` and `MKCOL` (Files task 22.1, design D13).

use axum::body::Body;
use axum::response::Response;
use futures_util::TryStreamExt;
use http::{HeaderValue, StatusCode};
use stube_sdk::{ModuleCtx, Principal, Problem, TxScope};
use uuid::Uuid;

use crate::folders::NewFolder;
use crate::names::Name;
use crate::tree::{Kind, OnConflict, global_id};
use crate::{folders, uploads};

use super::{Conditions, layout, raw};

/// Writes one file through `Blobs::put` and applies entity-tag conditions before staging
/// and again in the transaction that attaches the new blob.
pub(super) async fn put(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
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
    match uploads::write_with_conditions(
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
pub(super) async fn mkcol(ctx: &ModuleCtx, principal: &Principal, segments: &[String]) -> Response {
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
    match folders::create(ctx, principal, request).await {
        Ok((status, _)) => raw(status),
        Err(problem) => raw_problem(&problem),
    }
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
    let id = crate::nodes::node_id(&node.id).map_err(|problem| raw_problem(&problem))?;
    tx.commit().await.map_err(|problem| raw_problem(&problem))?;
    Ok(id)
}

/// A raw `WebDAV` error response.
fn raw_problem(problem: &Problem) -> Response {
    let mut response = raw(problem.status());
    if problem.status() == StatusCode::METHOD_NOT_ALLOWED {
        response.headers_mut().insert(
            http::header::ALLOW,
            HeaderValue::from_static("OPTIONS, PROPFIND, GET, HEAD, PUT, MKCOL"),
        );
    }
    response
}

//! `GET` and `HEAD` over `WebDAV` (files task 21.3, design D13): the REST download path,
//! ranges and conditional requests included.

use axum::response::{IntoResponse, Response};
use http::header::{ALLOW, CONTENT_LENGTH, CONTENT_TYPE};
use http::{HeaderValue, StatusCode};
use stube_sdk::{ModuleCtx, Principal, Problem, TxScope};

use super::layout;
use super::raw;

/// The methods a collection supports in this group.
const COLLECTION_METHODS: &str = "OPTIONS, PROPFIND";

/// Serves `GET` or `HEAD` on `segments` through [`crate::download::download`].
pub(super) async fn handle(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    headers: &http::HeaderMap,
    conditions: &super::Conditions,
    head: bool,
) -> Response {
    let Ok(scope) = TxScope::from_principal(principal) else {
        return raw(StatusCode::FORBIDDEN);
    };
    let mut tx = match ctx.begin(&scope).await {
        Ok(tx) => tx,
        Err(problem) => return raw_problem(&problem),
    };
    // A download never needs the children.
    let resource = match layout::resolve(ctx, &mut tx, principal, segments, false).await {
        Ok(Some(resource)) => resource,
        Ok(None) => return raw(StatusCode::NOT_FOUND),
        Err(problem) => return raw_problem(&problem),
    };
    let Some(node) = resource.node else {
        return raw(StatusCode::NOT_FOUND);
    };
    if node.kind != "file" {
        // A collection has no content; say which methods it does support.
        let mut response = raw(StatusCode::METHOD_NOT_ALLOWED);
        response
            .headers_mut()
            .insert(ALLOW, HeaderValue::from_static(COLLECTION_METHODS));
        return response;
    }
    let Some(id) = node
        .id
        .rsplit(':')
        .next()
        .and_then(|raw| uuid::Uuid::parse_str(raw).ok())
    else {
        return raw(StatusCode::NOT_FOUND);
    };
    if tx.commit().await.is_err() {
        return raw(StatusCode::INTERNAL_SERVER_ERROR);
    }
    match crate::download::download(
        ctx,
        principal,
        id,
        &crate::download::DownloadQuery::default(),
        headers,
        &conditions.if_match,
        &conditions.if_none_match,
    )
    .await
    {
        Ok(response) => {
            if head {
                let (parts, _) = response.into_parts();
                return Response::from_parts(parts, axum::body::Body::empty());
            }
            response
        }
        Err(problem) => raw_problem(&problem),
    }
}

/// The raw status of a problem a download answers, with the protocol headers it carries
/// (a `416` keeps `Content-Range: bytes */<size>`) and no problem body.
fn raw_problem(problem: &Problem) -> Response {
    let status = status_of(problem);
    let mut response = problem.clone().into_response();
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.remove(CONTENT_TYPE);
    headers.remove(CONTENT_LENGTH);
    *response.body_mut() = axum::body::Body::empty();
    response
}

/// The raw status of a problem a download answers.
fn status_of(problem: &Problem) -> StatusCode {
    match problem.type_uri() {
        "urn:stube:problem:not-found" => StatusCode::NOT_FOUND,
        "urn:stube:problem:precondition-failed" => StatusCode::PRECONDITION_FAILED,
        "urn:stube:problem:blobs:range-not-satisfiable" => StatusCode::RANGE_NOT_SATISFIABLE,
        "urn:stube:problem:household-required" => StatusCode::FORBIDDEN,
        _ => problem.status(),
    }
}

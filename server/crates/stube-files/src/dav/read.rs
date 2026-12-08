//! `GET` and `HEAD` over `WebDAV` (files task 21.3, design D13): the REST download path,
//! ranges and conditional requests included.

use http::StatusCode;
use stube_sdk::{ModuleCtx, Principal, Problem, TxScope};

use super::layout;
use super::raw;

/// Serves `GET` or `HEAD` on `segments` through [`crate::download::download`].
pub(super) async fn handle(
    ctx: &ModuleCtx,
    principal: &Principal,
    segments: &[String],
    headers: &http::HeaderMap,
    conditions: &super::Conditions,
    head: bool,
) -> axum::response::Response {
    let Ok(scope) = TxScope::from_principal(principal) else {
        return raw(StatusCode::FORBIDDEN);
    };
    let mut tx = match ctx.begin(&scope).await {
        Ok(tx) => tx,
        Err(problem) => return raw(status_of(&problem)),
    };
    let resource = match layout::resolve(ctx, &mut tx, principal, segments).await {
        Ok(Some(resource)) => resource,
        Ok(None) => {
            tracing::warn!("dav resolve none");
            return raw(StatusCode::NOT_FOUND);
        }
        Err(problem) => return raw(status_of(&problem)),
    };
    let Some(node) = resource.node.filter(|node| node.kind == "file") else {
        // A collection has no content; `GET` on one is not a download.
        return raw(StatusCode::METHOD_NOT_ALLOWED);
    };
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
                return axum::response::Response::from_parts(parts, axum::body::Body::empty());
            }
            response
        }
        Err(problem) => raw(status_of(&problem)),
    }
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

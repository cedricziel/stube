//! `GET /files/{id}/thumbnail`: the preview of a picture or a PDF on a screen, small for a
//! list or a grid (change `shared-thumbnails`, design D7) and with `?size=large` for one
//! picture (change `files-open-known-types`, design D5).
//!
//! The client names a file, never a hash. Every request runs the content route's `view`
//! check and then asks the core for the file's current content, so a `?v=` only makes the
//! URL change with the content.
//!
//! MCP parity exemption: a picture for a screen says nothing to an agent, which reads the
//! file with `files_read`. `ParityExemption` names a tool without a route, so it cannot
//! record this.

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{CONTENT_TYPE, ETAG, RETRY_AFTER};
use http::{HeaderValue, Method, StatusCode};
use serde::Deserialize;
use stube_sdk::authz::ObjectRef;
use stube_sdk::conditional::{ETag, IfNoneMatch, IfNoneMatchFailed};
use stube_sdk::openapi::openapi::Type;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::scope::TxScope;
use stube_sdk::thumbnails::{Thumbnail, ThumbnailSize};
use stube_sdk::{
    CoreProblem, FieldError, ModuleCtx, Principal, PrincipalKind, Problem, RouteMeta, RouteSpec,
};
use uuid::Uuid;

use crate::download::{live_file, owner_of, safety};
use crate::versions::query;

/// How long a client waits before it asks for a preview that is being made.
const RETRY: HeaderValue = HeaderValue::from_static("3");

/// The query of a preview.
#[derive(Debug, Deserialize)]
struct ThumbnailQuery {
    /// `large`, or absent for the small preview.
    size: Option<String>,
}

impl ThumbnailQuery {
    fn wanted(&self) -> Result<ThumbnailSize, Problem> {
        match self.size.as_deref() {
            None => Ok(ThumbnailSize::Small),
            Some("large") => Ok(ThumbnailSize::Large),
            Some(_) => Err(Problem::validation([FieldError::new(
                "/size",
                "expected `large` or nothing",
            )])),
        }
    }
}

async fn thumbnail_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(id): Path<Uuid>,
    Query(query): Query<ThumbnailQuery>,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    // Previews are for signed-in members: a link visitor gets none and queues none.
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let scope = TxScope::from_principal(&principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let file = live_file(&mut tx, id).await?;
    let allowed = ctx
        .authz()?
        .check(
            &mut tx,
            &principal,
            "view",
            &ObjectRef::new("files/file", id),
        )
        .await?;
    tx.rollback().await?;
    if !allowed {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    // After the check: whoever cannot see the file gets `404`, never `400`.
    let size = query.wanted()?;
    // A file in a mounted folder has no content the core keeps.
    let Some((hash, media_type)) = file else {
        return Err(no_preview());
    };
    let thumbnail = ctx
        .thumbnails()
        .map_err(|error| Problem::internal(&error))?
        .request_sized(&scope, &owner_of(id)?, &hash, &media_type, size)
        .await
        .map_err(Problem::from)?;
    match thumbnail {
        Thumbnail::Ready { hash, data, .. } => {
            ready(&hash.to_string(), data.into(), &if_none_match)
        }
        Thumbnail::Pending => Ok((StatusCode::ACCEPTED, [(RETRY_AFTER, RETRY)]).into_response()),
        _ => Err(no_preview()),
    }
}

fn ready(hash: &str, data: Body, if_none_match: &IfNoneMatch) -> Result<Response, Problem> {
    let tag = ETag::new(hash).ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    let mut answer = match if_none_match.check(&tag) {
        Ok(()) => {
            let mut answer = Response::new(data);
            let target = answer.headers_mut();
            target.insert(CONTENT_TYPE, HeaderValue::from_static("image/webp"));
            target.insert(ETAG, tag.header_value());
            answer
        }
        Err(IfNoneMatchFailed::NotModified(not_modified)) => not_modified.into_response(),
        Err(IfNoneMatchFailed::PreconditionFailed(problem)) => return Err(problem),
    };
    safety(answer.headers_mut());
    Ok(answer)
}

/// The answer for a type without previews, a mounted file and a remembered failure.
fn no_preview() -> Problem {
    Problem::module(
        crate::MODULE_ID,
        "no-preview",
        StatusCode::NOT_FOUND,
        "There is no preview of this file",
    )
}

/// The preview route of `/api/files/v1`.
pub(crate) fn routes() -> Vec<RouteSpec> {
    let op = OperationBuilder::new()
        .operation_id(Some("fileThumbnail"))
        .tag("files")
        .parameter(query(
            "size",
            Type::String,
            "`large` for at most 2048 pixels on the longer side; 512 when absent",
        ))
        .build();
    let meta = RouteMeta::rest(&Method::GET);
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/files/{id}/thumbnail",
            get(thumbnail_route),
            op,
        )
        .with_meta(meta),
    ]
}

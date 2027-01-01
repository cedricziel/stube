//! `GET /files/{id}/thumbnail`: the preview of a picture, a PDF or a video, small for a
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

use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{CONTENT_TYPE, ETAG, RETRY_AFTER};
use http::{HeaderValue, Method, StatusCode};
use serde::Deserialize;
use stube_sdk::authz::ObjectRef;
use stube_sdk::conditional::{ETag, IfNoneMatch, IfNoneMatchFailed};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::Response as ApiResponse;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::scope::TxScope;
use stube_sdk::thumbnails::{Thumbnail, ThumbnailSize};
use stube_sdk::{
    CoreProblem, FieldError, ModuleCtx, Principal, PrincipalKind, Problem, RouteMeta, RouteSpec,
};
use tokio::time::Instant;
use uuid::Uuid;

use crate::describe::{bytes, query, request_header, with_header};
use crate::download::{live_file, owner_of, safety};
use crate::scan::problem_response;

/// How long a client waits before it asks for a preview that is being made.
const RETRY: HeaderValue = HeaderValue::from_static("3");

/// A refusal to a link's visitor takes this long, or a multiple of it: a file that is nowhere is
/// refused before its access is checked, and the time would tell.
const REFUSAL: Duration = Duration::from_millis(50);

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
    let asked = Instant::now();
    let answer = preview(&ctx, &principal, id, &query, &if_none_match).await;
    if answer.is_err() && principal.kind() == PrincipalKind::Link {
        tokio::time::sleep_until(even(asked, Instant::now())).await;
    }
    answer
}

async fn preview(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    query: &ThumbnailQuery,
    if_none_match: &IfNoneMatch,
) -> Result<Response, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let file = live_file(&mut tx, id).await?;
    let allowed = ctx
        .authz()?
        .check(
            &mut tx,
            principal,
            "view",
            &ObjectRef::new("files/file", id),
        )
        .await?;
    tx.rollback().await?;
    let guest = principal.kind() == PrincipalKind::Link;
    if !allowed || guest && !for_guests(query, file.as_ref().map(|(_, kind)| kind.as_str())) {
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
        Thumbnail::Ready { hash, data, .. } => ready(&hash.to_string(), data.into(), if_none_match),
        Thumbnail::Pending => Ok((StatusCode::ACCEPTED, [(RETRY_AFTER, RETRY)]).into_response()),
        _ => Err(no_preview()),
    }
}

/// The first multiple of [`REFUSAL`] after `asked` that is not before `now`.
fn even(asked: Instant, now: Instant) -> Instant {
    let steps = (now - asked)
        .as_micros()
        .div_ceil(REFUSAL.as_micros())
        .max(1);
    asked + REFUSAL * u32::try_from(steps).unwrap_or(u32::MAX)
}

/// What a link's visitor gets (design D7 of `files-open-known-types`): the small picture of a
/// photo for the list, and the large one of an iPhone photo, which few browsers draw. Everything
/// else stays a download. The stored type can be a guess from the file's name, so the core looks
/// into the file before it makes or gives a picture to a visitor.
fn for_guests(query: &ThumbnailQuery, media_type: Option<&str>) -> bool {
    let of_a_phone = matches!(media_type, Some("image/heic" | "image/heif"));
    match query.wanted() {
        Ok(ThumbnailSize::Large) => of_a_phone,
        Ok(ThumbnailSize::Small) => {
            of_a_phone
                || matches!(
                    media_type,
                    Some("image/jpeg" | "image/png" | "image/webp" | "image/gif" | "image/avif")
                )
        }
        _ => false,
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
        .description(Some(
            "A small picture of what a file shows: of a picture, a PDF or a video. A share \
             link gets only the small picture of a photo and the large one of a HEIC or HEIF \
             photo, decided by the file's content.",
        ))
        .tag("files")
        .parameter(query(
            "size",
            "`large` for at most 2048 pixels on the longer side; 512 when absent",
            String::schema(),
        ))
        .parameter(request_header(
            "If-None-Match",
            "The `ETag` the client holds",
        ))
        .response(
            "200",
            with_header(
                bytes("The preview", "image/webp"),
                "ETag",
                "The preview's version",
            ),
        )
        .response(
            "202",
            with_header(
                ApiResponse::new("The preview is being made"),
                "Retry-After",
                "Seconds to wait before asking again",
            ),
        )
        .response("304", ApiResponse::new("Nothing changed since that `ETag`"))
        .response(
            "404",
            problem_response("No such file, or `files:no-preview`: it gets no preview"),
        )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_refusal_is_evened_out_as_well() {
        let asked = Instant::now();
        for (took, answered) in [(0, 50), (7, 50), (50, 50), (51, 100), (120, 150)] {
            let now = asked + Duration::from_millis(took);
            assert_eq!(even(asked, now), asked + Duration::from_millis(answered));
        }
    }
}

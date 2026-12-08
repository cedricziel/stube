//! `GET` and `HEAD` over `WebDAV` (files task 21.3): implemented in a later commit.

use axum::response::Response;
use http::StatusCode;
use stube_sdk::{ModuleCtx, Principal};

/// Answers `501` until task 21.3 implements downloads.
pub(super) async fn handle(
    _ctx: &ModuleCtx,
    _principal: &Principal,
    _segments: &[String],
    _headers: &http::HeaderMap,
    _conditions: &super::Conditions,
    _head: bool,
) -> Response {
    super::raw(StatusCode::NOT_IMPLEMENTED)
}

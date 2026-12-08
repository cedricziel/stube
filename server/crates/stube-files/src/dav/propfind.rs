//! `PROPFIND` (files task 21.2): implemented in the next commit.

use axum::response::Response;
use http::StatusCode;
use stube_sdk::{ModuleCtx, Principal};

/// Answers `501` until task 21.2 implements `PROPFIND`.
pub(super) async fn handle(
    _ctx: &ModuleCtx,
    _principal: &Principal,
    _segments: &[String],
    _headers: &http::HeaderMap,
    _body: &[u8],
) -> Response {
    super::raw(StatusCode::NOT_IMPLEMENTED)
}

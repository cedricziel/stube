//! The OAuth 2.1 / `OpenID` Connect provider's protocol endpoints.

pub mod authorize;
pub mod cimd;
pub mod clients;
pub mod consent;
pub mod metadata;
pub mod redirect;
pub mod register;
pub mod scopes;
pub mod token;

use axum::response::{IntoResponse, Response};
use http::{HeaderValue, StatusCode, header};

/// A JSON response that must not be cached (RFC 6749 §5.1), with the
/// headers every OAuth endpoint sends.
pub(crate) fn no_store(status: StatusCode, body: &serde_json::Value) -> Response {
    (
        status,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (header::PRAGMA, HeaderValue::from_static("no-cache")),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        body.to_string(),
    )
        .into_response()
}

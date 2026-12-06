//! The request id (design §3, layer 1): every response carries `X-Request-Id`, echoing a
//! well-formed inbound value (1 to 128 visible ASCII characters) and otherwise a new
//! UUID v7. The request continues with the same header, so the trace layer inside records
//! it on the request's span.

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::Response;
use http::HeaderValue;
use http::header::HeaderName;

/// `X-Request-Id`.
pub const X_REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

/// Wraps `router` so every request and response carries a request id. Apply it
/// outermost, after every other layer, so fallbacks and rejections carry it too.
pub fn with_request_id(router: Router) -> Router {
    router.layer(middleware::from_fn(request_id))
}

/// Whether `value` may be echoed and logged: 1 to 128 visible ASCII characters.
pub fn acceptable_request_id(value: &HeaderValue) -> bool {
    let bytes = value.as_bytes();
    (1..=128).contains(&bytes.len()) && bytes.iter().all(|b| (0x21..=0x7e).contains(b))
}

async fn request_id(mut request: Request, next: Next) -> Response {
    let id = match request.headers().get(&X_REQUEST_ID) {
        Some(value) if acceptable_request_id(value) => value.clone(),
        _ => {
            let generated = uuid::Uuid::now_v7().to_string();
            // A hyphenated UUID is always a valid header value.
            HeaderValue::from_str(&generated).unwrap_or(HeaderValue::from_static("invalid"))
        }
    };
    request.headers_mut().insert(X_REQUEST_ID, id.clone());
    let mut response = next.run(request).await;
    response.headers_mut().insert(X_REQUEST_ID, id);
    response
}

#[cfg(test)]
mod tests {
    use axum::routing::get;
    use http::StatusCode;
    use stube_sdk::{CoreProblem, Problem};

    use super::*;
    use crate::testing::send;

    fn app() -> Router {
        with_request_id(
            Router::new()
                .route(
                    "/seen",
                    get(|request: Request| async move {
                        request.headers()[X_REQUEST_ID].to_str().unwrap().to_owned()
                    }),
                )
                .fallback(|| async { Problem::core(CoreProblem::NotFound) }),
        )
    }

    #[tokio::test]
    async fn response_carries_generated_uuidv7_request_id() {
        for inbound in [None, Some(""), Some("has space"), Some(&*"x".repeat(129))] {
            let headers: Vec<_> = inbound.iter().map(|v| ("x-request-id", *v)).collect();
            let (status, response, seen) = send(app(), "GET", "/seen", &headers).await;
            assert_eq!(status, StatusCode::OK);
            let id = response[X_REQUEST_ID].to_str().unwrap();
            let uuid = uuid::Uuid::parse_str(id).unwrap();
            assert_eq!(uuid.get_version_num(), 7, "{inbound:?}");
            assert_eq!(seen, id, "the handler sees the same id");
        }
    }

    #[tokio::test]
    async fn inbound_request_id_is_echoed_on_errors() {
        let (status, headers, _) =
            send(app(), "GET", "/missing", &[("x-request-id", "abc-123")]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(headers[X_REQUEST_ID], "abc-123");
        let (_, headers, seen) = send(app(), "GET", "/seen", &[("x-request-id", "abc-123")]).await;
        assert_eq!(
            (headers[X_REQUEST_ID].to_str().unwrap(), seen.as_str()),
            ("abc-123", "abc-123")
        );
    }
}

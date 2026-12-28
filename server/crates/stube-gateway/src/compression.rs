//! Response compression (design §3, layer 4; §9): zstd, br or gzip as the client
//! accepts, for bodies of 1 KiB and more that are not images or event streams. A strong
//! `ETag` on an encoded body becomes `"<tag>-<coding>"`, a distinct validator per
//! representation (RFC 9110 §8.8.3) that `IfMatch`/`IfNoneMatch` map back. A `HEAD`
//! response has an empty body by the time it gets here, so it is never encoded and keeps
//! the plain tag.

use axum::Router;
use axum::middleware;
use axum::response::Response;
use http::header::{CONTENT_ENCODING, ETAG};
use stube_sdk::{ETAG_CODINGS, ETag};
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{NotForContentType, Predicate, SizeAbove};

/// Bodies smaller than this are sent as they are.
const MIN_SIZE: u64 = 1024;

/// Wraps `router` with compression and the `ETag` coding suffix.
pub fn with_compression(router: Router) -> Router {
    // Media and archives are compressed already, and encoding them would drop
    // `Content-Length` and `Accept-Ranges`, so players could not seek.
    let predicate = SizeAbove::new(MIN_SIZE)
        .and(NotForContentType::GRPC)
        .and(NotForContentType::IMAGES)
        .and(NotForContentType::SSE)
        .and(NotForContentType::const_new("audio/"))
        .and(NotForContentType::const_new("video/"))
        .and(NotForContentType::const_new("application/octet-stream"))
        .and(NotForContentType::const_new("application/zip"));
    router
        // Only the codings in `stube_sdk::ETAG_CODINGS`, which the conditional headers map
        // back; deflate stays off.
        .layer(
            CompressionLayer::new()
                .no_deflate()
                .compress_when(predicate),
        )
        .layer(middleware::map_response(suffix_etag))
}

/// Appends the content coding to a strong `ETag` of an encoded response.
async fn suffix_etag(mut response: Response) -> Response {
    let Some(coding) = response
        .headers()
        .get(CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
    else {
        return response;
    };
    let coded = response
        .headers()
        .get(ETAG)
        .and_then(ETag::parse)
        // A handler that encoded its own body may already have sent a coded tag.
        .filter(|etag| {
            !ETAG_CODINGS
                .iter()
                .any(|c| etag.opaque().ends_with(&format!("-{c}")))
        })
        .and_then(|etag| etag.with_coding(coding));
    if let Some(coded) = coded {
        response.headers_mut().insert(ETAG, coded.header_value());
    }
    response
}

#[cfg(test)]
mod tests {
    use axum::routing::get;
    use http::StatusCode;
    use http::header::CONTENT_TYPE;

    use super::*;
    use crate::testing::send;

    fn app() -> Router {
        let large = "x".repeat(4096);
        with_compression(
            Router::new()
                .route(
                    "/json",
                    get(move || {
                        let body = format!("{{\"data\":\"{large}\"}}");
                        async move { (ETag::strong(8), [(CONTENT_TYPE, "application/json")], body) }
                    }),
                )
                .route(
                    "/events",
                    get(|| async {
                        (
                            [(CONTENT_TYPE, "text/event-stream")],
                            "data: x\n\n".repeat(400),
                        )
                    }),
                )
                .route(
                    "/1023",
                    get(|| async {
                        (
                            ETag::strong(3),
                            [(CONTENT_TYPE, "application/json")],
                            "x".repeat(1023),
                        )
                    }),
                )
                .route(
                    "/small",
                    get(|| async { (ETag::strong(3), [(CONTENT_TYPE, "application/json")], "{}") }),
                ),
        )
    }

    #[tokio::test]
    async fn gzip_applied_to_large_json_with_suffixed_etag() {
        let (status, headers, _) =
            send(app(), "GET", "/json", &[("accept-encoding", "gzip")]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_ENCODING], "gzip");
        assert_eq!(headers[ETAG], "\"8-gzip\"");

        let (_, headers, _) = send(app(), "GET", "/json", &[]).await;
        assert!(!headers.contains_key(CONTENT_ENCODING));
        assert_eq!(headers[ETAG], "\"8\"");
        let (_, headers, _) = send(app(), "GET", "/small", &[("accept-encoding", "gzip")]).await;
        assert!(!headers.contains_key(CONTENT_ENCODING));
        let (_, headers, _) = send(app(), "GET", "/1023", &[("accept-encoding", "gzip")]).await;
        assert!(!headers.contains_key(CONTENT_ENCODING));
        assert_eq!(headers[ETAG], "\"3\"");
    }

    #[tokio::test]
    async fn event_stream_not_compressed() {
        let (status, headers, _) = send(
            app(),
            "GET",
            "/events",
            &[("accept-encoding", "gzip, br, zstd")],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(!headers.contains_key(CONTENT_ENCODING));
    }
}

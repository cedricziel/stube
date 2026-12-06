//! Cross-origin requests (design §3, layer 3): `[server.cors]` lists the origins a
//! browser may call `/api/` from. Preflights are answered here, before authentication;
//! credentials mode stays off, since the API uses bearer tokens.

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::Response;
use http::header::{
    AUTHORIZATION, CONTENT_TYPE, ETAG, IF_MATCH, IF_NONE_MATCH, LINK, LOCATION, RETRY_AFTER,
};
use http::{HeaderName, HeaderValue, Method, StatusCode};
use serde::Deserialize;
use tower_http::cors::{AllowOrigin, CorsLayer};

/// The `[server.cors]` configuration section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CorsConfig {
    /// Origins (`scheme://host[:port]`) allowed to call `/api/`; none by default.
    pub allowed_origins: Vec<String>,
}

impl CorsConfig {
    /// The section path.
    pub const SECTION: &'static str = "server.cors";
    /// No key of this section is secret.
    pub const SECRET_KEYS: &'static [&'static str] = &[];
}

const ALLOWED_HEADERS: [HeaderName; 6] = [
    AUTHORIZATION,
    CONTENT_TYPE,
    HeaderName::from_static("idempotency-key"),
    IF_MATCH,
    IF_NONE_MATCH,
    HeaderName::from_static("x-request-id"),
];

const EXPOSED_HEADERS: [HeaderName; 10] = [
    ETAG,
    LOCATION,
    RETRY_AFTER,
    HeaderName::from_static("ratelimit"),
    HeaderName::from_static("ratelimit-policy"),
    HeaderName::from_static("idempotency-replayed"),
    HeaderName::from_static("x-request-id"),
    HeaderName::from_static("deprecation"),
    HeaderName::from_static("sunset"),
    LINK,
];

/// Wraps `router` with the CORS policy of `config`; only `/api/` paths and only the
/// listed origins get CORS headers.
pub fn with_cors(router: Router, config: &CorsConfig) -> Router {
    let origins: Vec<HeaderValue> = config
        .allowed_origins
        .iter()
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect();
    let allow_origin = AllowOrigin::predicate(move |origin, parts| {
        parts.uri.path().starts_with("/api/") && origins.contains(origin)
    });
    let cors = CorsLayer::new()
        .allow_origin(allow_origin)
        .allow_methods([
            Method::GET,
            Method::HEAD,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers(ALLOWED_HEADERS)
        .expose_headers(EXPOSED_HEADERS);
    router
        .layer(cors)
        .layer(middleware::from_fn(preflight_no_content))
}

/// A preflight the CORS layer answered is `204 No Content` (it has no body).
async fn preflight_no_content(request: Request, next: Next) -> Response {
    let preflight = request.method() == Method::OPTIONS
        && request
            .headers()
            .contains_key(http::header::ACCESS_CONTROL_REQUEST_METHOD);
    let mut response = next.run(request).await;
    if preflight
        && response.status() == StatusCode::OK
        && response
            .headers()
            .contains_key(http::header::ACCESS_CONTROL_ALLOW_ORIGIN)
    {
        *response.status_mut() = StatusCode::NO_CONTENT;
    }
    response
}

#[cfg(test)]
mod tests {
    use axum::routing::get;
    use http::header::{
        ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_EXPOSE_HEADERS,
    };
    use stube_sdk::{CoreProblem, Problem};

    use super::*;
    use crate::testing::send;

    /// `/api/v1/x` needs a token; nothing here supplies one.
    fn app() -> Router {
        let protected = Router::new().route(
            "/api/v1/x",
            get(|| async { Problem::core(CoreProblem::Unauthenticated) }),
        );
        with_cors(
            protected,
            &CorsConfig {
                allowed_origins: vec!["https://app.example".to_owned()],
            },
        )
    }

    fn preflight(headers: &str) -> Vec<(&'static str, String)> {
        vec![
            ("origin", "https://app.example".to_owned()),
            ("access-control-request-method", "POST".to_owned()),
            ("access-control-request-headers", headers.to_owned()),
        ]
    }

    async fn send_owned(
        method: &str,
        path: &str,
        headers: &[(&'static str, String)],
    ) -> (StatusCode, http::HeaderMap) {
        let headers: Vec<(&str, &str)> = headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
        let (status, headers, _) = send(app(), method, path, &headers).await;
        (status, headers)
    }

    #[tokio::test]
    async fn preflight_from_allowed_origin_needs_no_token() {
        let (status, headers) =
            send_owned("OPTIONS", "/api/v1/x", &preflight("authorization")).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(headers[ACCESS_CONTROL_ALLOW_ORIGIN], "https://app.example");
    }

    #[tokio::test]
    async fn preflight_allows_if_match_and_idempotency_key() {
        let (_, headers) = send_owned(
            "OPTIONS",
            "/api/v1/x",
            &preflight("authorization, idempotency-key, if-match"),
        )
        .await;
        let allowed = headers[ACCESS_CONTROL_ALLOW_HEADERS].to_str().unwrap();
        for header in ["authorization", "idempotency-key", "if-match"] {
            assert!(allowed.contains(header), "{header} in {allowed}");
        }
    }

    #[tokio::test]
    async fn expose_headers_include_etag_and_request_id() {
        let (status, headers) = send_owned(
            "GET",
            "/api/v1/x",
            &[("origin", "https://app.example".to_owned())],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(headers[ACCESS_CONTROL_ALLOW_ORIGIN], "https://app.example");
        let exposed = headers[ACCESS_CONTROL_EXPOSE_HEADERS].to_str().unwrap();
        for header in ["etag", "x-request-id"] {
            assert!(exposed.contains(header), "{header} in {exposed}");
        }
    }

    #[tokio::test]
    async fn unlisted_origin_gets_no_cors_headers() {
        let evil = [("origin", "https://evil.example".to_owned())];
        let (_, headers) = send_owned("GET", "/api/v1/x", &evil).await;
        assert!(!headers.contains_key(ACCESS_CONTROL_ALLOW_ORIGIN));
        let mut evil_preflight = preflight("authorization");
        evil_preflight[0].1 = "https://evil.example".to_owned();
        let (_, headers) = send_owned("OPTIONS", "/api/v1/x", &evil_preflight).await;
        assert!(!headers.contains_key(ACCESS_CONTROL_ALLOW_ORIGIN));
        // Allowed origins get CORS headers on `/api/` only.
        let (_, headers) = send_owned(
            "GET",
            "/dav/files/x",
            &[("origin", "https://app.example".to_owned())],
        )
        .await;
        assert!(!headers.contains_key(ACCESS_CONTROL_ALLOW_ORIGIN));
    }
}

//! Cross-origin requests (design §3, layer 3): `[server.cors]` lists the origins a
//! browser may call `/api/` from. Preflights are answered here, before authentication;
//! credentials mode stays off, since the API uses bearer tokens.

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use http::header::{
    ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_EXPOSE_HEADERS, ACCESS_CONTROL_REQUEST_METHOD,
    AUTHORIZATION, CONTENT_TYPE, ETAG, IF_MATCH, IF_NONE_MATCH, LINK, LOCATION, ORIGIN,
    RETRY_AFTER,
};
use http::{HeaderName, Method, StatusCode};
use serde::Deserialize;
use tower::{Layer, ServiceExt};
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::link_form::NoCors;
use crate::request_id::X_REQUEST_ID;

/// The `[server.cors]` configuration section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CorsConfig {
    /// Origins (`scheme://host[:port]`) allowed to call `/api/`; none by default.
    #[serde(deserialize_with = "origins")]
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
    crate::IDEMPOTENCY_KEY,
    IF_MATCH,
    IF_NONE_MATCH,
    X_REQUEST_ID,
];

const EXPOSED_HEADERS: [HeaderName; 10] = [
    ETAG,
    LOCATION,
    RETRY_AFTER,
    HeaderName::from_static("ratelimit"),
    HeaderName::from_static("ratelimit-policy"),
    crate::IDEMPOTENCY_REPLAYED,
    X_REQUEST_ID,
    HeaderName::from_static("deprecation"),
    HeaderName::from_static("sunset"),
    LINK,
];

/// Wraps `router` with the CORS policy of `config`. Only requests to `/api/` that carry
/// an `Origin` reach the CORS layer, so every other `OPTIONS` (a `WebDAV` client asking
/// for `DAV:` capabilities) reaches its handler.
pub fn with_cors(router: Router, config: &CorsConfig) -> Router {
    let origins = config.allowed_origins.clone();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(move |origin, _| {
            origins
                .iter()
                .any(|allowed| allowed.as_bytes() == origin.as_bytes())
        }))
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
    router.layer(middleware::from_fn(move |request: Request, next: Next| {
        let cors = cors.clone();
        async move {
            if !(request.uri().path().starts_with("/api/")
                && request.headers().contains_key(ORIGIN))
            {
                return next.run(request).await;
            }
            let preflight = request.method() == Method::OPTIONS
                && request
                    .headers()
                    .contains_key(ACCESS_CONTROL_REQUEST_METHOD);
            let Ok(mut response) = cors.layer(next).oneshot(request).await;
            if response.extensions().get::<NoCors>().is_some() {
                response.headers_mut().remove(ACCESS_CONTROL_ALLOW_ORIGIN);
                response.headers_mut().remove(ACCESS_CONTROL_EXPOSE_HEADERS);
            }
            // tower-http answers a preflight `200` with an empty body; the spec's
            // preflight scenario asks for `204 No Content`.
            if preflight
                && response.status() == StatusCode::OK
                && response.headers().contains_key(ACCESS_CONTROL_ALLOW_ORIGIN)
            {
                *response.status_mut() = StatusCode::NO_CONTENT;
            }
            response
        }
    }))
}

/// Whether `origin` is a lowercase `http(s)://host[:port]`, as browsers send it in
/// `Origin`: no path, no trailing slash, no wildcard.
pub(crate) fn is_origin(origin: &str) -> bool {
    let host = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"));
    host.is_some_and(|host| {
        !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-.:[]".contains(&b))
    })
}

/// Reads `allowed_origins`, refusing anything but a lowercase `http(s)://host[:port]`
/// (no path, no trailing slash, no wildcard), which would otherwise never match.
fn origins<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let origins = Vec::<String>::deserialize(d)?;
    for origin in &origins {
        if !is_origin(origin) {
            return Err(serde::de::Error::custom(format!(
                "`{origin}` is not an origin like `https://app.example` (lowercase, no path)"
            )));
        }
    }
    Ok(origins)
}

#[cfg(test)]
mod tests {
    use axum::routing::get;
    use http::header::{ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_EXPOSE_HEADERS};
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
                allowed_origins: vec![APP.to_owned()],
            },
        )
    }

    const APP: &str = "https://app.example";
    const EVIL: &str = "https://evil.example";

    fn preflight(origin: &'static str, headers: &'static str) -> [(&'static str, &'static str); 3] {
        [
            ("origin", origin),
            ("access-control-request-method", "POST"),
            ("access-control-request-headers", headers),
        ]
    }

    #[tokio::test]
    async fn preflight_from_allowed_origin_needs_no_token() {
        let (status, headers, _) = send(
            app(),
            "OPTIONS",
            "/api/v1/x",
            &preflight(APP, "authorization"),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(headers[ACCESS_CONTROL_ALLOW_ORIGIN], "https://app.example");
    }

    #[tokio::test]
    async fn preflight_allows_if_match_and_idempotency_key() {
        let (_, headers, _) = send(
            app(),
            "OPTIONS",
            "/api/v1/x",
            &preflight(APP, "authorization, idempotency-key, if-match"),
        )
        .await;
        let allowed = headers[ACCESS_CONTROL_ALLOW_HEADERS].to_str().unwrap();
        for header in ["authorization", "idempotency-key", "if-match"] {
            assert!(allowed.contains(header), "{header} in {allowed}");
        }
    }

    #[tokio::test]
    async fn expose_headers_include_etag_and_request_id() {
        let (status, headers, _) = send(app(), "GET", "/api/v1/x", &[("origin", APP)]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(headers[ACCESS_CONTROL_ALLOW_ORIGIN], "https://app.example");
        let exposed = headers[ACCESS_CONTROL_EXPOSE_HEADERS].to_str().unwrap();
        for header in ["etag", "x-request-id"] {
            assert!(exposed.contains(header), "{header} in {exposed}");
        }
    }

    #[tokio::test]
    async fn options_outside_api_reaches_the_handler() {
        let app = with_cors(
            Router::new().route(
                "/dav/files/x",
                axum::routing::any(|method: Method| async move { method.to_string() }),
            ),
            &CorsConfig {
                allowed_origins: vec![APP.to_owned()],
            },
        );
        let (status, _, body) = send(app, "OPTIONS", "/dav/files/x", &[("origin", APP)]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "OPTIONS"));
    }

    #[test]
    fn malformed_origins_are_refused() {
        for bad in [
            "*",
            "https://app.example/",
            "https://App.example",
            "app.example",
            "https://",
        ] {
            let parsed: Result<CorsConfig, _> =
                serde_json::from_value(serde_json::json!({"allowed_origins": [bad]}));
            assert!(parsed.is_err(), "{bad}");
        }
        let ok: CorsConfig = serde_json::from_value(
            serde_json::json!({"allowed_origins": ["http://localhost:5173", "https://[::1]:8443"]}),
        )
        .unwrap();
        assert_eq!(ok.allowed_origins.len(), 2);
    }

    #[tokio::test]
    async fn unlisted_origin_gets_no_cors_headers() {
        let (_, headers, _) = send(app(), "GET", "/api/v1/x", &[("origin", EVIL)]).await;
        assert!(!headers.contains_key(ACCESS_CONTROL_ALLOW_ORIGIN));
        let evil_preflight = preflight(EVIL, "authorization");
        let (_, headers, _) = send(app(), "OPTIONS", "/api/v1/x", &evil_preflight).await;
        assert!(!headers.contains_key(ACCESS_CONTROL_ALLOW_ORIGIN));
        // Allowed origins get CORS headers on `/api/` only.
        let (_, headers, _) = send(app(), "GET", "/dav/files/x", &[("origin", APP)]).await;
        assert!(!headers.contains_key(ACCESS_CONTROL_ALLOW_ORIGIN));
    }
}

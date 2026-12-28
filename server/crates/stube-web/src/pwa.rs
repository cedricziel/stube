//! `GET /manifest.webmanifest`, `GET /sw.js` and `GET /s/media-worker.js` (design D2, D11,
//! D27): the Web App Manifest, the desktop's service worker and the share page's media
//! worker from the shell build, all revalidated on every load because their names carry no
//! content hash.

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE};
use http::{HeaderMap, HeaderValue, StatusCode};

use crate::serve::{NO_CACHE, ShellState, base_headers};

const MANIFEST: &str = "manifest.webmanifest";
const SERVICE_WORKER: &str = "sw.js";
const MEDIA_WORKER: &str = "media-worker.js";

pub(crate) fn router(state: Arc<ShellState>) -> Router {
    Router::new()
        .route("/manifest.webmanifest", get(manifest))
        .route("/sw.js", get(service_worker))
        .route("/s/media-worker.js", get(media_worker))
        .with_state(state)
}

async fn manifest(State(state): State<Arc<ShellState>>) -> Response {
    serve(&state, MANIFEST, "application/manifest+json")
}

async fn service_worker(State(state): State<Arc<ShellState>>) -> Response {
    serve(&state, SERVICE_WORKER, "text/javascript")
}

/// Where it is served from makes `/s/` the most it can be scoped to. A worker runs under
/// its own response's policy: this one only asks this server.
async fn media_worker(State(state): State<Arc<ShellState>>) -> Response {
    let mut response = serve(&state, MEDIA_WORKER, "text/javascript");
    response.headers_mut().insert(
        CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; connect-src 'self'"),
    );
    response
}

/// The shell file `path` with `kind`; 404 while the shell is not built.
fn serve(state: &ShellState, path: &str, kind: &'static str) -> Response {
    let mut headers = HeaderMap::new();
    base_headers(&mut headers);
    let Some(bytes) = state.shell.file(path) else {
        return (StatusCode::NOT_FOUND, headers).into_response();
    };
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    headers.insert(CACHE_CONTROL, NO_CACHE);
    (StatusCode::OK, headers, bytes).into_response()
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt as _;
    use tower::ServiceExt as _;

    use super::*;
    use crate::shell::Shell;

    const MANIFEST_JSON: &[u8] = br##"{"name":"Stube","start_url":"/","scope":"/","display":"standalone","theme_color":"#1b6b62"}"##;

    fn app(files: &'static [(&'static str, &'static [u8])]) -> Router {
        let state = ShellState {
            shell: Shell::from_files(files).unwrap(),
            csp: HeaderValue::from_static("default-src 'none'"),
            desktop_csp: HeaderValue::from_static("default-src 'none'"),
        };
        router(Arc::new(state))
    }

    async fn get(app: Router, path: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
        let request = http::Request::get(path)
            .body(axum::body::Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let body = body.collect().await.unwrap().to_bytes().to_vec();
        (parts.status, parts.headers, body)
    }

    fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
        headers.get(name).map_or("", |v| v.to_str().unwrap())
    }

    static FILES: &[(&str, &[u8])] = &[
        ("index.html", b"<script type=\"importmap\">{}</script>"),
        ("manifest.webmanifest", MANIFEST_JSON),
        ("sw.js", b"self.addEventListener(\"install\", () => {});"),
        (
            "media-worker.js",
            b"self.addEventListener(\"fetch\", () => {});",
        ),
        ("share.html", b"<script type=\"importmap\">{}</script>"),
    ];

    #[tokio::test]
    async fn manifest_scope_and_start_url_are_root() {
        let (status, headers, body) = get(app(FILES), "/manifest.webmanifest").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            header(&headers, "content-type"),
            "application/manifest+json"
        );
        assert_eq!(header(&headers, "cache-control"), "no-cache");
        assert_eq!(header(&headers, "x-content-type-options"), "nosniff");
        let manifest: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(manifest["start_url"], "/");
        assert_eq!(manifest["scope"], "/");

        // The real build, when it was compiled in.
        let shell = Shell::embedded().unwrap();
        if shell.built() {
            let real: serde_json::Value =
                serde_json::from_slice(shell.file(MANIFEST).unwrap()).unwrap();
            assert_eq!(
                (&real["start_url"], &real["scope"]),
                (&"/".into(), &"/".into())
            );
            assert!(shell.file(SERVICE_WORKER).is_some());
        }
    }

    #[tokio::test]
    async fn service_worker_is_no_cache() {
        let (status, headers, body) = get(app(FILES), "/sw.js").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, FILES[2].1);
        assert_eq!(header(&headers, "content-type"), "text/javascript");
        assert_eq!(header(&headers, "cache-control"), "no-cache");
    }

    /// Below `/s/`, so that is all it can be scoped to.
    #[tokio::test]
    async fn share_worker_is_served_with_its_policy() {
        let (status, headers, body) = get(app(FILES), "/s/media-worker.js").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, FILES[3].1);
        assert_eq!(header(&headers, "content-type"), "text/javascript");
        assert_eq!(header(&headers, "cache-control"), "no-cache");
        assert_eq!(header(&headers, "x-content-type-options"), "nosniff");
        assert_eq!(
            header(&headers, "content-security-policy"),
            "default-src 'none'; connect-src 'self'"
        );
        assert_eq!(headers.get("service-worker-allowed"), None);

        // The real build, when it was compiled in.
        let shell = Shell::embedded().unwrap();
        if shell.built() {
            assert!(shell.file(MEDIA_WORKER).is_some());
        }
    }

    #[tokio::test]
    async fn unbuilt_shell_has_neither() {
        static INDEX_ONLY: &[(&str, &[u8])] = &[
            ("index.html", b"<script type=\"importmap\">{}</script>"),
            ("share.html", b"<script type=\"importmap\">{}</script>"),
        ];
        for path in ["/manifest.webmanifest", "/sw.js", "/s/media-worker.js"] {
            let (status, _, body) = get(app(INDEX_ONLY), path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_eq!(body, b"", "{path}");
        }
    }
}

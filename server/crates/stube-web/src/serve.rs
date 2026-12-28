//! `GET /`, `GET /app/{*path}` and `GET /assets/{*file}` (design D2).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{CACHE_CONTROL, CONTENT_TYPE, HeaderName, HeaderValue, REFERRER_POLICY};
use http::{HeaderMap, StatusCode};

use crate::shell::Shell;

pub(crate) const NO_CACHE: HeaderValue = HeaderValue::from_static("no-cache");
pub(crate) const IMMUTABLE: HeaderValue =
    HeaderValue::from_static("public, max-age=31536000, immutable");
const NOSNIFF: HeaderValue = HeaderValue::from_static("nosniff");
const SAME_ORIGIN: HeaderValue = HeaderValue::from_static("same-origin");
const PERMISSIONS: HeaderValue =
    HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=(), usb=()");
const CSP: HeaderName = HeaderName::from_static("content-security-policy");
const COOP: HeaderName = HeaderName::from_static("cross-origin-opener-policy");
const CORP: HeaderName = HeaderName::from_static("cross-origin-resource-policy");
const PERMISSIONS_POLICY: HeaderName = HeaderName::from_static("permissions-policy");
const X_CONTENT_TYPE_OPTIONS: HeaderName = HeaderName::from_static("x-content-type-options");

/// What the shell routes share.
#[derive(Debug)]
pub(crate) struct ShellState {
    pub(crate) shell: Shell,
    /// The share page's Content-Security-Policy, computed once at startup.
    pub(crate) csp: HeaderValue,
    /// The desktop's ([`desktop_policy`]).
    pub(crate) desktop_csp: HeaderValue,
}

/// The shell document's Content-Security-Policy: same-origin scripts plus the import map's
/// hash, and the dev-server origins in development.
pub(crate) fn content_security_policy(import_map: Option<&str>, dev: &[String]) -> String {
    let mut scripts = vec!["'self'".to_owned()];
    scripts.extend(import_map.map(str::to_owned));
    scripts.extend(dev.iter().cloned());
    let mut connect = vec!["'self'".to_owned()];
    for origin in dev {
        connect.push(origin.clone());
        // Vite's hot reload talks over a WebSocket to the same host and port.
        if let Some(rest) = origin.strip_prefix("http") {
            connect.push(format!("ws{rest}"));
        }
    }
    format!(
        "default-src 'none'; script-src {}; style-src 'self'; style-src-attr 'unsafe-inline'; \
         img-src 'self' blob: data:; media-src 'self' blob:; font-src 'self'; connect-src {}; \
         worker-src 'self'; manifest-src 'self'; frame-src 'none'; frame-ancestors 'none'; \
         base-uri 'none'; form-action 'self'; object-src 'none'",
        scripts.join(" "),
        connect.join(" ")
    )
}

/// The desktop's policy: `strict`, but it may frame a blob, which is how Files shows a PDF.
/// A blob page inherits this policy. The share page and the General app's host page frame nothing.
pub(crate) fn desktop_policy(strict: &str) -> String {
    strict.replace("frame-src 'none'", "frame-src blob:")
}

pub(crate) fn router(state: Arc<ShellState>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/s/", get(share))
        .route("/app", get(index))
        .route("/app/", get(index))
        .route("/app/{*path}", get(index))
        .route("/assets/{*file}", get(asset))
        .with_state(state)
}

/// Headers on every response of this router.
pub(crate) fn base_headers(headers: &mut HeaderMap) {
    headers.insert(X_CONTENT_TYPE_OPTIONS, NOSNIFF);
    headers.insert(CORP, SAME_ORIGIN);
}

async fn share(State(state): State<Arc<ShellState>>) -> Response {
    let mut response = document(state.shell.share(), &state.csp);
    response
        .headers_mut()
        .insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    // A shared link is for the people it was sent to, not for search engines.
    response
        .headers_mut()
        .insert("x-robots-tag", HeaderValue::from_static("noindex"));
    response
}

async fn index(State(state): State<Arc<ShellState>>) -> Response {
    document(state.shell.index(), &state.desktop_csp)
}

/// One of the shell's two HTML documents with the headers both carry.
fn document(body: &'static [u8], csp: &HeaderValue) -> Response {
    let mut headers = HeaderMap::new();
    base_headers(&mut headers);
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(CACHE_CONTROL, NO_CACHE);
    headers.insert(CSP, csp.clone());
    headers.insert(COOP, SAME_ORIGIN);
    headers.insert(REFERRER_POLICY, SAME_ORIGIN);
    headers.insert(PERMISSIONS_POLICY, PERMISSIONS);
    (StatusCode::OK, headers, body).into_response()
}

async fn asset(State(state): State<Arc<ShellState>>, Path(file): Path<String>) -> Response {
    let mut headers = HeaderMap::new();
    base_headers(&mut headers);
    let found = content_type(&file)
        .and_then(|kind| Some((kind, state.shell.file(&format!("assets/{file}"))?)));
    let Some((kind, bytes)) = found else {
        return (StatusCode::NOT_FOUND, headers).into_response();
    };
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    // A file without a content hash in its name (`unsupported.js`) can change in place.
    let cache = if content_hashed(&file) {
        IMMUTABLE
    } else {
        NO_CACHE
    };
    headers.insert(CACHE_CONTROL, cache);
    (StatusCode::OK, headers, bytes).into_response()
}

/// The content type of a servable file by its extension (design D2's allow-list).
pub(crate) fn content_type(path: &str) -> Option<&'static str> {
    let (_, extension) = path.rsplit_once('.')?;
    Some(match extension {
        "js" => "text/javascript",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "png" => "image/png",
        "webp" => "image/webp",
        "json" => "application/json",
        "wasm" => "application/wasm",
        _ => return None,
    })
}

/// Whether the file name ends in Vite's `-<8 character hash>` before the extension. A
/// hash must hold a digit or an upper-case letter, so a word such as `-polyfill` is not
/// taken for one; a real hash without either only loses long-term caching.
pub(crate) fn content_hashed(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.split_once('.').map_or(name, |(stem, _)| stem);
    let bytes = stem.as_bytes();
    if bytes.len() <= 9 || bytes[bytes.len() - 9] != b'-' {
        return false;
    }
    let hash = &bytes[bytes.len() - 8..];
    hash.iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        && hash
            .iter()
            .any(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt as _;
    use tower::ServiceExt as _;

    use super::*;
    use crate::shell::ShellError;

    static FILES: &[(&str, &[u8])] = &[
        (
            "index.html",
            b"<!doctype html><head><script type=\"importmap\">{\"imports\":{\"svelte\":\"/assets/rt/svelte-CekXFifN.js\"}}</script></head>",
        ),
        (
            "share.html",
            b"<!doctype html><head><script type=\"importmap\">{\"imports\":{\"svelte\":\"/assets/rt/svelte-CekXFifN.js\"}}</script><title>share</title></head>",
        ),
        ("assets/index-CsWfOdol.js", b"export {}"),
        ("assets/rt/svelte-CekXFifN.js", b"export const x = 1;"),
        ("assets/unsupported.js", b"alert(1)"),
        ("assets/notes.txt", b"plain"),
        ("importmap.json", b"{}"),
    ];

    fn app(dev: &[String]) -> Router {
        let shell = Shell::from_files(FILES).unwrap();
        let csp = content_security_policy(shell.import_map_source().as_deref(), dev);
        router(Arc::new(ShellState {
            shell,
            desktop_csp: HeaderValue::from_str(&desktop_policy(&csp)).unwrap(),
            csp: HeaderValue::from_str(&csp).unwrap(),
        }))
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

    #[tokio::test]
    async fn index_csp_contains_import_map_hash() {
        let (status, headers, body) = get(app(&[]), "/").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, FILES[0].1);
        let csp = header(&headers, "content-security-policy");
        let map = br#"{"imports":{"svelte":"/assets/rt/svelte-CekXFifN.js"}}"#;
        let hash = {
            use base64::Engine as _;
            use sha2::Digest as _;
            base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(map))
        };
        assert!(
            csp.contains(&format!("script-src 'self' 'sha256-{hash}';")),
            "{csp}"
        );
        for directive in [
            "default-src 'none'",
            "connect-src 'self';",
            "frame-ancestors 'none'",
            "object-src 'none'",
            "base-uri 'none'",
        ] {
            assert!(csp.contains(directive), "{directive}: {csp}");
        }
        assert!(!csp.contains("unsafe-eval") && !csp.contains("script-src 'self' 'unsafe-inline'"));
    }

    #[tokio::test]
    async fn dev_origins_extend_scripts_and_connections_only() {
        let (_, headers, _) = get(app(&["http://localhost:5173".to_owned()]), "/").await;
        let csp = header(&headers, "content-security-policy");
        assert!(
            csp.contains("script-src 'self' 'sha256-")
                && csp.contains(" http://localhost:5173; style-src"),
            "{csp}"
        );
        assert!(
            csp.contains("connect-src 'self' http://localhost:5173 ws://localhost:5173;"),
            "{csp}"
        );
        assert!(csp.contains("style-src 'self';"), "{csp}");
    }

    #[tokio::test]
    async fn app_paths_serve_index_with_no_cache() {
        for path in [
            "/",
            "/app",
            "/app/",
            "/app/files/folder/stube:files:folder:0190aa00-0000-7000-8000-000000000001",
            "/app/system/settings",
        ] {
            let (status, headers, body) = get(app(&[]), path).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert_eq!(body, FILES[0].1, "{path}");
            assert_eq!(header(&headers, "cache-control"), "no-cache", "{path}");
            assert_eq!(header(&headers, "content-type"), "text/html; charset=utf-8");
        }
    }

    #[tokio::test]
    async fn share_page_has_the_shells_headers_but_no_referrer() {
        let (_, shell, _) = get(app(&[]), "/").await;
        let (status, headers, body) = get(app(&[]), "/s/").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, FILES[1].1);
        assert_eq!(header(&headers, "referrer-policy"), "no-referrer");
        assert_eq!(header(&headers, "x-robots-tag"), "noindex");
        for name in [
            "content-type",
            "cache-control",
            "cross-origin-opener-policy",
            "cross-origin-resource-policy",
            "permissions-policy",
            "x-content-type-options",
        ] {
            assert_eq!(headers.get(name), shell.get(name), "{name}");
        }
    }

    /// Only the desktop frames anything: a PDF its own code made into a blob.
    #[tokio::test]
    async fn only_the_desktop_may_frame_a_blob() {
        let (_, shell, _) = get(app(&[]), "/app").await;
        let (_, share, _) = get(app(&[]), "/s/").await;
        let shell = header(&shell, "content-security-policy");
        let share = header(&share, "content-security-policy");
        assert!(shell.contains("; frame-src blob:; "), "{shell}");
        assert!(share.contains("; frame-src 'none'; "), "{share}");
        assert_eq!(shell.replace("frame-src blob:", "frame-src 'none'"), share);
        for directive in ["frame-ancestors 'none'", "object-src 'none'"] {
            assert!(shell.contains(directive), "{directive}: {shell}");
        }
    }

    /// One hash in the policy has to cover both documents.
    #[test]
    fn a_build_whose_share_page_has_another_import_map_is_refused() {
        static OTHER: &[(&str, &[u8])] = &[
            ("index.html", b"<script type=\"importmap\">{}</script>"),
            (
                "share.html",
                b"<script type=\"importmap\">{\"a\":1}</script>",
            ),
        ];
        static NONE: &[(&str, &[u8])] =
            &[("index.html", b"<script type=\"importmap\">{}</script>")];
        assert_eq!(Shell::from_files(OTHER).unwrap_err(), ShellError::SharePage);
        assert_eq!(Shell::from_files(NONE).unwrap_err(), ShellError::SharePage);
    }

    #[tokio::test]
    async fn assets_are_immutable_and_nosniff() {
        for (path, kind) in [
            ("/assets/index-CsWfOdol.js", "text/javascript"),
            ("/assets/rt/svelte-CekXFifN.js", "text/javascript"),
        ] {
            let (status, headers, _) = get(app(&[]), path).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert_eq!(header(&headers, "content-type"), kind);
            assert_eq!(
                header(&headers, "cache-control"),
                "public, max-age=31536000, immutable"
            );
            assert_eq!(header(&headers, "x-content-type-options"), "nosniff");
            assert_eq!(
                header(&headers, "cross-origin-resource-policy"),
                "same-origin"
            );
        }
        let (_, headers, _) = get(app(&[]), "/assets/unsupported.js").await;
        assert_eq!(header(&headers, "cache-control"), "no-cache");

        // Unknown files, extensions off the allow-list and files outside `assets/`.
        for path in [
            "/assets/missing-AAAAAAAA.js",
            "/assets/notes.txt",
            "/assets/../index.html",
            "/assets/%2e%2e/importmap.json",
        ] {
            let (status, headers, body) = get(app(&[]), path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert!(body.is_empty(), "{path}");
            assert_eq!(
                header(&headers, "x-content-type-options"),
                "nosniff",
                "{path}"
            );
        }
        // The build's other files are not served by this router.
        let (status, _, _) = get(app(&[]), "/importmap.json").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn index_has_coop_and_referrer_policy() {
        let (_, headers, _) = get(app(&[]), "/app/x").await;
        assert_eq!(
            header(&headers, "cross-origin-opener-policy"),
            "same-origin"
        );
        assert_eq!(header(&headers, "referrer-policy"), "same-origin");
        assert_eq!(
            header(&headers, "permissions-policy"),
            "camera=(), microphone=(), geolocation=(), payment=(), usb=()"
        );
        assert_eq!(header(&headers, "x-content-type-options"), "nosniff");
    }

    #[test]
    fn content_hash_detection() {
        assert!(content_hashed("index-B22EgMuG.css"));
        assert!(content_hashed("rt/src-BC7PLb-r.css"));
        assert!(!content_hashed("unsupported.js"));
        assert!(!content_hashed("a-b.js"));
        assert!(!content_hashed("legacy-polyfill.js"));
    }
}

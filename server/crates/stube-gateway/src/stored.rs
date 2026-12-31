//! The headers of stored files, decided in one place: the route table puts every module and
//! core route behind [`with_stored_headers`].
//!
//! It does not ask a route whether it serves stored bytes: every route in the table is treated
//! as if it did, so a new one that sets nothing comes out strict. Stube's own pages, scripts,
//! styles, workers and web bundles, sign-in and MCP are served outside the table and are not
//! touched.
//!
//! Every answer says `nosniff` and carries a sandbox policy; a route's own policy stays and
//! the sandbox is added beside it, which only narrows. The type is sent without parameters (a
//! text's `charset` stays), as `application/octet-stream` for script, style, markup, missing
//! and malformed types, and with `Content-Disposition: attachment` unless a browser only
//! displays it. Listings keep the stored type.
//!
//! The named exceptions: API documents (JSON, problem, event stream) get no disposition, and
//! the answers to `WebDAV` methods such as `PROPFIND`, which no browser loads by itself, keep
//! their type. The page that says why a guest's download failed ([`OwnPage`]) is Stube's own,
//! with fixed words and a policy of its own, and stays as it is.

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::Response;
use http::header::{
    CONTENT_DISPOSITION, CONTENT_SECURITY_POLICY, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
};
use http::{HeaderMap, HeaderValue, Method, StatusCode};

use crate::link_form::OwnPage;

const OPAQUE: &str = "application/octet-stream";

/// Answers of the API itself, which are not stored files.
const DOCUMENTS: [&str; 3] = [
    "application/json",
    "application/problem+json",
    "text/event-stream",
];

/// Puts every route of `router` behind the stored file headers.
pub(crate) fn with_stored_headers(router: Router) -> Router {
    router.layer(middleware::from_fn(decide))
}

async fn decide(request: Request, next: Next) -> Response {
    // A browser loads a page, script or picture with these methods only.
    let loaded = matches!(*request.method(), Method::GET | Method::HEAD | Method::POST);
    let mut response = next.run(request).await;
    if response.extensions().get::<OwnPage>().is_some() {
        return response;
    }
    let body = matches!(
        response.status(),
        StatusCode::OK | StatusCode::PARTIAL_CONTENT
    );
    let headers = response.headers_mut();
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if !headers
        .get_all(CONTENT_SECURITY_POLICY)
        .iter()
        .any(sandboxes)
    {
        headers.append(CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox"));
    }
    if loaded {
        if body && !headers.contains_key(CONTENT_TYPE) {
            headers.insert(CONTENT_TYPE, HeaderValue::from_static(OPAQUE));
        }
        narrow(headers);
    }
    response
}

/// Whether `policy` sandboxes without giving anything back.
fn sandboxes(policy: &HeaderValue) -> bool {
    policy.to_str().is_ok_and(|policy| {
        policy
            .split(';')
            .any(|directive| directive.trim() == "sandbox")
    })
}

/// Narrows the type and disposition of an answer.
fn narrow(headers: &mut HeaderMap) {
    let Some(stored) = headers.get(CONTENT_TYPE) else {
        return;
    };
    let served = served_type(stored.to_str().unwrap_or_default());
    let essence = essence(&served);
    let shown = served != OPAQUE && is_displayed(&essence);
    let document = DOCUMENTS.contains(&essence.as_str());
    let served =
        HeaderValue::from_str(&served).unwrap_or_else(|_| HeaderValue::from_static(OPAQUE));
    headers.insert(CONTENT_TYPE, served);
    if shown || document {
        return;
    }
    if let Some(value) = headers
        .get(CONTENT_DISPOSITION)
        .map_or_else(|| Some(HeaderValue::from_static("attachment")), attached)
    {
        headers.insert(CONTENT_DISPOSITION, value);
    }
}

fn essence(media_type: &str) -> String {
    media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

/// The types a browser only displays: raster images, audio, video, PDF and plain text.
/// The disposition that downloads what `value` would show in place, with its file names
/// kept, or `None` if it is not `inline`.
fn attached(value: &HeaderValue) -> Option<HeaderValue> {
    let bytes = value.as_bytes();
    let end = bytes.iter().position(|b| *b == b';').unwrap_or(bytes.len());
    let (kind, parameters) = bytes.split_at(end);
    if !kind.trim_ascii().eq_ignore_ascii_case(b"inline") {
        return None;
    }
    HeaderValue::from_bytes(&[b"attachment", parameters].concat()).ok()
}

fn is_displayed(essence: &str) -> bool {
    matches!(
        essence,
        "image/png"
            | "image/jpeg"
            | "image/gif"
            | "image/webp"
            | "image/avif"
            | "image/heic"
            | "image/heif"
            | "application/pdf"
            | "text/plain"
    ) || essence.starts_with("audio/")
        || essence.starts_with("video/")
}

/// The `Content-Type` a file answer is sent with.
fn served_type(stored: &str) -> String {
    let essence = essence(stored);
    let Some((kind, subtype)) = essence.split_once('/') else {
        return OPAQUE.to_owned();
    };
    if !is_token(kind) || !is_token(subtype) || is_active(kind, subtype) {
        return OPAQUE.to_owned();
    }
    let charset = stored.split(';').skip(1).find_map(|part| {
        let (name, value) = part.trim().split_once('=')?;
        (name.eq_ignore_ascii_case("charset") && is_token(value)).then_some(value)
    });
    match charset {
        Some(charset) => format!("{essence}; charset={charset}"),
        None => essence,
    }
}

/// An RFC 9110 token, so one value never reads as a list of types.
fn is_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
}

/// Script, style sheets and markup.
fn is_active(kind: &str, subtype: &str) -> bool {
    const SCRIPT: [&str; 6] = [
        "javascript",
        "x-javascript",
        "ecmascript",
        "x-ecmascript",
        "jscript",
        "livescript",
    ];
    kind == "multipart"
        || SCRIPT.iter().any(|script| subtype.starts_with(script))
        || matches!(subtype, "css" | "html" | "xml" | "xsl" | "wasm")
        || subtype.ends_with("+xml")
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::routing::any;
    use tower::ServiceExt as _;

    use super::*;

    /// The headers a route that sets `headers` and nothing else answers with.
    async fn answer(
        method: Method,
        status: StatusCode,
        headers: &[(http::HeaderName, &'static str)],
    ) -> HeaderMap {
        let headers: HeaderMap = headers
            .iter()
            .map(|(name, value)| (name.clone(), HeaderValue::from_static(value)))
            .collect();
        let router = with_stored_headers(
            Router::new().route("/file", any(move || async move { (status, headers) })),
        );
        let request = Request::builder()
            .method(method)
            .uri("/file")
            .body(Body::empty())
            .unwrap();
        router.oneshot(request).await.unwrap().headers().clone()
    }

    #[tokio::test]
    async fn a_route_that_sets_nothing_but_a_type_gets_every_header() {
        for stored in [
            "text/javascript",
            "application/x-javascript",
            "text/javascript1.5",
            "text/ecmascript",
            "text/jscript",
            "text/livescript",
            "TEXT/CSS; charset=utf-8",
            "text/html",
            "application/xhtml+xml",
            "image/svg+xml",
            "text/xml",
            "application/wasm",
            "multipart/x-mixed-replace",
            "text/plain, text/javascript",
            "nonsense",
            "",
        ] {
            let headers = answer(Method::GET, StatusCode::OK, &[(CONTENT_TYPE, stored)]).await;
            assert_eq!(headers[CONTENT_TYPE], OPAQUE, "{stored}");
            assert_eq!(headers[CONTENT_DISPOSITION], "attachment", "{stored}");
            assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff", "{stored}");
            assert_eq!(headers[CONTENT_SECURITY_POLICY], "sandbox", "{stored}");
        }
    }

    #[tokio::test]
    async fn displayed_types_stay_and_others_are_attachments() {
        for (stored, served, attached) in [
            ("image/jpeg", "image/jpeg", false),
            ("Video/MP4", "video/mp4", false),
            ("application/pdf", "application/pdf", false),
            ("image/png;a=b, text/javascript", "image/png", false),
            (
                "text/plain; charset=ISO-8859-1",
                "text/plain; charset=ISO-8859-1",
                false,
            ),
            ("image/heic", "image/heic", false),
            ("image/tiff", "image/tiff", true),
            ("text/calendar", "text/calendar", true),
            ("application/zip", "application/zip", true),
        ] {
            let headers = answer(
                Method::GET,
                StatusCode::PARTIAL_CONTENT,
                &[(CONTENT_TYPE, stored)],
            )
            .await;
            assert_eq!(headers[CONTENT_TYPE], served, "{stored}");
            assert_eq!(
                headers.contains_key(CONTENT_DISPOSITION),
                attached,
                "{stored}"
            );
        }
    }

    #[tokio::test]
    async fn an_inline_disposition_keeps_its_names_as_an_attachment() {
        for (sent, expected) in [
            (
                "inline; filename=\"a.html\"; filename*=UTF-8''a.html",
                "attachment; filename=\"a.html\"; filename*=UTF-8''a.html",
            ),
            (
                "INLINE ; filename=\"a.html\"",
                "attachment; filename=\"a.html\"",
            ),
            ("inline", "attachment"),
            (
                "inlined; filename=\"a.html\"",
                "inlined; filename=\"a.html\"",
            ),
        ] {
            let headers = answer(
                Method::GET,
                StatusCode::OK,
                &[(CONTENT_TYPE, "text/html"), (CONTENT_DISPOSITION, sent)],
            )
            .await;
            assert_eq!(headers[CONTENT_DISPOSITION], expected, "{sent}");
        }
    }

    /// What Photos sends for an original it does not show inline, and what it may send later.
    #[tokio::test]
    async fn a_heic_original_keeps_its_headers() {
        for (kind, disposition) in [
            (
                "image/heic",
                "attachment; filename=\"IMG_1.HEIC\"; filename*=UTF-8''IMG_1.HEIC",
            ),
            (
                "image/heif",
                "inline; filename=\"IMG_1.HEIF\"; filename*=UTF-8''IMG_1.HEIF",
            ),
        ] {
            let headers = answer(
                Method::GET,
                StatusCode::OK,
                &[(CONTENT_TYPE, kind), (CONTENT_DISPOSITION, disposition)],
            )
            .await;
            assert_eq!(headers[CONTENT_TYPE], kind);
            assert_eq!(headers[CONTENT_DISPOSITION], disposition);
        }
    }

    #[tokio::test]
    async fn a_route_keeps_its_policy_and_file_name() {
        let headers = answer(
            Method::HEAD,
            StatusCode::OK,
            &[
                (CONTENT_TYPE, "text/html"),
                (CONTENT_DISPOSITION, "attachment; filename=\"a.html\""),
                (CONTENT_SECURITY_POLICY, "sandbox; default-src 'none'"),
            ],
        )
        .await;
        assert_eq!(
            headers[CONTENT_DISPOSITION],
            "attachment; filename=\"a.html\""
        );
        let policies: Vec<_> = headers.get_all(CONTENT_SECURITY_POLICY).iter().collect();
        assert_eq!(policies, ["sandbox; default-src 'none'"]);
    }

    #[tokio::test]
    async fn a_weaker_policy_gets_the_sandbox_beside_it() {
        for weak in [
            "default-src 'self'",
            "sandbox allow-scripts allow-same-origin",
        ] {
            let headers = answer(
                Method::GET,
                StatusCode::OK,
                &[(CONTENT_SECURITY_POLICY, weak)],
            )
            .await;
            let policies: Vec<_> = headers.get_all(CONTENT_SECURITY_POLICY).iter().collect();
            assert_eq!(policies, [weak, "sandbox"]);
        }
    }

    #[tokio::test]
    async fn a_route_that_sets_nothing_comes_out_strict() {
        for method in [Method::GET, Method::HEAD, Method::POST] {
            let headers = answer(method, StatusCode::OK, &[]).await;
            assert_eq!(headers[CONTENT_TYPE], OPAQUE);
            assert_eq!(headers[CONTENT_DISPOSITION], "attachment");
            assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(headers[CONTENT_SECURITY_POLICY], "sandbox");
        }
    }

    #[tokio::test]
    async fn errors_and_revalidations_carry_the_same_headers() {
        for status in [
            StatusCode::PARTIAL_CONTENT,
            StatusCode::NOT_MODIFIED,
            StatusCode::NOT_FOUND,
        ] {
            let headers = answer(Method::GET, status, &[(CONTENT_TYPE, "text/html")]).await;
            assert_eq!(headers[CONTENT_TYPE], OPAQUE, "{status}");
            assert_eq!(headers[CONTENT_DISPOSITION], "attachment", "{status}");
            assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff", "{status}");
            assert_eq!(headers[CONTENT_SECURITY_POLICY], "sandbox", "{status}");
        }
    }

    #[tokio::test]
    async fn a_document_type_cannot_carry_a_second_type() {
        let headers = answer(
            Method::GET,
            StatusCode::OK,
            &[(CONTENT_TYPE, "application/json;a=b, text/javascript")],
        )
        .await;
        assert_eq!(headers[CONTENT_TYPE], "application/json");
    }

    #[tokio::test]
    async fn api_documents_and_webdav_answers_keep_their_type() {
        for (method, status, stored) in [
            ("GET", StatusCode::OK, "application/json"),
            ("GET", StatusCode::NOT_FOUND, "application/problem+json"),
            ("GET", StatusCode::OK, "text/event-stream"),
            (
                "PROPFIND",
                StatusCode::MULTI_STATUS,
                "application/xml; charset=utf-8",
            ),
            (
                "REPORT",
                StatusCode::MULTI_STATUS,
                "application/xml; charset=utf-8",
            ),
        ] {
            let method = Method::from_bytes(method.as_bytes()).unwrap();
            let headers = answer(method, status, &[(CONTENT_TYPE, stored)]).await;
            assert_eq!(headers[CONTENT_TYPE], stored);
            assert!(!headers.contains_key(CONTENT_DISPOSITION), "{stored}");
        }
    }
}

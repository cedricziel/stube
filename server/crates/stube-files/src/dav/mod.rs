//! `WebDAV` read methods (files tasks 21.1 to 21.3, design D13): the `/dav/files/` layout,
//! `OPTIONS`, `PROPFIND` and `GET`/`HEAD`.
//!
//! The layout is `/dav/files/` (the collection of spaces) → `home/` for the caller's own
//! home and `spaces/<shared space name>/` for household spaces and handed-over homes.
//! Every answer is a `WebDAV` one: raw status codes and `207 Multistatus` bodies, never a
//! problem document.

pub(crate) mod conditions;
mod layout;
pub(crate) mod locks;
mod propfind;
mod read;
mod write;

use std::time::Duration;

use axum::Extension;
use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use http::header::{ALLOW, CONTENT_LENGTH, CONTENT_TYPE};
use http::uri::{Authority, Scheme};
use http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use percent_encoding::percent_decode_str;
use stube_sdk::{
    IfMatch, IfNoneMatch, ModuleCtx, Principal, PrincipalKind, ProtocolSpec, RouteMeta,
};

/// The mount prefix of the protocol routes.
pub const PREFIX: &str = "/dav/files";

/// The `DAV:` namespace, re-exported for the submodules.
pub use stube_dav::DAV;
/// The namespace of the `stube:` properties.
pub const STUBE_NS: &str = "https://stube.dev/ns";

/// The protocol routes of `/dav/files/`.
#[must_use]
pub fn protocols() -> Vec<ProtocolSpec> {
    // A `PUT` carries a whole file: blob storage holds it to `blobs.max_upload_size` as it
    // streams, and it may take longer than a request's usual time. The gateway has one
    // limit for all methods of a path, so the other bodies are capped where they are read
    // and the time limit is applied in `handle`.
    let meta = RouteMeta::protocol()
        .with_body_limit(usize::MAX)
        .streaming();
    vec![
        ProtocolSpec::new("/dav/files/{*path}", any(handle)).with_meta(meta.clone()),
        // `/dav/files/` itself has no wildcard remainder.
        ProtocolSpec::new("/dav/files/", any(handle)).with_meta(meta),
    ]
}

/// The time every method but `PUT` has to answer.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The methods this module serves.
const ALLOWED: &str =
    "OPTIONS, PROPFIND, GET, HEAD, PUT, MKCOL, DELETE, COPY, MOVE, PROPPATCH, LOCK, UNLOCK";

/// The conditional headers of a `WebDAV` download.
#[derive(Debug, Clone)]
pub struct Conditions {
    /// `If-Match`.
    pub if_match: IfMatch,
    /// `If-None-Match`.
    pub if_none_match: IfNoneMatch,
}

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for Conditions {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut http::request::Parts,
        state: &S,
    ) -> Result<Self, Self::Rejection> {
        let if_match = IfMatch::from_request_parts(parts, state)
            .await
            .unwrap_or_else(|never| match never {});
        let if_none_match = IfNoneMatch::from_request_parts(parts, state)
            .await
            .unwrap_or_else(|never| match never {});
        Ok(Self {
            if_match,
            if_none_match,
        })
    }
}

/// Serves one `WebDAV` request.
async fn handle(
    State(ctx): State<ModuleCtx>,
    Extension(principal): Extension<Principal>,
    method: Method,
    target: (Uri, Option<Extension<Scheme>>),
    headers: HeaderMap,
    conditions: Conditions,
    body: Body,
) -> Response {
    let upload = method == Method::PUT;
    let answer = dispatch(ctx, principal, method, target, headers, conditions, body);
    if upload {
        return answer.await;
    }
    tokio::time::timeout(REQUEST_TIMEOUT, answer)
        .await
        .unwrap_or_else(|_| raw(StatusCode::INTERNAL_SERVER_ERROR))
}

async fn dispatch(
    ctx: ModuleCtx,
    principal: Principal,
    method: Method,
    (uri, scheme): (Uri, Option<Extension<Scheme>>),
    headers: HeaderMap,
    conditions: Conditions,
    body: Body,
) -> Response {
    // Design D13: links and tokens without a household are refused on every method,
    // `OPTIONS` included.
    if principal.kind() == PrincipalKind::Link || principal.household_id().is_none() {
        return raw(StatusCode::FORBIDDEN);
    }
    let Some(segments) = segments(uri.path()) else {
        return raw(StatusCode::NOT_FOUND);
    };
    let origin = request_origin(&uri, &headers, scheme.as_ref().map(|value| &value.0));
    let Ok(dav_if) = conditions::DavIf::parse(origin.as_ref(), &headers, &segments) else {
        return raw(StatusCode::BAD_REQUEST);
    };
    match method.as_str() {
        "OPTIONS" => options(),
        "LOCK" => {
            locks::lock(
                &ctx,
                &principal,
                &segments,
                &headers,
                &dav_if,
                body,
                &conditions,
            )
            .await
        }
        "UNLOCK" => locks::unlock(&ctx, &principal, &segments, &headers, &dav_if).await,
        "PROPFIND" => match to_bytes(body, stube_dav::MAX_XML_BYTES).await {
            Ok(body) => propfind::handle(&ctx, &principal, &segments, &headers, &body).await,
            Err(_) => raw(StatusCode::PAYLOAD_TOO_LARGE),
        },
        "GET" | "HEAD" => {
            read::handle(
                &ctx,
                &principal,
                &segments,
                &headers,
                &conditions,
                method == Method::HEAD,
            )
            .await
        }
        "PUT" => {
            let media_type = headers
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok());
            write::put(
                &ctx,
                &principal,
                &segments,
                &dav_if,
                media_type,
                &conditions,
                body,
            )
            .await
        }
        "MKCOL" => write::mkcol(&ctx, &principal, &segments, &dav_if).await,
        "DELETE" => write::delete(&ctx, &principal, &segments, &dav_if, &conditions).await,
        "MOVE" => {
            write::move_node(
                &ctx,
                &principal,
                origin.as_ref(),
                &headers,
                &segments,
                &conditions,
                &dav_if,
            )
            .await
        }
        "COPY" => {
            write::copy_node(
                &ctx,
                &principal,
                origin.as_ref(),
                &headers,
                &segments,
                &dav_if,
            )
            .await
        }
        "PROPPATCH" => match to_bytes(body, stube_dav::MAX_XML_BYTES).await {
            Ok(body) => write::proppatch(&ctx, &principal, &segments, &dav_if, &body).await,
            Err(_) => raw(StatusCode::PAYLOAD_TOO_LARGE),
        },
        _ => {
            let mut response = raw(StatusCode::METHOD_NOT_ALLOWED);
            response
                .headers_mut()
                .insert(ALLOW, HeaderValue::from_static(ALLOWED));
            response
        }
    }
}

fn request_origin(uri: &Uri, headers: &HeaderMap, configured: Option<&Scheme>) -> Option<Uri> {
    let authority = uri.authority().cloned().or_else(|| {
        headers
            .get(http::header::HOST)?
            .to_str()
            .ok()?
            .parse::<Authority>()
            .ok()
    })?;
    let scheme = configured
        .or_else(|| uri.scheme())
        .cloned()
        .unwrap_or(Scheme::HTTP);
    Uri::builder()
        .scheme(scheme)
        .authority(authority)
        .path_and_query("/")
        .build()
        .ok()
}

/// The decoded segments below [`PREFIX`]: `/dav/files/home/a%20b.txt` →
/// `["home", "a b.txt"]`.
fn segments(path: &str) -> Option<Vec<String>> {
    if path == PREFIX {
        return Some(Vec::new());
    }
    let rest = path.strip_prefix(PREFIX)?.strip_prefix('/')?;
    rest.split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            percent_decode_str(segment)
                .decode_utf8()
                .ok()
                .map(std::borrow::Cow::into_owned)
        })
        .collect()
}

/// The percent-encoding of one path segment: unreserved characters stay as they are.
fn encode(segment: &str) -> String {
    const UNRESERVED: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    percent_encoding::utf8_percent_encode(segment, UNRESERVED).to_string()
}

/// `OPTIONS`: the DAV compliance classes and the methods this module serves.
fn options() -> Response {
    let mut response = StatusCode::OK.into_response();
    let headers = response.headers_mut();
    headers.insert("dav", HeaderValue::from_static("1, 2"));
    headers.insert("ms-author-via", HeaderValue::from_static("DAV"));
    headers.insert(ALLOW, HeaderValue::from_static(ALLOWED));
    headers.insert(CONTENT_LENGTH, HeaderValue::from_static("0"));
    response
}

/// A raw status answer with no body (design D13: `WebDAV` errors are not problem
/// documents).
fn raw(status: StatusCode) -> Response {
    status.into_response()
}

/// An XML body with its status.
fn xml(status: StatusCode, body: String) -> Response {
    (
        status,
        [(CONTENT_TYPE, "application/xml; charset=utf-8")],
        body,
    )
        .into_response()
}

/// The `DAV:` property name `name`.
fn dav(name: &str) -> stube_dav::PropName {
    stube_dav::PropName::new(DAV, name)
}

/// The `stube:` property name `name`.
fn stube(name: &str) -> stube_dav::PropName {
    stube_dav::PropName::new(STUBE_NS, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_decode_and_strip_the_prefix() {
        assert_eq!(segments("/dav/files/"), Some(vec![]));
        assert_eq!(segments("/dav/files"), Some(vec![]));
        assert_eq!(
            segments("/dav/files/home/Docs/a%20b.txt"),
            Some(vec![
                "home".to_owned(),
                "Docs".to_owned(),
                "a b.txt".to_owned()
            ])
        );
        assert_eq!(segments("/api/files/v1"), None);
        assert_eq!(segments("/dav/files-other/home"), None);
    }

    #[test]
    fn encode_keeps_unreserved_characters() {
        assert_eq!(encode("a b-c_d.e~f"), "a%20b-c_d.e~f");
        assert_eq!(encode("Familie & Co"), "Familie%20%26%20Co");
    }
}

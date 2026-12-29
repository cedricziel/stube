//! The blob read routes (design decision 10): `GET` and `HEAD /api/v1/blobs/{blake3}?via=`.
//!
//! A read goes through an owner object the caller can `view` and that references the
//! blob; a claim alone does not allow it. Every refusal is the same 404 as an unknown
//! hash. The response carries the blob's `ETag`, `Stube-Blake3` and an immutable cache
//! directive, honors a single byte range, and answers revalidation and digest requests.

use std::sync::{Arc, OnceLock};

use axum::Extension;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use base64::Engine as _;
use http::header::{
    ACCEPT_RANGES, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, HeaderName,
    HeaderValue, IF_NONE_MATCH, IF_RANGE, RANGE,
};
use http::{HeaderMap, Method, StatusCode};
use serde::Deserialize;
use stube_sdk::authz::{AuthzError, ObjectRef};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::Content;
use stube_sdk::openapi::openapi::path::{OperationBuilder, ParameterIn};
use stube_sdk::openapi::openapi::response::Response as ApiResponse;
use stube_sdk::openapi::openapi::schema::{KnownFormat, ObjectBuilder, SchemaFormat, Type};
use stube_sdk::{
    BlobError, BlobHash, BlobMeta, ByteRange, CoreProblem, GlobalId, ModuleCtx, Problem, RouteMeta,
    RouteSpec, TxScope,
};
use time::OffsetDateTime;

use crate::declare::{path_parameter, problem_response};
use crate::store::BlobStore;

/// `Stube-Blake3`, the blob a response is for.
const STUBE_BLAKE3: HeaderName = HeaderName::from_static("stube-blake3");
/// `Want-Repr-Digest`, the digest algorithms the client accepts (RFC 9530).
const WANT_REPR_DIGEST: HeaderName = HeaderName::from_static("want-repr-digest");
/// `Repr-Digest`, the blob's own digest in the response.
const REPR_DIGEST: HeaderName = HeaderName::from_static("repr-digest");
/// An immutable blob is cached for a year.
const IMMUTABLE: HeaderValue = HeaderValue::from_static("private, max-age=31536000, immutable");

/// The store the blob routes read from, filled once the core started; the routes answer
/// `not-ready` until then.
#[derive(Clone, Default)]
pub struct BlobsApiHandle(Arc<OnceLock<BlobStore>>);

impl BlobsApiHandle {
    /// Fills the handle; later calls change nothing.
    pub fn set(&self, store: BlobStore) {
        let _ = self.0.set(store);
    }

    pub(crate) fn get(&self) -> Result<&BlobStore, Problem> {
        self.0
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }

    /// Releases, in one transaction of `scope`'s household, `module`'s references last
    /// written at or before `before`, of at most 1,000 blobs. Returns how many blobs
    /// that was; zero means none are left. For the module data purge (design 11), where
    /// later references belong to a module that was turned on again.
    ///
    /// # Errors
    ///
    /// `not-ready` before the core started and `internal` when the database fails.
    pub async fn release_module_batch(
        &self,
        scope: &TxScope,
        module: &str,
        before: OffsetDateTime,
    ) -> Result<u64, Problem> {
        let store = self.get()?;
        let mut tx = store
            .begin(scope)
            .await
            .map_err(|error| Problem::internal(&error))?;
        let released = crate::refs::release_module(&mut tx, module, before, 1_000)
            .await
            .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        Ok(released)
    }
}

impl std::fmt::Debug for BlobsApiHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlobsApiHandle")
            .field("filled", &self.0.get().is_some())
            .finish()
    }
}

/// The blob routes, served from the store `handle` holds.
#[must_use]
pub fn routes(handle: &BlobsApiHandle) -> Vec<RouteSpec> {
    [Method::GET, Method::HEAD]
        .into_iter()
        .map(|method| {
            let operation_id = if method == Method::GET {
                "getBlob"
            } else {
                "headBlob"
            };
            let mut via = path_parameter(
                "via",
                "The global ID of an object that references the blob and that the caller may view",
            );
            via.parameter_in = ParameterIn::Query;
            let bytes = |description: &str| {
                ApiResponse::builder()
                    .description(description)
                    .content(
                        "application/octet-stream",
                        Content::new(Some(
                            ObjectBuilder::new()
                                .schema_type(Type::String)
                                .format(Some(SchemaFormat::KnownFormat(KnownFormat::Binary))),
                        )),
                    )
                    .build()
            };
            let operation = OperationBuilder::new()
                .operation_id(Some(operation_id))
                .tag("blobs")
                .parameter(path_parameter(
                    "blake3",
                    "The content's BLAKE3 hash in lowercase hex",
                ))
                .description(Some(
                    "The blob's bytes, which never change. Honours one byte `Range`, \
                     `If-Range` and `If-None-Match`.",
                ))
                .parameter(via)
                .response("200", bytes("The whole blob"))
                .response("206", bytes("The requested byte range"))
                .response("304", ApiResponse::new("The caller holds the blob"))
                .response(
                    "404",
                    problem_response("No such blob, or `via` does not let the caller read it"),
                )
                .response(
                    "416",
                    problem_response("The range starts after the blob's end"),
                )
                .build();
            let meta = RouteMeta::rest(&method)
                .with_extra_scope("core:read")
                .streaming();
            RouteSpec::new(
                1,
                method,
                "/blobs/{blake3}",
                get(read).layer(Extension(handle.clone())),
                operation,
            )
            .with_meta(meta)
        })
        .collect()
}

/// `?via=<owner global id>`: the object the caller views to read the blob.
#[derive(Debug, Deserialize)]
struct ReadQuery {
    via: Option<String>,
}

/// `GET /blobs/{blake3}`.
async fn read(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<BlobsApiHandle>,
    principal: HouseholdPrincipal,
    Path(hash): Path<String>,
    Query(query): Query<ReadQuery>,
    headers: HeaderMap,
) -> Result<Response, Problem> {
    serve(&ctx, &handle, &principal, &hash, &query, &headers).await
}

/// Checks the request, then answers with the blob's headers and bytes. `HEAD` runs this
/// handler too; axum drops the body it produces.
async fn serve(
    ctx: &ModuleCtx,
    handle: &BlobsApiHandle,
    principal: &HouseholdPrincipal,
    hash: &str,
    query: &ReadQuery,
    headers: &HeaderMap,
) -> Result<Response, Problem> {
    let hash: BlobHash = hash.parse().map_err(|_| not_found())?;
    let via = via_of(query)?;
    let scope = TxScope::from_principal(principal)?;
    let store = handle.get()?;
    allowed(ctx, store, principal, &scope, &hash, &via).await?;

    let (meta, state, _) = store
        .read_meta(&scope, &hash)
        .await
        .map_err(Problem::from)?;
    match state.as_str() {
        "present" => {}
        "corrupt" => return Err(Problem::from(BlobError::Corrupted)),
        _ => return Err(not_found()),
    }

    let tag = etag(&hash);
    if not_modified(headers, &tag) {
        return Ok((
            StatusCode::NOT_MODIFIED,
            [(ETAG, tag), (CACHE_CONTROL, IMMUTABLE)],
        )
            .into_response());
    }
    let range = range_of(headers, &tag);
    let Some(bytes) = range.resolve(meta.size) else {
        return Err(Problem::from(BlobError::RangeNotSatisfiable {
            size: meta.size,
        }));
    };
    let status = if bytes == (0..meta.size) {
        StatusCode::OK
    } else {
        StatusCode::PARTIAL_CONTENT
    };
    // Re-read inside the store, so a blob that changed state since the lookup above
    // fails there rather than under a stale `ETag`.
    let read = store
        .read(&scope, &hash, range)
        .await
        .map_err(Problem::from)?;
    let body = Body::from_stream(read.body);
    let mut answer = Response::new(body);
    *answer.status_mut() = status;
    headers_of(&mut answer, &hash, &meta, &bytes, headers);
    Ok(answer)
}

/// Whether `via` is on for the household and the caller may view it, and it references
/// `hash`; every refusal is the same 404.
async fn allowed(
    ctx: &ModuleCtx,
    store: &BlobStore,
    principal: &HouseholdPrincipal,
    scope: &TxScope,
    hash: &BlobHash,
    via: &GlobalId,
) -> Result<(), Problem> {
    // The core has no household-module switch; its own objects (an export) are always
    // on when the caller views them.
    if via.module() != stube_sdk::CORE_ID
        && !ctx
            .household_modules()
            .is_enabled(principal.household_id(), via.module())
            .await?
    {
        return Err(not_found());
    }
    // One transaction for the authorization check and the reference lookup; the read
    // then only needs the row and the object.
    let mut tx = store.begin(scope).await.map_err(Problem::from)?;
    let view = match ctx
        .authz()?
        .check(&mut tx, principal, "view", &ObjectRef::from(via))
        .await
    {
        Ok(view) => view,
        // An undeclared type or permission fails closed, like a denial.
        Err(AuthzError::Undeclared { .. }) => false,
        Err(error) => return Err(Problem::internal(&error)),
    };
    let referenced = view
        && store
            .referenced(&mut tx, hash, via)
            .await
            .map_err(Problem::from)?;
    tx.rollback().await?;
    if referenced { Ok(()) } else { Err(not_found()) }
}

/// Sets the headers every blob answer carries.
fn headers_of(
    answer: &mut Response,
    hash: &BlobHash,
    meta: &BlobMeta,
    bytes: &std::ops::Range<u64>,
    request: &HeaderMap,
) {
    let partial = *bytes != (0..meta.size);
    let target = answer.headers_mut();
    target.insert(ETAG, etag(hash));
    target.insert(CACHE_CONTROL, IMMUTABLE);
    target.insert(
        STUBE_BLAKE3,
        HeaderValue::from_str(&hash.to_string()).unwrap_or_else(|_| HeaderValue::from_static("")),
    );
    target.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    target.insert(
        CONTENT_TYPE,
        meta.media_type
            .as_deref()
            .and_then(|media_type| HeaderValue::from_str(media_type).ok())
            .unwrap_or_else(|| HeaderValue::from_static("application/octet-stream")),
    );
    target.insert(
        CONTENT_LENGTH,
        HeaderValue::from_str(&bytes.end.saturating_sub(bytes.start).to_string())
            .unwrap_or_else(|_| HeaderValue::from_static("0")),
    );
    if partial {
        target.insert(
            CONTENT_RANGE,
            HeaderValue::from_str(&format!(
                "bytes {}-{}/{}",
                bytes.start,
                bytes.end.saturating_sub(1),
                meta.size
            ))
            .unwrap_or_else(|_| HeaderValue::from_static("bytes */0")),
        );
    }
    if wants_sha256(request) {
        let digest = base64::engine::general_purpose::STANDARD.encode(meta.sha256);
        if let Ok(value) = HeaderValue::from_str(&format!("sha-256=:{digest}:")) {
            target.insert(REPR_DIGEST, value);
        }
    }
}

/// The `via` owner, or `not-found`: without one nothing authorizes the read.
fn via_of(query: &ReadQuery) -> Result<GlobalId, Problem> {
    query
        .via
        .as_deref()
        .and_then(|via| via.parse().ok())
        .ok_or_else(not_found)
}

/// The same 404 an unknown hash gets.
fn not_found() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn etag(hash: &BlobHash) -> HeaderValue {
    HeaderValue::from_str(&format!("\"{hash}\""))
        .unwrap_or_else(|_| HeaderValue::from_static("\"\""))
}

/// Whether a matching `If-None-Match` lets the request be answered with 304.
fn not_modified(headers: &HeaderMap, tag: &HeaderValue) -> bool {
    headers.get_all(IF_NONE_MATCH).iter().any(|value| {
        value.to_str().is_ok_and(|value| {
            value.split(',').any(|candidate| {
                let candidate = candidate.trim();
                candidate == "*" || tag.as_bytes() == candidate.trim_start_matches("W/").as_bytes()
            })
        })
    })
}

/// The byte range the request selects: what `Range` asks for, unless `If-Range` names
/// another representation.
fn range_of(headers: &HeaderMap, tag: &HeaderValue) -> ByteRange {
    if let Some(if_range) = headers.get(IF_RANGE) {
        // A strong comparison: a weak validator never matches (RFC 9110 §13.1.5).
        let matches = if_range
            .to_str()
            .is_ok_and(|value| tag.as_bytes() == value.trim().as_bytes());
        if !matches {
            return ByteRange::Full;
        }
    }
    headers
        .get(RANGE)
        .and_then(|value| value.to_str().ok())
        .map_or(ByteRange::Full, parse_range)
}

/// One byte range of RFC 9110 (`bytes=1000-1999`, `bytes=1000-`, `bytes=-500`); several
/// ranges, or anything malformed, select the whole blob.
fn parse_range(value: &str) -> ByteRange {
    let Some(spec) = value.strip_prefix("bytes=") else {
        return ByteRange::Full;
    };
    let mut specs = spec.split(',');
    let Some(only) = specs.next().map(str::trim) else {
        return ByteRange::Full;
    };
    if specs.next().is_some() {
        return ByteRange::Full;
    }
    let Some((first, last)) = only.split_once('-') else {
        return ByteRange::Full;
    };
    let parse = |text: &str| text.trim().parse::<u64>().ok();
    match (first.trim(), last.trim()) {
        ("", suffix) => parse(suffix).map_or(ByteRange::Full, ByteRange::Suffix),
        (first, "") => parse(first).map_or(ByteRange::Full, ByteRange::StartingAt),
        (first, last) => match (parse(first), parse(last)) {
            (Some(first), Some(last)) if first <= last => ByteRange::Bounded { first, last },
            _ => ByteRange::Full,
        },
    }
}

/// Whether the client asked for a SHA-256 `Repr-Digest`.
fn wants_sha256(headers: &HeaderMap) -> bool {
    headers.get_all(WANT_REPR_DIGEST).iter().any(|value| {
        value.to_str().is_ok_and(|value| {
            value.split(',').any(|item| {
                item.split('=')
                    .next()
                    .is_some_and(|name| name.trim().eq_ignore_ascii_case("sha-256"))
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validators_and_digest_wishes_compare_by_name() {
        let tag = HeaderValue::from_static("\"abc\"");
        let mut headers = HeaderMap::new();
        headers.insert(IF_NONE_MATCH, HeaderValue::from_static("\"abc\""));
        assert!(not_modified(&headers, &tag));
        headers.insert(IF_NONE_MATCH, HeaderValue::from_static("W/\"abc\""));
        assert!(not_modified(&headers, &tag), "If-None-Match is weak");
        headers.insert(IF_NONE_MATCH, HeaderValue::from_static("*"));
        assert!(not_modified(&headers, &tag));
        headers.insert(IF_NONE_MATCH, HeaderValue::from_static("\"other\""));
        assert!(!not_modified(&headers, &tag));

        let mut headers = HeaderMap::new();
        headers.insert(WANT_REPR_DIGEST, HeaderValue::from_static("sha-256x=1"));
        assert!(!wants_sha256(&headers));
        headers.insert(WANT_REPR_DIGEST, HeaderValue::from_static("SHA-256=10"));
        assert!(wants_sha256(&headers));
    }

    #[test]
    fn range_header_selects_one_range_or_the_whole_blob() {
        assert_eq!(
            parse_range("bytes=0-499"),
            ByteRange::Bounded {
                first: 0,
                last: 499
            }
        );
        assert_eq!(parse_range("bytes=500-"), ByteRange::StartingAt(500));
        assert_eq!(parse_range("bytes=-500"), ByteRange::Suffix(500));
        // Several ranges, units other than bytes, and malformed values serve everything.
        for value in [
            "bytes=0-1,4-5",
            "items=0-1",
            "bytes=",
            "bytes=a-b",
            "bytes=9-4",
            "0-1",
        ] {
            assert_eq!(parse_range(value), ByteRange::Full, "{value}");
        }
    }
}

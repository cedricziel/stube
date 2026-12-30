//! Downloads (files design D7): `GET` and `HEAD /files/{id}/content`,
//! with single byte ranges, `If-Range`, `If-None-Match` and `If-Match`, and the headers
//! that keep stored content from running in the shell's origin.

use std::ops::Range;

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{
    ACCEPT_RANGES, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE,
    CONTENT_SECURITY_POLICY, CONTENT_TYPE, ETAG, IF_RANGE, LAST_MODIFIED,
};
use http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_encode};
use serde::Deserialize;
use stube_sdk::authz::ObjectRef;
use stube_sdk::conditional::{ETag, IfMatch, IfNoneMatch, IfNoneMatchFailed};
use stube_sdk::content::{ContentMeta, ContentRead, ContentReader, Presence};
use stube_sdk::db::sqlx;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder};
use stube_sdk::openapi::openapi::{Response as ApiResponse, Schema};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{
    BlobHash, ByteRange, ByteStream, CoreProblem, FieldError, GlobalId, IdError, ModuleCtx,
    Principal, PrincipalKind, Problem, RouteMeta, RouteSpec,
};
use time::format_description::FormatItem;
use time::macros::format_description;
use time::{OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::describe::{bytes, query, request_header, with_header};
use crate::external::{self, Opened, Reader};
use crate::scan::problem_response;
use crate::tree::{Chain, Kind, global_id};

/// `Cross-Origin-Resource-Policy`, the web shell's origin is the only one that may embed
/// a download.
const CROSS_ORIGIN_RESOURCE_POLICY: HeaderName =
    HeaderName::from_static("cross-origin-resource-policy");
/// `X-Content-Type-Options`.
const X_CONTENT_TYPE_OPTIONS: HeaderName = HeaderName::from_static("x-content-type-options");

/// The CSP of every content response: the bytes are a document no origin may run.
const SANDBOX: HeaderValue =
    HeaderValue::from_static("sandbox; default-src 'none'; img-src 'self'; media-src 'self'");

/// `Cache-Control` of a file's content: private, and revalidated every time because the
/// content version can change under the same URL.
const REVALIDATE: HeaderValue = HeaderValue::from_static("private, no-cache");

/// RFC 5987 `attr-char`: alphanumerics and `-._~` stay as they are.
const ATTR_CHAR: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// IMF-fixdate, the `Last-Modified` format of RFC 9110 §5.6.7.
const IMF_FIXDATE: &[FormatItem<'static>] = format_description!(
    "[weekday repr:short], [day] [month repr:short] [year] [hour]:[minute]:[second] GMT"
);

/// The query of a download; `?disposition=inline` asks for display where the media type
/// allows it.
#[derive(Debug, Default, Deserialize)]
pub struct DownloadQuery {
    /// `inline` or `attachment`; the default is `attachment`.
    pub disposition: Option<String>,
}

/// A `m_files.nodes` row as a download needs it: kind, name, origin, blob hash, media
/// type, content version, node mtime and content mtime.
type NodeRow = (
    String,
    String,
    String,
    Option<Vec<u8>>,
    Option<String>,
    i64,
    OffsetDateTime,
    OffsetDateTime,
);

/// A file's content columns.
#[derive(Debug)]
pub(crate) struct Node {
    kind: Kind,
    pub(crate) name: String,
    /// `managed` or `external`.
    origin: String,
    blob_hash: Option<Vec<u8>>,
    media_type: Option<String>,
    content_version: i64,
    modified_at: OffsetDateTime,
    content_modified_at: OffsetDateTime,
}

impl Node {
    /// The blob this file's content lives in; `None` for a file whose bytes are not in
    /// blob storage.
    fn hash(&self) -> Option<BlobHash> {
        if self.origin != "managed" {
            return None;
        }
        let bytes = self.blob_hash.as_ref()?;
        let hash: [u8; 32] = bytes.as_slice().try_into().ok()?;
        Some(BlobHash::from_bytes(hash))
    }

    /// The media type of the content.
    pub(crate) fn media_type(&self) -> &str {
        self.media_type.as_deref().unwrap_or(OCTET_STREAM)
    }
}

/// Where a file's bytes are.
enum Source {
    /// In blob storage.
    Blob(BlobHash),
    /// On a mounted folder, opened.
    Mounted(Opened),
}

/// A live file whose bytes can be read.
pub(crate) struct Readable {
    pub(crate) node: Node,
    source: Source,
}

impl Readable {
    /// The source of `node`. Whoever calls this has checked that it may be read.
    async fn of(ctx: &ModuleCtx, scope: &TxScope, id: Uuid, node: Node) -> Result<Self, Problem> {
        if node.kind != Kind::File {
            return Err(not_found());
        }
        let source = if node.origin == "external" {
            Source::Mounted(external::open(ctx, scope, id).await?)
        } else {
            Source::Blob(node.hash().ok_or_else(not_found)?)
        };
        Ok(Self { node, source })
    }

    fn tag(&self) -> ETag {
        match &self.source {
            Source::Blob(_) => {
                ETag::strong(u64::try_from(self.node.content_version).unwrap_or_default())
            }
            Source::Mounted(opened) => opened.tag(),
        }
    }

    fn modified_at(&self) -> OffsetDateTime {
        match &self.source {
            Source::Blob(_) => self.node.modified_at,
            Source::Mounted(opened) => opened.modified_at(),
        }
    }

    /// The whole size, the range read and its bytes.
    pub(crate) async fn read(
        self,
        ctx: &ModuleCtx,
        scope: &TxScope,
        owner: &GlobalId,
        range: ByteRange,
    ) -> Result<(u64, Range<u64>, ByteStream), Problem> {
        match self.source {
            Source::Blob(hash) => {
                let read = ctx
                    .blobs()
                    .map_err(|error| Problem::internal(&error))?
                    .read(scope, owner, &hash, range)
                    .await
                    .map_err(Problem::from)?;
                Ok((read.meta.size, read.range, read.body))
            }
            Source::Mounted(opened) => {
                let size = opened.size();
                let (range, body) = opened.read(range).await?;
                Ok((size, range, body))
            }
        }
    }
}

/// The media type of a file nobody named one for.
const OCTET_STREAM: &str = "application/octet-stream";

/// `GET /files/{id}/content`.
async fn download_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(id): Path<Uuid>,
    Query(query): Query<DownloadQuery>,
    headers: HeaderMap,
    if_match: IfMatch,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    download(
        &ctx,
        &principal,
        id,
        &query,
        &headers,
        &if_match,
        &if_none_match,
    )
    .await
}

/// Answers a download of file `id`.
///
/// # Errors
///
/// `not-found` for a missing, trashed or invisible file, `forbidden` never (a read of an
/// object the caller cannot see is `404`), `412 precondition-failed` for a stale
/// `If-Match`, `416 blobs:range-not-satisfiable` for a range outside the content,
/// `validation` for an unknown `disposition`.
pub async fn download(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    query: &DownloadQuery,
    headers: &HeaderMap,
    if_match: &IfMatch,
    if_none_match: &IfNoneMatch,
) -> Result<Response, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let file = authorized_file(ctx, principal, &scope, id).await?;

    // The query is validated after the permission check, like the conditions below: a
    // caller who cannot see the file gets `404`, never `400`.
    let inline = wants_inline(query)?;
    let (tag, modified_at) = (file.tag(), file.modified_at());
    if_match.check(&tag)?;
    if let Err(failed) = if_none_match.check(&tag) {
        return match failed {
            IfNoneMatchFailed::NotModified(not_modified) => {
                let mut answer = not_modified.into_response();
                let target = answer.headers_mut();
                target.insert(LAST_MODIFIED, http_date(modified_at));
                safety(target);
                Ok(answer)
            }
            IfNoneMatchFailed::PreconditionFailed(problem) => Err(problem),
        };
    }

    let range = requested_range(headers, &tag);
    let ranged = !matches!(range, ByteRange::Full);
    let owner = owner_of(id)?;
    let (name, kind) = (file.node.name.clone(), file.node.media_type().to_owned());
    let (size, bytes, body) = file.read(ctx, &scope, &owner, range).await?;
    let mut answer = Response::new(Body::from_stream(body));
    *answer.status_mut() = if ranged {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    let target = answer.headers_mut();
    target.insert(ETAG, tag.header_value());
    target.insert(LAST_MODIFIED, http_date(modified_at));
    target.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    target.insert(CONTENT_TYPE, media_type(&kind));
    target.insert(
        CONTENT_LENGTH,
        HeaderValue::from_str(&bytes.end.saturating_sub(bytes.start).to_string())
            .unwrap_or_else(|_| HeaderValue::from_static("0")),
    );
    if ranged {
        target.insert(
            CONTENT_RANGE,
            HeaderValue::from_str(&format!(
                "bytes {}-{}/{size}",
                bytes.start,
                bytes.end.saturating_sub(1)
            ))
            .unwrap_or_else(|_| HeaderValue::from_static("bytes */0")),
        );
    }
    target.insert(
        CONTENT_DISPOSITION,
        content_disposition(inline, &kind, &name),
    );
    safety(target);
    Ok(answer)
}

/// The file `id`, once `principal` may see it. A share link never reads a mounted file.
pub(crate) async fn authorized_file(
    ctx: &ModuleCtx,
    principal: &Principal,
    scope: &TxScope,
    id: Uuid,
) -> Result<Readable, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let node = live_node(&mut tx, id).await?;
    let object = node_object(id);
    let allowed = ctx
        .authz()?
        .check(&mut tx, principal, "view", &object)
        .await?;
    tx.rollback().await?;
    if !allowed || (node.origin == "external" && principal.kind() == PrincipalKind::Link) {
        return Err(not_found());
    }
    Readable::of(ctx, scope, id, node).await
}

pub(crate) async fn bounded_content(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: &GlobalId,
    limit: usize,
) -> Result<(String, Vec<u8>, ETag), Problem> {
    use futures_util::TryStreamExt as _;

    if id.module() != crate::MODULE_ID || id.type_name() != "file" {
        return Err(not_found());
    }
    let scope = TxScope::from_principal(principal)?;
    let file = authorized_file(ctx, principal, &scope, id.uuid()).await?;
    let (tag, media_type) = (file.tag(), file.node.media_type().to_owned());
    let (size, _, mut body) = file.read(ctx, &scope, id, ByteRange::Full).await?;
    let too_large = || {
        Problem::core(CoreProblem::PayloadTooLarge).with_detail(format!(
            "Download via /api/files/v1/files/{}/content",
            id.uuid()
        ))
    };
    if size > limit as u64 {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = body
        .try_next()
        .await
        .map_err(|error| Problem::internal(&error))?
    {
        if chunk.len() > limit - bytes.len() {
            return Err(too_large());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((media_type, bytes, tag))
}

/// The files for other modules. A mounted one is read for someone with an account, and for jobs
/// one at a time while its admins allow it. A share link reaches no original on a disk (files
/// design D29).
pub(crate) struct FileContent;

impl stube_sdk::ContentSource for FileContent {
    fn object_type(&self) -> &'static str {
        "files/file"
    }

    fn open<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        id: &'a GlobalId,
        range: ByteRange,
    ) -> stube_sdk::BoxFuture<'a, Result<ContentRead, Problem>> {
        Box::pin(content(ctx, scope, id, range, None))
    }

    fn open_for<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        id: &'a GlobalId,
        range: ByteRange,
        reader: ContentReader,
    ) -> stube_sdk::BoxFuture<'a, Result<ContentRead, Problem>> {
        let mounted = match reader {
            ContentReader::Account => Some(Reader::Person),
            ContentReader::Background => Some(Reader::Background),
            _ => None,
        };
        Box::pin(content(ctx, scope, id, range, mounted))
    }

    /// From the rows alone, so a mount that is offline changes no answer.
    fn presence<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<Presence>, Problem>> {
        Box::pin(async move {
            let mut tx = ctx.begin(scope).await?;
            // Every household has a space from the start. Without one, its files are not here to
            // be asked about, and nothing may be called gone.
            let known: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM m_files.spaces \
                  WHERE household_id = core.current_household())",
            )
            .fetch_one(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
            if !known {
                return Ok(vec![Presence::Unknown; ids.len()]);
            }
            let nodes: Vec<Uuid> = ids.iter().map(GlobalId::uuid).collect();
            let chains = Chain::load_many(&mut tx, &nodes).await?;
            let missing = crate::missing::among(&mut tx, &nodes).await?;
            tx.rollback().await?;
            Ok(nodes
                .iter()
                .map(|id| match chains.get(id) {
                    // It can come back with the disk.
                    None if missing.contains(id) => Presence::Trashed,
                    None => Presence::Gone,
                    Some(chain) if chain.is_live() => Presence::Present,
                    Some(_) => Presence::Trashed,
                })
                .collect())
        })
    }
}

/// The bytes of file `id` in `range`; a mounted one is `not-found` without a reader
/// for `mounted` ones.
async fn content(
    ctx: &ModuleCtx,
    scope: &TxScope,
    id: &GlobalId,
    range: ByteRange,
    mounted: Option<Reader>,
) -> Result<ContentRead, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let node = live_node(&mut tx, id.uuid()).await?;
    tx.rollback().await?;
    if node.kind != Kind::File {
        return Err(not_found());
    }
    if node.origin != "managed" {
        let reader = mounted.ok_or_else(not_found)?;
        let opened = external::open_for(ctx, scope, id.uuid(), reader).await?;
        let etag = opened.tag().header_value();
        let etag = etag.to_str().map_err(|error| Problem::internal(&error))?;
        let meta = ContentMeta::new(
            opened.size(),
            node.media_type,
            etag.to_owned(),
            opened.modified_at(),
        );
        let (range, body) = opened.read(range).await?;
        return Ok(ContentRead::new(meta, range, body));
    }
    let hash = node.hash().ok_or_else(not_found)?;
    let read = ctx
        .blobs()
        .map_err(|error| Problem::internal(&error))?
        .read(scope, id, &hash, range)
        .await
        .map_err(Problem::from)?;
    let etag = format!("\"c{}-{hash:.16}\"", node.content_version);
    let meta = ContentMeta::new(
        read.meta.size,
        node.media_type,
        etag,
        node.content_modified_at,
    )
    .with_hash(hash);
    Ok(ContentRead::new(meta, read.range, read.body))
}

/// The live file `id`: its content and media type, or `None` when the core keeps no
/// content of it, as for a mounted file. A folder is not a file, so it is not found.
pub(crate) async fn live_file(
    tx: &mut HouseholdTx,
    id: Uuid,
) -> Result<Option<(BlobHash, String)>, Problem> {
    let node = live_node(tx, id).await?;
    if node.kind != Kind::File {
        return Err(not_found());
    }
    let media_type = essence(node.media_type());
    Ok(node.hash().map(|hash| (hash, media_type)))
}

async fn live_node(tx: &mut HouseholdTx, id: Uuid) -> Result<Node, Problem> {
    let node = node(tx, id).await?.ok_or_else(not_found)?;
    if Chain::load(tx, id)
        .await?
        .is_some_and(|chain| chain.is_live())
    {
        Ok(node)
    } else {
        Err(not_found())
    }
}

/// The content columns of node `id`, if it exists in the transaction's household.
async fn node(tx: &mut HouseholdTx, id: Uuid) -> Result<Option<Node>, Problem> {
    let row: Option<NodeRow> = sqlx::query_as(
        "SELECT kind, name, origin, blob_hash, media_type, content_version, modified_at, \
                COALESCE(content_modified_at, modified_at) \
             FROM m_files.nodes WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    row.map(
        |(
            kind,
            name,
            origin,
            blob_hash,
            media_type,
            content_version,
            modified_at,
            content_modified_at,
        )| {
            Ok(Node {
                kind: Kind::parse(&kind)?,
                name,
                origin,
                blob_hash,
                media_type,
                content_version,
                modified_at,
                content_modified_at,
            })
        },
    )
    .transpose()
}

/// The same `404` an unknown, trashed or invisible file gets.
fn not_found() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

/// The authorization object of a file.
fn node_object(id: Uuid) -> ObjectRef {
    ObjectRef::new("files/file", id)
}

/// The blob-storage owner of a file's content, `stube:files:file:<id>`.
pub(crate) fn owner_of(id: Uuid) -> Result<GlobalId, Problem> {
    global_id(Kind::File, id)
        .parse()
        .map_err(|e: IdError| Problem::internal(&e))
}

/// Whether `?disposition` asks for inline display.
fn wants_inline(query: &DownloadQuery) -> Result<bool, Problem> {
    match query.disposition.as_deref() {
        None | Some("attachment") => Ok(false),
        Some("inline") => Ok(true),
        Some(_) => Err(Problem::validation([FieldError::new(
            "/disposition",
            "expected `inline` or `attachment`",
        )])),
    }
}

/// The media types that may be displayed inline (files design D7); HTML, SVG, XML and
/// everything else stay `attachment`, because the shell shares the origin.
fn inline_allowed(media_type: &str) -> bool {
    let essence = essence(media_type);
    matches!(
        essence.as_str(),
        "image/png"
            | "image/jpeg"
            | "image/gif"
            | "image/webp"
            | "image/avif"
            | "application/pdf"
            | "text/plain"
    ) || essence.starts_with("audio/")
        || essence.starts_with("video/")
}

/// The media type without its parameters, lowercased.
pub(crate) fn essence(media_type: &str) -> String {
    media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

/// A header value for `media_type`, falling back to `octet-stream` when the stored value
/// is not a valid header.
fn media_type(media_type: &str) -> HeaderValue {
    HeaderValue::from_str(media_type).unwrap_or_else(|_| HeaderValue::from_static(OCTET_STREAM))
}

/// The RFC 6266 `Content-Disposition`: an ASCII fallback and the UTF-8 name percent
/// encoded. `inline` needs an allow-listed media type.
pub(crate) fn content_disposition(inline: bool, media_type: &str, name: &str) -> HeaderValue {
    let kind = if inline && inline_allowed(media_type) {
        "inline"
    } else {
        "attachment"
    };
    let fallback: String = name
        .chars()
        .map(|c| match c {
            '"' | '\\' => '_',
            c if c.is_ascii() && !c.is_ascii_control() => c,
            _ => '_',
        })
        .collect();
    let extended = percent_encode(name.as_bytes(), ATTR_CHAR);
    HeaderValue::from_str(&format!(
        "{kind}; filename=\"{fallback}\"; filename*=UTF-8''{extended}"
    ))
    .unwrap_or_else(|_| HeaderValue::from_static("attachment"))
}

/// The headers that keep a stored file out of the shell's origin (files design D7).
pub(crate) fn safety(target: &mut HeaderMap) {
    target.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    target.insert(CONTENT_SECURITY_POLICY, SANDBOX.clone());
    target.insert(
        CROSS_ORIGIN_RESOURCE_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    target.insert(CACHE_CONTROL, REVALIDATE.clone());
}

/// `at` as an IMF-fixdate (`Last-Modified`).
pub(crate) fn http_date(at: OffsetDateTime) -> HeaderValue {
    at.to_offset(UtcOffset::UTC)
        .format(IMF_FIXDATE)
        .ok()
        .and_then(|date| HeaderValue::from_str(&date).ok())
        .unwrap_or_else(|| HeaderValue::from_static("Thu, 01 Jan 1970 00:00:00 GMT"))
}

/// The byte range the request selects: what `Range` asks for, unless `If-Range` names
/// another representation (RFC 9110 §13.1.5).
fn requested_range(headers: &HeaderMap, tag: &ETag) -> ByteRange {
    if let Some(if_range) = headers.get(IF_RANGE) {
        // A strong comparison: a weak or stale validator serves the whole representation.
        let matches = if_range
            .to_str()
            .is_ok_and(|value| tag.header_value().as_bytes() == value.trim().as_bytes());
        if !matches {
            return ByteRange::Full;
        }
    }
    headers
        .get(http::header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map_or(ByteRange::Full, parse_range)
}

/// One byte range of RFC 9110 (`bytes=1000-1999`, `bytes=1000-`, `bytes=-500`); several
/// ranges, or anything malformed, select the whole representation.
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

/// The download routes of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    [Method::GET, Method::HEAD]
        .into_iter()
        .map(|method| {
            let operation_id = if method == Method::GET {
                "downloadFile"
            } else {
                "headFile"
            };
            let op = operation(&method, operation_id);
            let meta = RouteMeta::rest(&method).streaming();
            RouteSpec::new(1, method, "/files/{id}/content", get(download_route), op)
                .with_meta(meta)
        })
        .collect()
}

/// `downloadFile`, or `headFile`, which has the same answers without the content.
fn operation(method: &Method, id: &str) -> Operation {
    let content = |description: &str| {
        let answer = if method == Method::HEAD {
            ApiResponse::new(description)
        } else {
            bytes(description, OCTET_STREAM)
        };
        with_header(
            with_header(answer, "ETag", "The version of the content"),
            "Accept-Ranges",
            "Always `bytes`",
        )
    };
    let disposition = serde_json::from_value::<Schema>(
        serde_json::json!({ "type": "string", "enum": ["inline", "attachment"] }),
    )
    .unwrap_or_default();
    OperationBuilder::new()
        .operation_id(Some(id))
        .description(Some(
            "The content of a file, with its own media type. A file of a mount is not served.",
        ))
        .tag("files")
        .parameter(query(
            "disposition",
            "`inline` shows a type that is safe to show; `attachment`, the default, saves it",
            disposition,
        ))
        .parameter(request_header("Range", "One range, such as `bytes=0-1023`"))
        .parameter(request_header(
            "If-Range",
            "The range applies only while the content has this `ETag`",
        ))
        .parameter(request_header("If-Match", "Refuse other content than this"))
        .parameter(request_header(
            "If-None-Match",
            "The `ETag` the client holds",
        ))
        .response("200", content("The whole content"))
        .response(
            "206",
            with_header(
                content("The range"),
                "Content-Range",
                "The bytes sent and the size of the file",
            ),
        )
        .response("304", ApiResponse::new("Nothing changed since that `ETag`"))
        .response("404", problem_response("No such file"))
        .response(
            "412",
            problem_response("The content is not that of `If-Match`"),
        )
        .response("416", problem_response("The range is outside the file"))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_range_is_parsed_and_several_are_ignored() {
        assert_eq!(
            parse_range("bytes=0-499"),
            ByteRange::Bounded {
                first: 0,
                last: 499
            }
        );
        assert_eq!(parse_range("bytes=500-"), ByteRange::StartingAt(500));
        assert_eq!(parse_range("bytes=-500"), ByteRange::Suffix(500));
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

    #[test]
    fn inline_needs_an_allow_listed_media_type() {
        assert!(inline_allowed("image/jpeg"));
        assert!(inline_allowed("video/mp4; codecs=avc1"));
        assert!(inline_allowed("TEXT/PLAIN"));
        for media_type in [
            "text/html",
            "image/svg+xml",
            "application/xml",
            "application/octet-stream",
        ] {
            assert!(!inline_allowed(media_type), "{media_type}");
        }
    }

    #[test]
    fn disposition_carries_an_ascii_fallback_and_the_utf8_name() {
        let header = content_disposition(false, "text/html", "Seite \"1\".html");
        assert_eq!(
            header.to_str().unwrap(),
            "attachment; filename=\"Seite _1_.html\"; filename*=UTF-8''Seite%20%221%22.html"
        );
        let inline = content_disposition(true, "image/png", "Bild.png");
        assert!(inline.to_str().unwrap().starts_with("inline; "));
        let not_allowed = content_disposition(true, "text/html", "page.html");
        assert!(not_allowed.to_str().unwrap().starts_with("attachment; "));
    }

    #[test]
    fn dates_use_the_imf_fixdate_of_the_wire() {
        let at = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        assert_eq!(http_date(at), "Tue, 14 Nov 2023 22:13:20 GMT");
    }
}

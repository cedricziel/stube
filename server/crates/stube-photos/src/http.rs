//! REST routes for the Photos timeline.

use std::collections::HashSet;
use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use stube_sdk::authz::ObjectRef;
use stube_sdk::blobs::{BlobError, ByteRange};
use stube_sdk::conditional::{ETag, IfNoneMatch, IfNoneMatchFailed};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::language::VARY_BY_LANGUAGE;
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::header::Header;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::{
    Components, Content, ObjectBuilder, Ref, RefOr, Required, Response as ApiResponse, Schema,
    SchemaFormat, Type,
};
use stube_sdk::principal::{Principal, PrincipalKind};
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use stube_sdk::route::{RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{Id, IdempotencyMode, ModuleCtx};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::assets;
use crate::config::PhotosConfig;
use crate::copies::Listed;
use crate::intelligence::{Hook, Person, PhotoIntelligence, Wants, with_wants};
use crate::library::library_ids;
use crate::lookup::{self, PhotosLookupRequest, PhotosLookupResult};
use crate::map::Area;
use crate::motion;
use crate::pairing::{self, Candidate, Kind};
use crate::state::{self, PhotosSetStateResult};
use crate::timeline::{self, AssetKind, BucketList, TimelineView};

#[derive(Debug, Default, Deserialize)]
struct TimelineQuery {
    view: Option<String>,
    kind: Option<String>,
    person: Option<String>,
    bbox: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct ThumbnailQuery {
    v: Option<String>,
    #[serde(default)]
    include_hidden: bool,
}

#[derive(Debug, Default, Deserialize)]
struct AssetQuery {
    #[serde(default)]
    include_hidden: bool,
}

#[derive(Debug, Default, Deserialize)]
struct MotionQuery {
    #[serde(default)]
    include_hidden: bool,
}

#[derive(Debug, Serialize, ToSchema)]
struct PhotosTimelineBucketList {
    buckets: Vec<PhotosTimelineBucket>,
}

#[derive(Debug, Serialize, ToSchema)]
struct PhotosTimelineBucket {
    key: String,
    count: u64,
    etag: String,
}

#[derive(Debug, Serialize, ToSchema)]
struct PhotosTimelineBucketContents {
    items: Vec<PhotosTimelineBucketItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosTimelineBucketItem {
    pub(crate) id: String,
    /// In an album, who added it: `stube:core:account:<uuid>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) added_by: Option<String>,
    /// In an album, true when somebody else added it since the caller's last look; else absent.
    #[serde(rename = "new", skip_serializing_if = "Option::is_none")]
    pub(crate) is_new: Option<bool>,
    pub(crate) taken_local: String,
    /// True when no capture date is known: `taken_local` is then a time of the file in UTC, and
    /// only its day is shown. Else absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) no_capture_date: Option<bool>,
    pub(crate) w: Option<i32>,
    pub(crate) h: Option<i32>,
    pub(crate) kind: String,
    pub(crate) duration_ms: Option<i32>,
    pub(crate) favourite: bool,
    /// Whether the caller archived the asset; the caller's own state, as `favourite` is.
    pub(crate) archived: bool,
    pub(crate) thumbhash: Option<String>,
    pub(crate) thumb_v: String,
    /// True when `GET /assets/{id}/motion` would serve this caller the Live Photo's clip.
    pub(crate) has_motion: bool,
}

#[derive(sqlx::FromRow)]
pub(crate) struct PhotosTimelineBucketItemRow {
    pub(crate) id: Uuid,
    pub(crate) taken_local: time::PrimitiveDateTime,
    pub(crate) no_capture_date: bool,
    pub(crate) width: Option<i32>,
    pub(crate) height: Option<i32>,
    pub(crate) kind: String,
    pub(crate) duration_ms: Option<i32>,
    pub(crate) favourite: bool,
    pub(crate) archived: bool,
    pub(crate) thumbhash: Option<Vec<u8>>,
    pub(crate) thumb_v: String,
}

/// The REST routes of `/api/photos/v1`. `hook` knows the photos of a person.
#[must_use]
pub(crate) fn routes(hook: &Hook) -> Vec<RouteSpec> {
    let meta = RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read);
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/timeline/buckets",
            get({
                let hook = hook.clone();
                move |ctx, principal, query, tag| {
                    bucket_list_route(hook.clone(), ctx, principal, query, tag)
                }
            }),
            list_operation(),
        )
        .with_components(list_components())
        .with_meta(meta.clone()),
        RouteSpec::new(
            1,
            Method::GET,
            "/timeline/buckets/{key}",
            get({
                let hook = hook.clone();
                move |ctx, principal, key, query, tag| {
                    bucket_contents_route(hook.clone(), ctx, principal, key, query, tag)
                }
            }),
            contents_operation(),
        )
        .with_components(contents_components())
        .with_meta(meta),
        RouteSpec::new(
            1,
            Method::GET,
            "/assets/{id}/thumbnail/{variant}",
            get(thumbnail_route),
            thumbnail_operation(),
        )
        .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read)),
        RouteSpec::new(
            1,
            Method::GET,
            "/assets/{id}/motion",
            get(motion_route),
            motion_operation(),
        )
        .with_meta(
            RouteMeta::rest(&Method::GET)
                .with_scope(ScopeLevel::Read)
                .streaming(),
        ),
        RouteSpec::new(
            1,
            Method::GET,
            "/assets/{id}/original",
            get(original_route),
            original_operation(),
        )
        .with_meta(
            RouteMeta::rest(&Method::GET)
                .with_scope(ScopeLevel::Read)
                .streaming(),
        ),
        RouteSpec::new(
            1,
            Method::POST,
            "/assets/lookup",
            post(lookup_route),
            lookup_operation(),
        )
        .with_components(lookup::components())
        .with_meta(
            RouteMeta::rest(&Method::POST)
                .with_scope(ScopeLevel::Read)
                .with_idempotency(IdempotencyMode::None),
        ),
        RouteSpec::new(
            1,
            Method::POST,
            "/assets/state",
            post(state_route),
            state_operation(),
        )
        .with_components(state::components())
        .with_meta(RouteMeta::rest(&Method::POST).with_scope(ScopeLevel::Write)),
        RouteSpec::new(
            1,
            Method::GET,
            "/assets/{id}",
            get(asset_route),
            asset_operation(),
        )
        .with_components(assets::components())
        .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read)),
    ]
    .into_iter()
    .chain(crate::albums_rest::routes())
    .chain(crate::downloads::routes())
    .chain(crate::download_stream::routes())
    .chain(crate::phone_backups::routes())
    .collect()
}

fn lookup_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name(
            "PhotosLookupRequest",
        ))))
        .into(),
    );
    OperationBuilder::new()
        .operation_id(Some("lookupAssets"))
        .tag("photos")
        .request_body(Some(body))
        .response(
            "200",
            json_response(
                "The listed asset in the caller's library for each hash that has one",
                "PhotosLookupResult",
            ),
        )
        .response(
            "400",
            ApiResponse::new("More than 1000 hashes, or a hash that is not 64 hexadecimal digits"),
        )
        .response(
            "403",
            ApiResponse::new("Share links cannot look up the library"),
        )
        .build()
}

/// `POST /assets/lookup`: which of these content hashes the caller's library already holds.
///
/// A read, though it is a `POST`: the hashes do not fit a query string. The counterpart is
/// `photos_lookup` (task 10.2c).
async fn lookup_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    body: Bytes,
) -> Result<Json<PhotosLookupResult>, Problem> {
    lookup::ensure_member(&principal)?;
    let request: PhotosLookupRequest = serde_json::from_slice(&body)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    let scope = TxScope::from_principal(&principal)?;
    lookup::lookup(&ctx, &scope, &principal, &request)
        .await
        .map(Json)
}

fn state_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name(
            "PhotosSetStateRequest",
        ))))
        .into(),
    );
    OperationBuilder::new()
        .operation_id(Some("setAssetsState"))
        .tag("photos")
        .request_body(Some(body))
        .response(
            "200",
            json_response(
                "Whether each asset took the change; assets the caller cannot change are not-found",
                "PhotosSetStateResult",
            ),
        )
        .response(
            "400",
            ApiResponse::new(
                "No or more than 500 ids, an id that is not a global asset id, no flag, `hidden` \
                 or another unknown field",
            ),
        )
        .response(
            "403",
            ApiResponse::new("Share links and principals without an account cannot keep state"),
        )
        .build()
}

/// `POST /assets/state`: favourite or archive assets for the caller's own account.
///
/// The counterpart is `photos_set_state` (task 11.2b).
async fn state_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    body: Bytes,
) -> Result<Json<PhotosSetStateResult>, Problem> {
    state::ensure_member(&principal)?;
    let request = state::parse(&body)?;
    let scope = TxScope::from_principal(&principal)?;
    state::set_state(&ctx, &scope, &principal, &request)
        .await
        .map(Json)
}

fn asset_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some("The local Photos asset UUID".to_owned());
    id.schema = Some(string_schema());
    OperationBuilder::new()
        .operation_id(Some("getAsset"))
        .tag("photos")
        .parameter(id)
        .parameter(boolean_query_parameter(
            "include_hidden",
            "Allow a hidden asset after recent authentication; defaults to false",
        ))
        .response(
            "200",
            json_response("The asset's metadata as the caller may see it", "PhotosAsset"),
        )
        .response("400", ApiResponse::new("The asset id is not a UUID"))
        .response("401", ApiResponse::new("Recent authentication is required"))
        .response(
            "404",
            ApiResponse::new(
                "The asset is unknown, trashed, a Live Photo clip, hidden, or not visible to the caller",
            ),
        )
        .build()
}

async fn asset_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    Query(query): Query<AssetQuery>,
    asked: HeaderMap,
) -> Result<Response, Problem> {
    let scope = TxScope::from_principal(&principal)?;
    let hidden = query.include_hidden;
    Ok(if principal.kind() == PrincipalKind::Link {
        Json(assets::link::get_link_asset(&ctx, &scope, &principal, id, hidden).await?)
            .into_response()
    } else {
        let language = ctx.reader_language(&principal, &asked).await;
        let asset = assets::get_asset(&ctx, &scope, &principal, id, hidden, language).await?;
        (VARY_BY_LANGUAGE, Json(asset)).into_response()
    })
}

fn thumbnail_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some("The local Photos asset UUID".to_owned());
    id.schema = Some(string_schema());
    let mut variant = Parameter::new("variant");
    variant.parameter_in = ParameterIn::Path;
    variant.required = Required::True;
    variant.description = Some("thumb or preview".to_owned());
    variant.schema = Some(string_schema());
    OperationBuilder::new()
        .operation_id(Some("getAssetThumbnail"))
        .tag("photos")
        .parameter(id)
        .parameter(variant)
        .parameter(query_parameter(
            "v",
            "The derivative hash prefix for immutable caching",
        ))
        .parameter(boolean_query_parameter(
            "include_hidden",
            "Allow a hidden asset after recent authentication; defaults to false",
        ))
        .response("200", thumbnail_response())
        .response("304", ApiResponse::new("The derivative has not changed"))
        .response("401", ApiResponse::new("Recent authentication is required"))
        .response(
            "404",
            ApiResponse::new("The asset is not visible or its derivative is unavailable"),
        )
        .build()
}

fn motion_operation() -> stube_sdk::openapi::openapi::path::Operation {
    streamed_operation(&StreamedFile {
        operation_id: "getAssetMotion",
        id: "The local Photos asset UUID of the still",
        hidden: "Allow a hidden still or clip after recent authentication; defaults to false",
        noun: "clip",
        content_types: &["video/quicktime", "video/mp4"],
        whole: "The motion clip paired with the still",
        partial: "The requested byte range of the motion clip",
        not_found: "The still has no motion clip, or the caller cannot see the still or its clip",
    })
    .build()
}

fn original_operation() -> stube_sdk::openapi::openapi::path::Operation {
    streamed_operation(&StreamedFile {
        operation_id: "getAssetOriginal",
        id: "The local Photos asset UUID",
        hidden: "Allow a hidden asset after recent authentication; defaults to false",
        noun: "original",
        content_types: &["application/octet-stream"],
        whole: "The asset's original file",
        partial: "The requested byte range of the original file",
        not_found: "The asset is unknown, trashed, a Live Photo clip, hidden, not visible to the caller, or its file changed since it was read",
    })
    .response(
        "403",
        ApiResponse::new("Share links cannot download originals yet"),
    )
    .build()
}

/// How an operation that streams one file with byte ranges words its documentation.
struct StreamedFile {
    operation_id: &'static str,
    id: &'static str,
    hidden: &'static str,
    /// What the file is called in the headers and problems: `clip` or `original`.
    noun: &'static str,
    content_types: &'static [&'static str],
    whole: &'static str,
    partial: &'static str,
    not_found: &'static str,
}

fn streamed_operation(docs: &StreamedFile) -> OperationBuilder {
    let noun = docs.noun;
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some(docs.id.to_owned());
    id.schema = Some(string_schema());
    let header_parameter = |name: &str, description: &str| {
        let mut parameter = Parameter::new(name);
        parameter.parameter_in = ParameterIn::Header;
        parameter.required = Required::False;
        parameter.description = Some(description.to_owned());
        parameter.schema = Some(string_schema());
        parameter
    };
    let header = |description: &str| {
        let mut header = Header::new(string_schema());
        header.description = Some(description.to_owned());
        header
    };
    let file = |description: &str, content_range: bool| {
        let mut response = ApiResponse::builder().description(description);
        for content_type in docs.content_types {
            response = response.content(*content_type, Content::new(Some(binary())));
        }
        let mut response = response
            .header("Accept-Ranges", header("Always `bytes`"))
            .header("ETag", header(&format!("The {noun}'s strong entity tag")));
        if content_range {
            response = response.header(
                "Content-Range",
                header(&format!("The bytes returned and the {noun}'s size")),
            );
        }
        response.build()
    };
    OperationBuilder::new()
        .operation_id(Some(docs.operation_id))
        .tag("photos")
        .parameter(id)
        .parameter(header_parameter(
            "Range",
            "One byte range, such as `bytes=0-1023`",
        ))
        .parameter(header_parameter(
            "If-Range",
            &format!(
                "A strong entity tag; the range applies only when it matches the {noun}'s tag"
            ),
        ))
        .parameter(boolean_query_parameter("include_hidden", docs.hidden))
        .response("200", file(docs.whole, false))
        .response("206", file(docs.partial, true))
        .response("401", ApiResponse::new("Recent authentication is required"))
        .response("404", ApiResponse::new(docs.not_found))
        .response(
            "416",
            ApiResponse::builder()
                .description(format!("The range lies outside the {noun}"))
                .header(
                    "Content-Range",
                    header(&format!("`bytes */` and the {noun}'s size")),
                )
                .build(),
        )
        .response(
            "503",
            ApiResponse::builder()
                .description(format!(
                    "The file source holding the {noun} is unavailable; retry later"
                ))
                .header("Retry-After", header("Seconds to wait before retrying"))
                .build(),
        )
}

fn thumbnail_response() -> ApiResponse {
    ApiResponse::builder()
        .description("The authorized image derivative")
        .content("image/avif", Content::new(Some(binary())))
        .content("image/jpeg", Content::new(Some(binary())))
        .content("image/webp", Content::new(Some(binary())))
        .build()
}

async fn thumbnail_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path((id, variant)): Path<(Uuid, String)>,
    Query(query): Query<ThumbnailQuery>,
    headers: HeaderMap,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    if !matches!(variant.as_str(), "thumb" | "preview") {
        return Err(Problem::validation([FieldError::new(
            "/variant",
            "expected thumb or preview",
        )]));
    }
    let scope = TxScope::from_principal(&principal)?;
    let selected = select_authorized_derivative(
        &ctx,
        &scope,
        &principal,
        id,
        &variant,
        query.include_hidden,
        headers.get(header::ACCEPT),
    )
    .await?;
    let owner = stube_sdk::GlobalId::from_parts("photos", "asset", id)
        .map_err(|error| Problem::internal(&error))?;
    let opaque = selected.hash.to_string();
    let tag = ETag::new(opaque.clone()).ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    // Access through an album ends at the next request, so such a copy is checked each time.
    let immutable = selected.library
        && query
            .v
            .as_deref()
            .is_some_and(|version| version.len() == 12 && opaque.starts_with(version));
    if let Err(failure) = if_none_match.check(&tag) {
        let mut response = match failure {
            IfNoneMatchFailed::NotModified(response) => response.into_response(),
            IfNoneMatchFailed::PreconditionFailed(problem) => return Err(problem),
        };
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            if immutable {
                HeaderValue::from_static("private, max-age=31536000, immutable")
            } else {
                HeaderValue::from_static("private, no-cache")
            },
        );
        response
            .headers_mut()
            .insert(header::VARY, HeaderValue::from_static("Accept"));
        return Ok(response);
    }
    let blobs = ctx.blobs().map_err(|error| Problem::internal(&error))?;
    let blob = blobs
        .read(&scope, &owner, &selected.hash, ByteRange::Full)
        .await
        .map_err(|error| match error {
            BlobError::Unavailable(_) => Problem::from(error),
            _ => derivative_unavailable(),
        })?;
    let media_type = media_type(&selected.format);
    let link = principal.kind() == PrincipalKind::Link;
    let mut response = Response::new(axum::body::Body::from_stream(blob.body));
    *response.status_mut() = StatusCode::OK;
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(media_type));
    response.headers_mut().insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&blob.meta.size.to_string())
            .map_err(|error| Problem::internal(&error))?,
    );
    response
        .headers_mut()
        .insert(header::ETAG, tag.header_value());
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        if immutable {
            HeaderValue::from_static("private, max-age=31536000, immutable")
        } else {
            HeaderValue::from_static("private, no-cache")
        },
    );
    response
        .headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Accept"));
    if link {
        response
            .headers_mut()
            .insert(header::CONTENT_DISPOSITION, link_disposition(media_type));
    }
    Ok(response)
}

/// The name a link visitor's download gets: nothing of the owner's file name.
fn link_disposition(media_type: &str) -> HeaderValue {
    HeaderValue::from_static(match media_type {
        "image/webp" => "inline; filename=\"photo.webp\"",
        "image/avif" => "inline; filename=\"photo.avif\"",
        _ => "inline; filename=\"photo.jpg\"",
    })
}

/// `GET /assets/{id}/motion`: the clip paired with a Live Photo still.
///
/// The bytes are read with the clip's own asset as `via`, so the caller needs `view` on the
/// clip as well as on the still. Every refusal is the same `404`.
async fn motion_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    Query(query): Query<MotionQuery>,
    headers: HeaderMap,
) -> Result<Response, Problem> {
    // Links carry a clip only through an explicit companion permission (task 13.3), which
    // does not exist yet, so a link principal gets no motion even with `view` on both.
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let scope = TxScope::from_principal(&principal)?;
    let clip = paired_clip(&ctx, &scope, &principal, id, query.include_hidden).await?;
    // Without the extracted version's validator the bytes cannot be tied to the clip that
    // was checked, so nothing is read.
    let Some(stored_etag) = clip.file_etag.as_deref() else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    stream_file(&ctx, &scope, &headers, clip.id, clip.file_id, stored_etag).await
}

/// The CSP of every streamed file: the bytes are a document no origin may run.
pub(crate) const SANDBOX: &str = "sandbox; default-src 'none'; img-src 'self'; media-src 'self'";

/// `GET /assets/{id}/original`: the asset's own file, with byte ranges.
///
/// There is no MCP tool: the counterpart is the `photos/asset` resource (task 18.2).
async fn original_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    Query(query): Query<AssetQuery>,
    headers: HeaderMap,
) -> Result<Response, Problem> {
    // Single-asset links may download it and album links only with `link_allow_download`;
    // both need the link-to-object model of task 13.3, so every link is refused until then.
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let scope = TxScope::from_principal(&principal)?;
    let source =
        assets::original_source(&ctx, &scope, &principal, id, query.include_hidden).await?;
    // Without the extracted version's validator the bytes cannot be tied to the asset that
    // was checked, so nothing is read.
    let Some(stored_etag) = source.etag.as_deref() else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    let mut response = stream_file(&ctx, &scope, &headers, id, source.file, stored_etag).await?;
    let inline = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|media_type| media_type.to_str().ok())
        .is_some_and(inline_allowed);
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        content_disposition(inline, &source.name)?,
    );
    Ok(response)
}

/// The media types a browser may show inline from the shell's origin, as Files allows them
/// (files design D7); everything else, HEIC, SVG, HTML and XML included, is a download.
/// Promoting this to the SDK is a follow-up.
fn inline_allowed(media_type: &str) -> bool {
    let essence = media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    matches!(
        essence.as_str(),
        "image/jpeg" | "image/png" | "image/gif" | "image/webp" | "image/avif"
    ) || essence.starts_with("video/")
        || essence.starts_with("audio/")
}

/// The RFC 6266 `Content-Disposition` with the file's name only, never a path: an ASCII
/// `filename` fallback and the RFC 8187 `filename*` percent-encoded.
pub(crate) fn content_disposition(inline: bool, file_name: &str) -> Result<HeaderValue, Problem> {
    let kind = if inline { "inline" } else { "attachment" };
    let fallback: String = file_name
        .chars()
        .map(|c| match c {
            '"' | '\\' => '_',
            c if c.is_ascii() && !c.is_ascii_control() => c,
            _ => '_',
        })
        .collect();
    let encoded: String = file_name
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect();
    HeaderValue::from_str(&format!(
        "{kind}; filename=\"{fallback}\"; filename*=UTF-8''{encoded}"
    ))
    .map_err(|error| Problem::internal(&error))
}

/// Streams the file of asset `asset_id` with the range and validators of the request.
///
/// The bytes are read with the asset as `via`, so the caller needs `view` on the asset and
/// not on the file. `stored_etag` is the version the asset was extracted from; bytes of any
/// other version are refused, because `read_for` takes no version.
async fn stream_file(
    ctx: &ModuleCtx,
    scope: &TxScope,
    headers: &HeaderMap,
    asset_id: Uuid,
    file_id: Uuid,
    stored_etag: &str,
) -> Result<Response, Problem> {
    let range = requested_range(headers, stored_etag);
    let ranged = !matches!(range, ByteRange::Full);
    let asset = global_asset_id(asset_id)?;
    let file = stube_sdk::GlobalId::from_parts("files", "file", file_id)
        .map_err(|error| Problem::internal(&error))?;
    let read = ctx
        .content()
        .map_err(|error| Problem::internal(&error))?
        .read_for(scope, &file, &asset, range)
        .await
        .map_err(source_unavailable)?;
    if read.meta.etag != stored_etag {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let (size, bytes) = (read.meta.size, read.range.clone());
    let mut response = Response::new(axum::body::Body::from_stream(read.body));
    *response.status_mut() = if ranged {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    let target = response.headers_mut();
    target.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(tag) = HeaderValue::from_str(&read.meta.etag) {
        target.insert(header::ETAG, tag);
    }
    target.insert(
        header::CONTENT_TYPE,
        read.meta
            .media_type
            .as_deref()
            .and_then(|media_type| HeaderValue::from_str(media_type).ok())
            .unwrap_or_else(|| HeaderValue::from_static("application/octet-stream")),
    );
    target.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from(bytes.end.saturating_sub(bytes.start)),
    );
    if ranged {
        target.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!(
                "bytes {}-{}/{size}",
                bytes.start,
                bytes.end.saturating_sub(1)
            ))
            .map_err(|error| Problem::internal(&error))?,
        );
    }
    target.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    // The bytes are user content on the shell's origin: no sniffing, no script and no
    // cross-origin embedding, as Files serves them (files design D7).
    target.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    target.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(SANDBOX),
    );
    target.insert(
        HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("same-origin"),
    );
    Ok(response)
}

pub(crate) struct PairedClip {
    pub(crate) id: Uuid,
    pub(crate) file_id: Uuid,
    pub(crate) file_etag: Option<String>,
    /// The clip's own file name, for its extension.
    pub(crate) file_name: String,
}

/// The range the request selects. `If-Range` (RFC 9110 §13.1.5) keeps it only when it is
/// a strong entity tag equal to the file's known strong tag; a date, a weak tag or a
/// mismatch serves the whole file.
fn requested_range(headers: &HeaderMap, stored_etag: &str) -> ByteRange {
    let Some(range) = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(parse_range)
    else {
        return ByteRange::Full;
    };
    let Some(if_range) = headers.get(header::IF_RANGE) else {
        return range;
    };
    let known = HeaderValue::from_str(stored_etag)
        .ok()
        .and_then(|value| ETag::parse(&value));
    match (ETag::parse(if_range), known) {
        (Some(offered), Some(known)) if offered == known => range,
        _ => ByteRange::Full,
    }
}

#[derive(sqlx::FromRow)]
struct PairingRow {
    id: Uuid,
    file_id: Uuid,
    kind: String,
    space_id: Option<Uuid>,
    folder_path: String,
    file_name: String,
    taken_at: OffsetDateTime,
    duration_ms: Option<i32>,
    content_identifier: Option<String>,
    link_id: Option<Uuid>,
    file_etag: Option<String>,
    state: String,
    hidden: bool,
}

impl PairingRow {
    fn candidate(&self) -> Candidate {
        Candidate {
            id: self.id,
            kind: if self.kind == "video" {
                Kind::Video
            } else {
                Kind::Photo
            },
            space_id: self.space_id,
            folder: self.folder_path.clone(),
            file_name: self.file_name.clone(),
            taken_at: self.taken_at,
            duration_ms: self.duration_ms.and_then(|ms| u32::try_from(ms).ok()),
            content_identifier: self.content_identifier.clone(),
            link_id: self.link_id,
        }
    }
}

macro_rules! pairing_select {
    ($filter:literal) => {
        concat!(
            "SELECT a.id, a.file_id, a.kind, a.space_id, a.folder_path, a.file_name, a.taken_at, \
             a.duration_ms, a.content_identifier, a.link_id, a.file_etag, a.state, COALESCE(s.hidden, false) AS hidden \
             FROM m_photos.assets a LEFT JOIN m_photos.asset_account_state s \
               ON s.household_id = a.household_id AND s.asset_id = a.id AND s.account_id = $3 \
             WHERE a.household_id = $1 AND a.trashed_at IS NULL AND ",
            $filter
        )
    };
}

/// The clip paired with still `still_id` that the caller may see, revalidated now: the
/// recorded `motion_of` alone never serves a clip.
pub(crate) async fn paired_clip(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    still_id: Uuid,
    include_hidden: bool,
) -> Result<PairedClip, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let config = config(ctx)?;
    let authz = ctx.authz()?;
    let mut tx = ctx.begin(scope).await?;
    let view = |id| ObjectRef::new("photos/asset", id);
    if !authz
        .check(&mut tx, principal, "view", &view(still_id))
        .await?
    {
        return Err(not_found());
    }
    let account = principal.account_id().map(|account| account.uuid());
    let still = sqlx::query_as::<_, PairingRow>(pairing_select!("a.id = $2"))
        .bind(tx.household())
        .bind(still_id)
        .bind(account)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?
        .ok_or_else(not_found)?;
    check_hidden_access(
        principal,
        still.hidden,
        include_hidden,
        config.hidden_reauth,
    )?;
    if still.state != "ready" {
        return Err(not_found());
    }
    let clip = sqlx::query_as::<_, PairingRow>(pairing_select!(
        "a.motion_of = $2 AND a.kind = 'video' AND a.state = 'ready' \
         AND a.space_id IS NOT NULL AND a.space_id = $4 ORDER BY a.id LIMIT 1"
    ))
    .bind(tx.household())
    .bind(still_id)
    .bind(account)
    .bind(still.space_id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(not_found)?;
    if !pairing::eligible(&still.candidate(), &clip.candidate()) {
        return Err(not_found());
    }
    if !authz
        .check(&mut tx, principal, "view", &view(clip.id))
        .await?
    {
        return Err(not_found());
    }
    check_hidden_access(principal, clip.hidden, include_hidden, config.hidden_reauth)?;
    tx.rollback().await?;
    Ok(PairedClip {
        id: clip.id,
        file_id: clip.file_id,
        file_etag: clip.file_etag,
        file_name: clip.file_name,
    })
}

/// The problem type Files answers for a file on an offline mount (files design D3). The
/// comparison is exact, so a rename on Files' side would silently stop the mapping.
const FILES_MOUNT_UNAVAILABLE: &str = "urn:stube:problem:files:mount-unavailable";

/// How long a client waits before retrying a read from an unavailable source.
const RETRY_AFTER_SECONDS: &str = "30";

/// `problem`, or `photos:source-unavailable` with `Retry-After` for an offline mount. It
/// maps only what `read_for` answers after its own access checks, so a denied caller
/// never learns the source is offline.
pub(crate) fn source_unavailable(problem: Problem) -> Problem {
    if problem.type_uri() != FILES_MOUNT_UNAVAILABLE {
        return problem;
    }
    Problem::module(
        crate::MODULE_ID,
        "source-unavailable",
        StatusCode::SERVICE_UNAVAILABLE,
        "The source is unavailable",
    )
    .with_header(
        header::RETRY_AFTER,
        HeaderValue::from_static(RETRY_AFTER_SECONDS),
    )
}

pub(crate) fn global_asset_id(id: Uuid) -> Result<stube_sdk::GlobalId, Problem> {
    stube_sdk::GlobalId::from_parts("photos", "asset", id)
        .map_err(|error| Problem::internal(&error))
}

/// One byte range of RFC 9110 (`bytes=1000-1999`, `bytes=1000-`, `bytes=-500`); several
/// ranges, or anything malformed, select the whole file.
fn parse_range(value: &str) -> ByteRange {
    let Some((first, last)) = value
        .strip_prefix("bytes=")
        .filter(|spec| !spec.contains(','))
        .and_then(|spec| spec.trim().split_once('-'))
    else {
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

struct SelectedDerivative {
    /// Whether the caller holds the photo, so a copy may stay in their cache.
    library: bool,
    format: String,
    hash: stube_sdk::blobs::BlobHash,
}

async fn select_authorized_derivative(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    asset_id: Uuid,
    variant: &str,
    include_hidden: bool,
    accept: Option<&HeaderValue>,
) -> Result<SelectedDerivative, Problem> {
    let config = config(ctx)?;
    let authz = ctx.authz()?;
    let mut tx = ctx.begin(scope).await?;
    let object = ObjectRef::new("photos/asset", asset_id);
    if !authz.check(&mut tx, principal, "view", &object).await? {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let account = principal.account_id().map(|account| account.uuid());
    let asset = sqlx::query_as::<_, (String, bool)>(
        "SELECT a.state, COALESCE(s.hidden, false) \
         FROM m_photos.assets a LEFT JOIN m_photos.asset_account_state s \
           ON s.household_id = a.household_id AND s.asset_id = a.id AND s.account_id = $3 \
         WHERE a.household_id = $1 AND a.id = $2 AND a.trashed_at IS NULL",
    )
    .bind(tx.household())
    .bind(asset_id)
    .bind(account)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some((state, hidden)) = asset else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    check_hidden_access(principal, hidden, include_hidden, config.hidden_reauth)?;
    if state != "ready" {
        // Only a pending asset is worth asking about again.
        if state != "pending" {
            return Err(derivative_unavailable().with_extension("state", "failed"));
        }
        // The answer is about to change, so nothing may keep it.
        return Err(derivative_unavailable()
            .with_extension("state", "pending")
            .with_header(header::CACHE_CONTROL, HeaderValue::from_static("no-store")));
    }
    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT format, blob_hash FROM m_photos.derivatives \
         WHERE household_id = $1 AND asset_id = $2 AND variant = $3 ORDER BY format",
    )
    .bind(tx.household())
    .bind(asset_id)
    .bind(variant)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some(row) = select_derivative(&rows, accept, variant) else {
        return Err(derivative_unavailable().with_extension("state", "failed"));
    };
    let selected = SelectedDerivative {
        library: authz.check(&mut tx, principal, "library", &object).await?,
        format: row.0.clone(),
        hash: row.1.parse().map_err(|error| Problem::internal(&error))?,
    };
    tx.commit().await?;
    Ok(selected)
}

pub(crate) fn check_hidden_access(
    principal: &Principal,
    hidden: bool,
    include_hidden: bool,
    reauth: std::time::Duration,
) -> Result<(), Problem> {
    if !hidden {
        return Ok(());
    }
    if !include_hidden {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let recent = principal.auth_time().is_some_and(|at| {
        let now = OffsetDateTime::now_utc();
        at <= now && now - at <= reauth
    });
    if recent {
        return Ok(());
    }
    let challenge = HeaderValue::from_str(&format!(
        "Bearer error=\"insufficient_user_authentication\", max_age={}",
        reauth.as_secs()
    ))
    .map_err(|error| Problem::internal(&error))?;
    Err(Problem::core(CoreProblem::StepUpRequired).with_header(header::WWW_AUTHENTICATE, challenge))
}

fn derivative_unavailable() -> Problem {
    Problem::standard(
        "urn:stube:problem:derivative-unavailable",
        StatusCode::NOT_FOUND,
        "Derivative unavailable",
    )
}

fn select_derivative<'a>(
    rows: &'a [(String, String)],
    accept: Option<&HeaderValue>,
    variant: &str,
) -> Option<&'a (String, String)> {
    let accepted = accept.and_then(|value| value.to_str().ok()).unwrap_or("");
    rows.iter()
        .filter_map(|row| {
            let mime = media_type(&row.0);
            let quality = accepted
                .split(',')
                .filter_map(|range| {
                    let mut fields = range.trim().split(';');
                    let media = fields.next()?.trim();
                    let q = fields
                        .find_map(|field| field.trim().strip_prefix("q="))
                        .and_then(|value| value.parse::<f32>().ok())
                        .unwrap_or(1.0);
                    let matches = media == mime
                        || media == "image/*"
                        || media == "*/*"
                        || (media == "image/jpg" && mime == "image/jpeg");
                    (matches && q > 0.0).then_some(q)
                })
                .fold(0.0_f32, f32::max);
            (quality > 0.0).then_some((row, quality))
        })
        .max_by(|(left, left_q), (right, right_q)| {
            left_q
                .total_cmp(right_q)
                .then_with(|| format_rank(&left.0).cmp(&format_rank(&right.0)))
        })
        .map(|(row, _)| row)
        .or_else(|| {
            let primary = if variant == "thumb" { "webp" } else { "jpeg" };
            rows.iter()
                .find(|row| row.0 == primary)
                .or_else(|| rows.first())
        })
}

fn format_rank(format: &str) -> u8 {
    match format {
        "avif" => 3,
        "webp" => 2,
        "jpeg" => 1,
        _ => 0,
    }
}

fn media_type(format: &str) -> &'static str {
    match format {
        "avif" => "image/avif",
        "jpeg" => "image/jpeg",
        _ => "image/webp",
    }
}

const AREA: &str = "A box of the map in degrees, west,south,east,north: all photos of the caller's \
                    library taken in it, the archive included, instead of a view or a person";

fn list_operation() -> stube_sdk::openapi::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("listTimelineBuckets"))
        .tag("photos")
        .parameter(query_parameter(
            "view",
            "timeline, favourites, archive or hidden",
        ))
        .parameter(query_parameter("kind", "photo or video"))
        .parameter(query_parameter(
            "person",
            "The global id of a person: all photos of them that the caller may view, those of \
             shared albums and the archive included, instead of a view",
        ))
        .parameter(query_parameter("bbox", AREA))
        .response(
            "200",
            json_response("Month buckets", "PhotosTimelineBucketList"),
        )
        .response("304", ApiResponse::new("The bucket list has not changed"))
        .response(
            "400",
            ApiResponse::new("The view, kind, person or box is invalid"),
        )
        .response("401", ApiResponse::new("Recent authentication is required"))
        .response(
            "403",
            ApiResponse::new("The principal cannot read a timeline"),
        )
        .response(
            "404",
            problem_response("The caller sees no such person, or faces are not recognised"),
        )
        .response(
            "503",
            ApiResponse::new("The visible library exceeds the configured limit"),
        )
        .build()
}

fn contents_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut key = Parameter::new("key");
    key.parameter_in = ParameterIn::Path;
    key.required = Required::True;
    key.description = Some("The local month in YYYY-MM form".to_owned());
    key.schema = Some(string_schema());
    OperationBuilder::new()
        .operation_id(Some("getTimelineBucket"))
        .tag("photos")
        .parameter(key)
        .parameter(query_parameter(
            "view",
            "timeline, favourites, archive or hidden",
        ))
        .parameter(query_parameter("kind", "photo or video"))
        .parameter(query_parameter(
            "person",
            "The global id of a person: all photos of them that the caller may view, those of \
             shared albums and the archive included, instead of a view",
        ))
        .parameter(query_parameter("bbox", AREA))
        .response(
            "200",
            json_response(
                "Assets in the requested month",
                "PhotosTimelineBucketContents",
            ),
        )
        .response("304", ApiResponse::new("The month has not changed"))
        .response(
            "400",
            ApiResponse::new("The month, view, kind, person or box is invalid"),
        )
        .response("401", ApiResponse::new("Recent authentication is required"))
        .response(
            "403",
            ApiResponse::new("The principal cannot read a timeline"),
        )
        .response(
            "404",
            problem_response("The caller sees no such person, or faces are not recognised"),
        )
        .response(
            "503",
            ApiResponse::new("The visible library exceeds the configured limit"),
        )
        .build()
}

pub(crate) fn query_parameter(name: &str, description: &str) -> Parameter {
    let mut parameter = Parameter::new(name);
    parameter.parameter_in = ParameterIn::Query;
    parameter.required = Required::False;
    parameter.description = Some(description.to_owned());
    parameter.schema = Some(string_schema());
    parameter
}

fn boolean_query_parameter(name: &str, description: &str) -> Parameter {
    let mut parameter = query_parameter(name, description);
    parameter.schema =
        Some(Schema::Object(ObjectBuilder::new().schema_type(Type::Boolean).build()).into());
    parameter
}

/// The bytes of a file or picture.
pub(crate) fn binary() -> RefOr<Schema> {
    Schema::Object(
        ObjectBuilder::new()
            .schema_type(Type::String)
            .format(Some(SchemaFormat::Custom("binary".to_owned())))
            .build(),
    )
    .into()
}

pub(crate) fn string_schema() -> RefOr<Schema> {
    Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into()
}

/// A problem response (`application/problem+json`) for `description`.
pub(crate) fn problem_response(description: &str) -> ApiResponse {
    let mut response = ApiResponse::new(description);
    response.content.insert(
        "application/problem+json".to_owned(),
        Content::new(Some(Ref::from_schema_name("Problem"))).into(),
    );
    response
}

pub(crate) fn json_response(description: &str, name: &str) -> ApiResponse {
    ApiResponse::builder()
        .description(description)
        .content(
            "application/json",
            Content::new(Some(RefOr::Ref(Ref::from_schema_name(name)))),
        )
        .build()
}

fn list_components() -> Components {
    let mut components = Components::new();
    components.schemas.insert(
        "PhotosTimelineBucketList".to_owned(),
        PhotosTimelineBucketList::schema(),
    );
    components.schemas.insert(
        "PhotosTimelineBucket".to_owned(),
        PhotosTimelineBucket::schema(),
    );
    components
}

fn contents_components() -> Components {
    let mut components = Components::new();
    components.schemas.insert(
        "PhotosTimelineBucketContents".to_owned(),
        PhotosTimelineBucketContents::schema(),
    );
    components.schemas.insert(
        "PhotosTimelineBucketItem".to_owned(),
        PhotosTimelineBucketItem::schema(),
    );
    components
}

async fn bucket_list_route(
    hook: Hook,
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Query(query): Query<TimelineQuery>,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    let selected = select(&ctx, &hook, &principal, &query).await?;
    let mut tx = ctx.begin(&selected.scope).await?;
    let (list, ..) = selected.buckets(&ctx, &mut tx, &principal).await?;
    let tag = list_etag(&list)?;
    let response = match if_none_match.check(&tag) {
        Err(IfNoneMatchFailed::NotModified(not_modified)) => not_modified.into_response(),
        Err(failure @ IfNoneMatchFailed::PreconditionFailed(_)) => failure.into_response(),
        Ok(()) => {
            let body = PhotosTimelineBucketList {
                buckets: list
                    .buckets
                    .into_iter()
                    .map(|bucket| PhotosTimelineBucket {
                        key: bucket.key,
                        count: bucket.count,
                        etag: bucket.etag,
                    })
                    .collect(),
            };
            (tag, Json(body)).into_response()
        }
    };
    tx.commit().await?;
    Ok(response)
}

async fn bucket_contents_route(
    hook: Hook,
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(key): Path<String>,
    Query(query): Query<TimelineQuery>,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    validate_month(&key)?;
    let selected = select(&ctx, &hook, &principal, &query).await?;
    let mut tx = ctx.begin(&selected.scope).await?;
    let (list, ids, listed) = selected.buckets(&ctx, &mut tx, &principal).await?;
    let bucket = list.buckets.iter().find(|bucket| bucket.key == key);
    let response = if let Some(bucket) = bucket {
        let tag =
            ETag::new(bucket.etag.clone()).ok_or_else(|| Problem::core(CoreProblem::Internal))?;
        match if_none_match.check(&tag) {
            Err(IfNoneMatchFailed::NotModified(not_modified)) => not_modified.into_response(),
            Err(failure @ IfNoneMatchFailed::PreconditionFailed(_)) => failure.into_response(),
            Ok(()) => {
                let listed = match listed {
                    Some(listed) => Arc::new(listed),
                    None => crate::copies::listed(&mut tx, ctx.authz()?, &principal, &ids).await?,
                };
                let (view, kind) = (selected.view, selected.kind);
                let items =
                    bucket_items(&mut tx, &principal, &ids, &listed, &key, view, kind).await?;
                (tag, Json(PhotosTimelineBucketContents { items })).into_response()
            }
        }
    } else {
        Json(PhotosTimelineBucketContents { items: Vec::new() }).into_response()
    };
    tx.commit().await?;
    Ok(response)
}

/// What a timeline request asks for.
struct Selected<'a> {
    scope: TxScope,
    config: PhotosConfig,
    view: TimelineView,
    kind: Option<AssetKind>,
    person: Option<(Uuid, &'a dyn PhotoIntelligence, Wants)>,
    area: Option<Area>,
}

/// Reads a timeline request. A person is not found on a server that knows no people.
async fn select<'a>(
    ctx: &ModuleCtx,
    hook: &'a Hook,
    principal: &Principal,
    query: &TimelineQuery,
) -> Result<Selected<'a>, Problem> {
    let config = config(ctx)?;
    let (view, kind) = select_view(principal, query, &config)?;
    let area = match query.bbox.as_deref() {
        None => None,
        Some(bbox) => Some(Area::parse(bbox).map_err(|detail| invalid_query("bbox", detail))?),
    };
    let scope = TxScope::from_principal(principal)?;
    let person = match query.person.as_deref() {
        None => None,
        Some(id) => {
            let id: Id<Person> = id
                .parse()
                .map_err(|_| invalid_query("person", "expected the global id of a person"))?;
            let hook = with_wants(ctx, &scope, hook.as_deref()).await?;
            let (hook, wants) = hook.ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
            Some((id.uuid(), hook, wants))
        }
    };
    Ok(Selected {
        scope,
        config,
        view,
        kind,
        person,
        area,
    })
}

impl Selected<'_> {
    /// The buckets and the ids of the caller's library they are made from. For a person, the ids
    /// of all photos the caller may view, and those of them that are listed. For an area, those
    /// of the library that are listed.
    async fn buckets(
        &self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
    ) -> Result<(BucketList, Vec<Uuid>, Option<Listed>), Problem> {
        let (authz, max) = (ctx.authz()?, self.config.max_library_set);
        if let Some(area) = self.area {
            let ids = library_ids(tx, authz, principal, max).await?;
            let listed = crate::copies::listed(tx, authz, principal, &ids).await?;
            let listed = crate::map::listed_in(tx, &listed, area).await?;
            let list = timeline::bucket_list_among(tx, principal, &ids, &listed, self.kind).await?;
            return Ok((list, ids, Some(listed)));
        }
        let Some((person, hook, wants)) = self.person else {
            let (list, ids) =
                timeline::bucket_list_with_ids(tx, authz, principal, self.view, self.kind, max)
                    .await?;
            return Ok((list, ids, None));
        };
        let photos = hook.person_assets(tx, principal, person, wants).await?;
        let (ids, listed) = (photos.visible, photos.listed);
        let list = timeline::bucket_list_among(tx, principal, &ids, &listed, self.kind).await?;
        Ok((list, ids, Some(listed)))
    }
}

pub(crate) fn config(ctx: &ModuleCtx) -> Result<PhotosConfig, Problem> {
    ctx.config().map_err(|error| {
        tracing::error!(%error, "Photos configuration is unavailable");
        Problem::core(CoreProblem::Internal)
    })
}

fn select_view(
    principal: &Principal,
    query: &TimelineQuery,
    config: &PhotosConfig,
) -> Result<(TimelineView, Option<AssetKind>), Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    if query.view.is_some() && query.person.is_some() {
        return Err(invalid_query("view", "a person's photos have no views"));
    }
    if query.bbox.is_some() && (query.view.is_some() || query.person.is_some()) {
        return Err(invalid_query(
            "bbox",
            "the photos of an area have no views and no person",
        ));
    }
    let view = match query.view.as_deref().unwrap_or("timeline") {
        _ if query.person.is_some() || query.bbox.is_some() => TimelineView::Everything,
        "timeline" => TimelineView::Timeline,
        "favourites" => TimelineView::Favourites,
        "archive" => TimelineView::Archive,
        "hidden" => {
            let recent = principal.auth_time().is_some_and(|at| {
                let now = OffsetDateTime::now_utc();
                at <= now && now - at <= config.hidden_reauth
            });
            if !recent {
                let challenge = HeaderValue::from_str(&format!(
                    "Bearer error=\"insufficient_user_authentication\", max_age={}",
                    config.hidden_reauth.as_secs()
                ))
                .map_err(|error| Problem::internal(&error))?;
                return Err(Problem::core(CoreProblem::StepUpRequired)
                    .with_header(header::WWW_AUTHENTICATE, challenge));
            }
            TimelineView::Hidden
        }
        _ => return Err(invalid_query("view", "unsupported timeline view")),
    };
    let kind = match query.kind.as_deref() {
        None => None,
        Some("photo") => Some(AssetKind::Photo),
        Some("video") => Some(AssetKind::Video),
        Some(_) => return Err(invalid_query("kind", "unsupported asset kind")),
    };
    Ok((view, kind))
}

fn invalid_query(field: &str, detail: &str) -> Problem {
    Problem::validation([FieldError::new(format!("/{field}"), detail)])
}

fn validate_month(key: &str) -> Result<(), Problem> {
    let bytes = key.as_bytes();
    let valid = bytes.len() == 7
        && bytes[4] == b'-'
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5..].iter().all(u8::is_ascii_digit)
        && key[..4].parse::<u16>().is_ok_and(|year| year > 0)
        && key[5..]
            .parse::<u8>()
            .is_ok_and(|month| (1..=12).contains(&month));
    if valid {
        Ok(())
    } else {
        Err(Problem::validation([FieldError::new(
            "/key",
            "expected a calendar month in YYYY-MM form",
        )]))
    }
}

fn list_etag(list: &BucketList) -> Result<ETag, Problem> {
    let opaque = list
        .etag
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    ETag::new(opaque).ok_or_else(|| Problem::core(CoreProblem::Internal))
}

pub(crate) async fn bucket_items(
    tx: &mut HouseholdTx,
    principal: &Principal,
    ids: &[Uuid],
    listed: &Listed,
    key: &str,
    view: TimelineView,
    kind: Option<AssetKind>,
) -> Result<Vec<PhotosTimelineBucketItem>, Problem> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let view_name = view.name();
    let kind_name = kind.map(AssetKind::name);
    let rows = sqlx::query_as::<_, PhotosTimelineBucketItemRow>(
        "SELECT a.id, a.taken_local, a.taken_source = 'file-time' AS no_capture_date, \
           a.width, a.height, \
           a.kind, a.duration_ms, visible.favourite, visible.archived, a.thumbhash, \
            COALESCE((SELECT LEFT(d.blob_hash, 12) FROM m_photos.derivatives d \
                     WHERE d.household_id = a.household_id AND d.asset_id = a.id \
                       AND d.variant = 'thumb' ORDER BY d.format LIMIT 1), a.revision::text) AS thumb_v \
         FROM unnest($1::uuid[], $2::bool[], $3::bool[], $4::bool[]) \
           AS visible(id, favourite, archived, hidden) \
         JOIN m_photos.assets a ON a.id = visible.id \
         WHERE a.trashed_at IS NULL AND to_char(a.taken_local, 'YYYY-MM') = $5 \
           AND ($6::text IS NULL OR a.kind = $6) \
           AND CASE $7::text \
             WHEN 'timeline' THEN NOT visible.hidden AND NOT visible.archived \
             WHEN 'favourites' THEN visible.favourite AND NOT visible.hidden \
             WHEN 'archive' THEN visible.archived AND NOT visible.hidden \
             WHEN 'hidden' THEN visible.hidden \
             WHEN 'everything' THEN NOT visible.hidden \
             ELSE false END \
         ORDER BY a.taken_local DESC, a.id DESC",
    )
    .bind(&listed.ids)
    .bind(&listed.favourite)
    .bind(&listed.archived)
    .bind(&listed.hidden)
    .bind(key)
    .bind(kind_name)
    .bind(view_name)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let playable = playable_stills(tx, principal, ids, &rows).await?;
    rows.into_iter()
        .map(|row| item_of(row, &playable))
        .collect()
}

/// One item of a timeline bucket or an album, as the caller sees it; `playable` holds the
/// stills whose clip the caller may play.
pub(crate) fn item_of(
    row: PhotosTimelineBucketItemRow,
    playable: &HashSet<Uuid>,
) -> Result<PhotosTimelineBucketItem, Problem> {
    let global_id = stube_sdk::ids::GlobalId::from_parts("photos", "asset", row.id)
        .map_err(|error| Problem::internal(&error))?;
    Ok(PhotosTimelineBucketItem {
        id: global_id.to_string(),
        added_by: None,
        is_new: None,
        taken_local: crate::meta::wall_clock_text(row.taken_local),
        no_capture_date: row.no_capture_date.then_some(true),
        w: row.width,
        h: row.height,
        kind: row.kind,
        duration_ms: row.duration_ms,
        favourite: row.favourite,
        archived: row.archived,
        thumbhash: row
            .thumbhash
            .map(|hash| base64::engine::general_purpose::STANDARD.encode(hash)),
        thumb_v: row.thumb_v,
        has_motion: playable.contains(&row.id),
    })
}

/// The listed stills whose clip the caller may play: it is among the `visible` ids, and
/// `/motion` would serve it. Links never play motion.
pub(crate) async fn playable_stills(
    tx: &mut HouseholdTx,
    principal: &Principal,
    visible: &[Uuid],
    rows: &[PhotosTimelineBucketItemRow],
) -> Result<HashSet<Uuid>, Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Ok(HashSet::new());
    }
    let stills: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.kind == "photo")
        .map(|row| row.id)
        .collect();
    let account = principal.account_id().map(|id| id.uuid());
    let visible: HashSet<&Uuid> = visible.iter().collect();
    Ok(motion::playable_clips(tx, account, &stills)
        .await?
        .into_iter()
        .filter(|(_, clip)| visible.contains(clip))
        .map(|(still, _)| still)
        .collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use axum::Router;
    use axum::extract::Extension;
    use axum::http::HeaderValue;
    use bytes::Bytes;
    use stube_db::{Db, ModuleTxSource};
    use stube_sdk::authz::{Authz, ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::blobs::{
        BlobError, BlobHash, BlobMeta, BlobRead, Blobs, ByteRange, ByteStream, Grant, PutReceipt,
    };
    use stube_sdk::content::{Content, ContentMeta, ContentRead};
    use stube_sdk::contributions::collect;
    use stube_sdk::ctx::{ModuleCtx, ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::idempotency::{IdemBegin, IdemKey, IdemTicket, Idempotency, StoredResponse};
    use stube_sdk::principal::{AppPasswordVerifier, TokenVerifier};
    use stube_sdk::principal::{Jti, PrincipalKind, Scopes};
    use stube_sdk::problem::{CoreProblem, Problem};
    use stube_sdk::scope::{Actor, HouseholdTx, TxSource as _};
    use stube_sdk::{
        BoxFuture, Capability, Manifest, Module, ModulesConfig, Principal, Registry, Validators,
    };
    use tower::ServiceExt as _;
    use uuid::Uuid;

    use crate::test_support::{Unchecked, begin, engine, household, member, migrated};

    pub(crate) fn account(principal: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", principal.account_id().unwrap().uuid())
    }

    pub(crate) async fn asset(
        tx: &mut HouseholdTx,
        actor: &Principal,
        file_id: Uuid,
        taken_local: &str,
    ) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
             kind, media_type, size, file_name, folder_path, state, width, height, taken_local, \
             taken_at, taken_source, thumbhash) VALUES (core.current_household(), $1, $2, 1, \
             'managed', 'photo', 'image/jpeg', 4, 'a.jpg', 'Photos', 'ready', 320, 240, \
             $3::timestamp, $3::timestamp, 'mtime', decode('010203', 'hex'))",
        )
        .bind(id)
        .bind(file_id)
        .bind(taken_local)
        .execute(tx.conn())
        .await
        .unwrap();
        let add = [
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/asset", id),
                "source",
                SubjectRef::new("files/file", file_id),
            )),
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/file", file_id),
                "viewer",
                account(actor),
            )),
        ];
        engine().write(tx, actor, &add, &[]).await.unwrap();
        id
    }

    fn context(db: &Db) -> ModuleCtx {
        context_with(db, false)
    }

    pub(crate) fn context_with(db: &Db, offline: bool) -> ModuleCtx {
        let manifest = Manifest::new("photos", env!("CARGO_PKG_VERSION")).capabilities(&[
            Capability::Db,
            Capability::Authz,
            Capability::Blobs,
        ]);
        let authz: Arc<dyn Authz> = Arc::new(engine());
        ModuleCtxBuilder::new(
            &manifest,
            serde_json::json!({}),
            ModuleMetrics::new("photos", Arc::new(SharedMetrics::default())),
        )
        .tx_source(Arc::new(ModuleTxSource::new(db.clone(), "photos").unwrap()))
        .service::<dyn Authz>(Capability::Authz, authz)
        .service::<dyn Blobs>(Capability::Blobs, Arc::new(TestBlobs))
        .content(Arc::new(ClipContent {
            db: db.clone(),
            offline,
        }))
        .sealer(Arc::new(stube_testkit::fakes::NoSealer))
        .household_modules(Arc::new(stube_testkit::fakes::AllModulesOn))
        .cursors(Arc::new(stube_testkit::fakes::NoCursors))
        .build()
        .unwrap()
    }

    /// The hash of a blob that [`TestBlobs`] cannot read now.
    const AWAY: [u8; 32] = [0; 32];

    pub(crate) struct TestBlobs;

    impl Blobs for TestBlobs {
        fn put<'a>(
            &'a self,
            _: &'a stube_sdk::scope::TxScope,
            _: ByteStream,
            _: Option<BlobHash>,
            _: Option<&'a str>,
        ) -> BoxFuture<'a, Result<(BlobMeta, PutReceipt), BlobError>> {
            Box::pin(async { Err(BlobError::NotFound) })
        }

        fn read<'a>(
            &'a self,
            _: &'a stube_sdk::scope::TxScope,
            _: &'a stube_sdk::GlobalId,
            hash: &'a BlobHash,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<BlobRead, BlobError>> {
            Box::pin(async move {
                if *hash == BlobHash::from_bytes(AWAY) {
                    return Err(BlobError::Unavailable("no disk".to_owned()));
                }
                let bytes = Bytes::from_static(b"usable preview bytes");
                let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
                let body: ByteStream = Box::pin(futures_util::stream::iter([Ok(bytes)]));
                Ok(BlobRead::new(
                    BlobMeta::new(
                        *hash,
                        size,
                        [0; 32],
                        Some("image/webp".to_owned()),
                        time::OffsetDateTime::UNIX_EPOCH,
                    ),
                    0..size,
                    body,
                ))
            })
        }

        fn reference<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a BlobHash,
            _: &'a stube_sdk::GlobalId,
            _: Grant<'a>,
            _: Option<&'a str>,
        ) -> BoxFuture<'a, Result<(), BlobError>> {
            Box::pin(async { Err(BlobError::NotFound) })
        }

        fn release<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a stube_sdk::GlobalId,
            _: Option<&'a BlobHash>,
        ) -> BoxFuture<'a, Result<u64, BlobError>> {
            Box::pin(async { Ok(0) })
        }
    }

    pub(crate) const CLIP_BYTES: &[u8] = b"motion clip bytes";

    /// The `(object, via)` of every `read_for`; ids are random per test, so tests do not mix.
    static VIA_SEEN: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

    /// The media type `ClipContent` reports per file (global id); a clip's file is not in it.
    static SERVED_AS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

    fn serve_as(file: Uuid, media_type: &str) {
        let mut served = SERVED_AS.lock().unwrap();
        served.retain(|(object, _)| *object != format!("stube:files:file:{file}"));
        served.push((format!("stube:files:file:{file}"), media_type.to_owned()));
    }

    /// What `Content::read_for` guarantees a module: the principal views `via`, which
    /// holds a direct relation to `object`.
    struct ClipContent {
        db: Db,
        offline: bool,
    }

    impl Content for ClipContent {
        fn read<'a>(
            &'a self,
            _: &'a stube_sdk::scope::TxScope,
            _: &'a stube_sdk::GlobalId,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
        }

        fn read_for<'a>(
            &'a self,
            scope: &'a stube_sdk::scope::TxScope,
            object: &'a stube_sdk::GlobalId,
            via: &'a stube_sdk::GlobalId,
            range: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async move {
                let Actor::Principal(principal) = scope.actor() else {
                    return Err(Problem::core(CoreProblem::Forbidden));
                };
                VIA_SEEN
                    .lock()
                    .unwrap()
                    .push((object.to_string(), via.to_string()));
                let via = ObjectRef::from(via);
                let mut tx = ModuleTxSource::new(self.db.clone(), "photos")
                    .unwrap()
                    .begin(scope)
                    .await?;
                let engine = engine();
                let related = engine.check(&mut tx, principal, "view", &via).await?
                    && engine
                        .has_direct_subject(&mut tx, &via, &ObjectRef::from(object))
                        .await?;
                tx.rollback().await?;
                if !related {
                    return Err(Problem::core(CoreProblem::NotFound));
                }
                if self.offline {
                    return Err(Problem::module(
                        "files",
                        "mount-unavailable",
                        http::StatusCode::SERVICE_UNAVAILABLE,
                        "This mount is unavailable",
                    ));
                }
                let size = u64::try_from(CLIP_BYTES.len()).unwrap();
                let bytes = range
                    .resolve(size)
                    .ok_or_else(|| Problem::from(BlobError::RangeNotSatisfiable { size }))?;
                let (start, end) = (
                    usize::try_from(bytes.start).unwrap(),
                    usize::try_from(bytes.end).unwrap(),
                );
                let body: ByteStream = Box::pin(futures_util::stream::iter([Ok(
                    Bytes::from_static(&CLIP_BYTES[start..end]),
                )]));
                let media_type = SERVED_AS
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(file, _)| *file == object.to_string())
                    .map_or_else(
                        || "video/quicktime".to_owned(),
                        |(_, served)| served.clone(),
                    );
                let meta = ContentMeta::new(
                    size,
                    Some(media_type),
                    "\"clip\"".to_owned(),
                    time::OffsetDateTime::UNIX_EPOCH,
                );
                Ok(ContentRead::new(meta, bytes, body))
            })
        }
    }

    fn app(db: &Db, principal: Principal) -> Router {
        let ctx = context(db);
        let app = super::routes(&None)
            .into_iter()
            .fold(Router::new(), |app, route| {
                app.route(route.path, route.handler)
            });
        app.layer(Extension(principal)).with_state(ctx)
    }

    #[test]
    fn thumbnail_route_is_registered() {
        assert!(super::routes(&None).iter().any(|route| {
            route.method == http::Method::GET && route.path == "/assets/{id}/thumbnail/{variant}"
        }));
    }

    #[test]
    fn thumbnail_hidden_query_is_optional_boolean() {
        let operation = serde_json::to_value(super::thumbnail_operation()).unwrap();
        let parameter = operation["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|parameter| parameter["name"] == "include_hidden")
            .unwrap();

        assert_eq!(parameter["required"], false);
        assert_eq!(parameter["schema"]["type"], "boolean");
    }

    #[test]
    fn thumbnail_response_is_documented_as_binary() {
        let operation = serde_json::to_value(super::thumbnail_operation()).unwrap();
        for format in ["image/avif", "image/jpeg", "image/webp"] {
            assert_eq!(
                operation["responses"]["200"]["content"][format]["schema"]["format"], "binary",
                "{format} responses must generate a byte-stream client method"
            );
        }
    }

    #[test]
    fn accept_avif_served() {
        let rows = vec![
            ("webp".to_owned(), "11".repeat(32)),
            ("avif".to_owned(), "22".repeat(32)),
        ];
        let accept = HeaderValue::from_static("image/avif,image/webp;q=0.8");

        let selected = super::select_derivative(&rows, Some(&accept), "thumb");

        assert_eq!(selected.map(|row| row.0.as_str()), Some("avif"));
    }

    #[test]
    fn fallback_to_primary_format() {
        let rows = vec![
            ("jpeg".to_owned(), "11".repeat(32)),
            ("webp".to_owned(), "22".repeat(32)),
        ];

        let selected = super::select_derivative(&rows, None, "thumb");

        assert_eq!(selected.map(|row| row.0.as_str()), Some("webp"));
    }

    #[test]
    fn accept_quality_weights_stored_formats() {
        let rows = vec![
            ("webp".to_owned(), "11".repeat(32)),
            ("avif".to_owned(), "22".repeat(32)),
        ];
        let accept = HeaderValue::from_static("image/avif;q=0.3,image/webp;q=0.9");

        let selected = super::select_derivative(&rows, Some(&accept), "thumb");

        assert_eq!(selected.map(|row| row.0.as_str()), Some("webp"));
    }

    struct FixtureVerifier(Principal);

    impl TokenVerifier for FixtureVerifier {
        fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
            Box::pin(async move {
                if bearer == "timeline-test" {
                    Ok(self.0.clone())
                } else {
                    Err(Problem::core(CoreProblem::Unauthenticated))
                }
            })
        }
    }

    impl AppPasswordVerifier for FixtureVerifier {
        fn verify<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> BoxFuture<'a, Result<Principal, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::Unauthenticated)) })
        }
    }

    struct NoIdempotency;

    impl Idempotency for NoIdempotency {
        fn begin<'a>(&'a self, _: IdemKey<'a>) -> BoxFuture<'a, Result<IdemBegin, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::Internal)) })
        }

        fn complete<'a>(
            &'a self,
            _: IdemTicket,
            _: &'a StoredResponse,
        ) -> BoxFuture<'a, Result<(), Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::Internal)) })
        }

        fn abandon(&self, _: IdemTicket) -> BoxFuture<'_, ()> {
            Box::pin(async {})
        }
    }

    pub(crate) fn gateway_app(db: &Db, principal: Principal) -> Router {
        gateway_app_with(db, principal, false)
    }

    fn gateway_app_with(db: &Db, principal: Principal, offline: bool) -> Router {
        let idempotency: Arc<dyn Idempotency> = Arc::new(NoIdempotency);
        gateway_app_idempotent(db, principal, offline, &idempotency)
    }

    /// The gateway over Photos' routes, answering replays from `idempotency`.
    pub(crate) fn gateway_app_idempotent(
        db: &Db,
        principal: Principal,
        offline: bool,
        idempotency: &Arc<dyn Idempotency>,
    ) -> Router {
        gateway_app_in(db, principal, idempotency, &|_| context_with(db, offline))
    }

    /// The gateway over Photos' routes whose handlers get the context `ctx_of` builds.
    pub(crate) fn gateway_app_in(
        db: &Db,
        principal: Principal,
        idempotency: &Arc<dyn Idempotency>,
        ctx_of: &dyn Fn(&'static str) -> ModuleCtx,
    ) -> Router {
        let manifest = crate::Photos::default().manifest();
        let mut registry = Registry::default();
        for capability in manifest.capabilities {
            registry.provide(*capability);
        }
        registry
            .register(Box::new(crate::Photos::default()))
            .unwrap();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let mut validators = Validators::new();
        stube_gateway::register_validators(&mut validators);
        validators
            .register::<stube_sdk::authz::AuthzTypeDef>(Box::new(Unchecked))
            .unwrap();
        validators
            .register::<stube_sdk::web::WebBundle>(Box::new(Unchecked))
            .unwrap();
        validators
            .register::<stube_sdk::mcp::ToolSpec>(Box::new(Unchecked))
            .unwrap();
        let collected = collect(&order, &validators).unwrap();
        let table = stube_gateway::RouteTable::build(&collected.contributions).unwrap();
        let verifiers = stube_gateway::Verifiers::builder()
            .token(Arc::new(FixtureVerifier(principal.clone())))
            .app_password(Arc::new(FixtureVerifier(principal)))
            .build()
            .unwrap();
        let binding = stube_gateway::HouseholdBinding::new(
            db.clone(),
            Arc::new(stube_testkit::fakes::AllModulesOn),
        );
        let limits = stube_gateway::RateLimits::new(
            &stube_gateway::RateLimitConfig::default(),
            Arc::new(|extensions, _| {
                Some(
                    extensions
                        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
                        .map_or(std::net::Ipv4Addr::LOCALHOST.into(), |peer| peer.0.ip()),
                )
            }),
        );
        stube_gateway::with_error_rendering(table.router(
            ctx_of,
            &verifiers,
            &binding,
            &limits,
            idempotency,
        ))
    }

    async fn get(
        app: &Router,
        uri: &str,
        if_none_match: Option<&str>,
    ) -> (http::StatusCode, http::HeaderMap, serde_json::Value) {
        get_with_auth(app, uri, if_none_match, None).await
    }

    pub(crate) async fn get_with_auth(
        app: &Router,
        uri: &str,
        if_none_match: Option<&str>,
        bearer: Option<&str>,
    ) -> (http::StatusCode, http::HeaderMap, serde_json::Value) {
        let (status, headers, bytes) = get_raw_with_auth(app, uri, if_none_match, bearer).await;
        let value = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, headers, value)
    }

    async fn get_raw_with_auth(
        app: &Router,
        uri: &str,
        if_none_match: Option<&str>,
        bearer: Option<&str>,
    ) -> (http::StatusCode, http::HeaderMap, Bytes) {
        let mut request = http::Request::builder().method(http::Method::GET).uri(uri);
        if let Some(value) = if_none_match {
            request = request.header(http::header::IF_NONE_MATCH, value);
        }
        if let Some(value) = bearer {
            request = request.header(http::header::AUTHORIZATION, format!("Bearer {value}"));
        }
        let response = app
            .clone()
            .oneshot(request.body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (status, headers, bytes)
    }

    #[tokio::test]
    async fn gateway_anonymous_timeline_is_401_and_household_member_can_read_it() {
        let db = migrated().await;
        let home = household(db.db(), "Timeline gateway").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let id = asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), alice);

        for path in [
            "/api/photos/v1/timeline/buckets",
            "/api/photos/v1/timeline/buckets/2026-07",
        ] {
            let (status, headers, body) = get(&app, path, None).await;
            assert_eq!(status, http::StatusCode::UNAUTHORIZED, "{path}: {body}");
            assert_eq!(headers[http::header::WWW_AUTHENTICATE], "Bearer");
            assert_eq!(body["type"], "urn:stube:problem:unauthenticated");
        }

        let (status, _, list) = get_with_auth(
            &app,
            "/api/photos/v1/timeline/buckets",
            None,
            Some("timeline-test"),
        )
        .await;
        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(list["buckets"].as_array().unwrap().len(), 1);
        assert_eq!(list["buckets"][0]["key"], "2026-07");

        let (status, _, contents) = get_with_auth(
            &app,
            "/api/photos/v1/timeline/buckets/2026-07",
            None,
            Some("timeline-test"),
        )
        .await;
        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(contents["items"].as_array().unwrap().len(), 1);
        assert!(
            contents["items"][0]["id"]
                .as_str()
                .unwrap()
                .ends_with(&id.to_string())
        );
    }

    #[tokio::test]
    async fn denied_thumbnail_is_404_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Thumbnail visibility").await;
        let owner = member(db.db(), home, "owner").await;
        let viewer = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let id = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        // Someone who may not see it learns nothing about whether it is still being made.
        sqlx::query("UPDATE m_photos.assets SET state = 'pending' WHERE id = $1")
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), viewer);

        let (status, headers, body) = get_with_auth(
            &app,
            &format!("/api/photos/v1/assets/{id}/thumbnail/thumb"),
            None,
            Some("timeline-test"),
        )
        .await;

        assert_eq!(status, http::StatusCode::NOT_FOUND);
        assert_eq!(body["type"], "urn:stube:problem:not-found");
        assert_eq!(body.get("state"), None);
        assert!(!headers.contains_key(http::header::CACHE_CONTROL));
    }

    #[tokio::test]
    async fn pending_is_derivative_unavailable_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Pending thumbnail").await;
        let owner = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let id = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        sqlx::query("UPDATE m_photos.assets SET state = 'pending' WHERE id = $1")
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), owner);

        let (status, headers, body) = get_with_auth(
            &app,
            &format!("/api/photos/v1/assets/{id}/thumbnail/thumb"),
            None,
            Some("timeline-test"),
        )
        .await;

        assert_eq!(status, http::StatusCode::NOT_FOUND);
        assert_eq!(body["type"], "urn:stube:problem:derivative-unavailable");
        assert_eq!(body["state"], "pending");
        assert_eq!(headers[http::header::CACHE_CONTROL], "no-store");

        let mut tx = begin(db.db(), home).await;
        sqlx::query("UPDATE m_photos.assets SET state = 'failed' WHERE id = $1")
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let (_, _, body) = get_with_auth(
            &app,
            &format!("/api/photos/v1/assets/{id}/thumbnail/thumb"),
            None,
            Some("timeline-test"),
        )
        .await;
        assert_eq!(body["state"], "failed");
    }

    async fn stored_thumbnail() -> (stube_db::testing::TestDb, Router, Uuid, String) {
        let db = migrated().await;
        let home = household(db.db(), "Stored thumbnail").await;
        let owner = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let id = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        let hash = blake3::hash(b"usable preview bytes").to_hex().to_string();
        sqlx::query(
            "INSERT INTO m_photos.derivatives (household_id, asset_id, variant, format, \
             blob_hash, width, height, bytes) VALUES (core.current_household(), $1, \
             'thumb', 'webp', $2, 256, 192, 20)",
        )
        .bind(id)
        .bind(&hash)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), owner);
        (db, app, id, hash)
    }

    #[tokio::test]
    async fn a_photo_is_not_called_missing_while_storage_is_away() {
        let (db, app, id, _) = stored_thumbnail().await;
        sqlx::query("UPDATE m_photos.derivatives SET blob_hash = $1")
            .bind(BlobHash::from_bytes(AWAY).to_string())
            .execute(&sqlx::PgPool::connect(db.admin_url()).await.unwrap())
            .await
            .unwrap();

        let answer = get_with_auth(
            &app,
            &format!("/api/photos/v1/assets/{id}/thumbnail/thumb"),
            None,
            Some("timeline-test"),
        )
        .await;

        let away = stube_sdk::blobs::STORAGE_UNAVAILABLE;
        assert_problem(&answer, http::StatusCode::SERVICE_UNAVAILABLE, away);
        assert_eq!(answer.1[http::header::RETRY_AFTER], "60");
    }

    #[tokio::test]
    async fn immutable_with_matching_v() {
        let (_db, app, id, hash) = stored_thumbnail().await;
        let version = &hash[..12];

        let (status, headers, body) = get_raw_with_auth(
            &app,
            &format!("/api/photos/v1/assets/{id}/thumbnail/thumb?v={version}"),
            None,
            Some("timeline-test"),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(headers[http::header::CONTENT_TYPE], "image/webp");
        assert_eq!(
            headers[http::header::CACHE_CONTROL],
            "private, max-age=31536000, immutable"
        );
        assert_eq!(headers[http::header::ETAG], format!("\"{hash}\""));
        assert_eq!(&body[..], b"usable preview bytes");
    }

    #[tokio::test]
    async fn if_none_match_304() {
        let (_db, app, id, hash) = stored_thumbnail().await;

        let (status, headers, body) = get_raw_with_auth(
            &app,
            &format!(
                "/api/photos/v1/assets/{id}/thumbnail/thumb?v={}",
                &hash[..12]
            ),
            Some(&format!("\"{hash}\"")),
            Some("timeline-test"),
        )
        .await;

        assert_eq!(status, http::StatusCode::NOT_MODIFIED);
        assert_eq!(
            headers[http::header::CACHE_CONTROL],
            "private, max-age=31536000, immutable"
        );
        assert!(body.is_empty());
    }

    pub(crate) fn assert_problem(
        response: &(http::StatusCode, http::HeaderMap, serde_json::Value),
        status: http::StatusCode,
        problem_type: &str,
    ) {
        assert_eq!(response.0, status);
        assert_eq!(response.2["type"], problem_type);
    }

    #[tokio::test]
    async fn twenty_years_of_buckets() {
        let db = migrated().await;
        let home = household(db.db(), "Timeline").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        for month in 0..240_i32 {
            let year = 2006 + month / 12;
            let month = month % 12 + 1;
            asset(
                &mut tx,
                &alice,
                Uuid::now_v7(),
                &format!("{year:04}-{month:02}-15 12:00:00"),
            )
            .await;
        }
        tx.commit().await.unwrap();

        let response = get(&app(db.db(), alice), "/timeline/buckets", None).await;

        assert_eq!(response.0, http::StatusCode::OK);
        assert_eq!(response.2["buckets"].as_array().unwrap().len(), 240);
        assert_eq!(response.2["buckets"][0]["key"], "2025-12");
        assert_eq!(response.2["buckets"][239]["key"], "2006-01");
        let total: u64 = response.2["buckets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|bucket| bucket["count"].as_u64().unwrap())
            .sum();
        assert_eq!(total, 240);
        assert!(response.2["buckets"][0].get("items").is_none());
    }

    #[tokio::test]
    async fn bucket_list_304() {
        let db = migrated().await;
        let home = household(db.db(), "Timeline").await;
        let alice = member(db.db(), home, "owner").await;
        let app = app(db.db(), alice);

        let first = get(&app, "/timeline/buckets", None).await;
        let etag = first.1[http::header::ETAG].to_str().unwrap().to_owned();
        let second = get(&app, "/timeline/buckets", Some(&etag)).await;

        assert_eq!(first.0, http::StatusCode::OK);
        assert_eq!(second.0, http::StatusCode::NOT_MODIFIED);
        assert_eq!(second.1[http::header::ETAG], etag);
    }

    #[tokio::test]
    async fn one_add_changes_one_bucket() {
        let db = migrated().await;
        let home = household(db.db(), "Timeline").await;
        let alice = member(db.db(), home, "owner").await;
        let mut write = begin(db.db(), home).await;
        asset(&mut write, &alice, Uuid::now_v7(), "2026-06-01 10:00:00").await;
        asset(&mut write, &alice, Uuid::now_v7(), "2026-07-01 10:00:00").await;
        write.commit().await.unwrap();
        let app = app(db.db(), alice.clone());
        let before = get(&app, "/timeline/buckets", None).await;
        let mut add = begin(db.db(), home).await;
        asset(&mut add, &alice, Uuid::now_v7(), "2026-07-02 10:00:00").await;
        add.commit().await.unwrap();

        let after = get(&app, "/timeline/buckets", None).await;

        assert_ne!(
            before.2["buckets"][0]["etag"],
            after.2["buckets"][0]["etag"]
        );
        assert_eq!(before.2["buckets"][0]["count"], 1);
        assert_eq!(after.2["buckets"][0]["count"], 2);
        assert_eq!(
            before.2["buckets"][1]["etag"],
            after.2["buckets"][1]["etag"]
        );
    }

    #[tokio::test]
    async fn invalid_view_is_validation_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Timeline").await;
        let alice = member(db.db(), home, "owner").await;

        let response = get(&app(db.db(), alice), "/timeline/buckets?view=deleted", None).await;

        assert_problem(
            &response,
            http::StatusCode::BAD_REQUEST,
            "urn:stube:problem:validation",
        );
    }

    #[tokio::test]
    async fn bucket_13_is_validation_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Timeline").await;
        let alice = member(db.db(), home, "owner").await;

        let response = get(&app(db.db(), alice), "/timeline/buckets/2026-13", None).await;

        assert_problem(
            &response,
            http::StatusCode::BAD_REQUEST,
            "urn:stube:problem:validation",
        );
    }

    #[tokio::test]
    async fn empty_month_is_empty() {
        let db = migrated().await;
        let home = household(db.db(), "Timeline").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-01 10:00:00").await;
        tx.commit().await.unwrap();

        let response = get(&app(db.db(), alice), "/timeline/buckets/2026-08", None).await;

        assert_eq!(response.0, http::StatusCode::OK);
        assert_eq!(response.2, serde_json::json!({"items": []}));
    }

    #[tokio::test]
    async fn bucket_list_empty_account_then_only_directly_shared_items() {
        let db = migrated().await;
        let home = household(db.db(), "Timeline").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let private = asset(&mut tx, &alice, Uuid::now_v7(), "2026-05-01 10:00:00").await;
        tx.commit().await.unwrap();

        let empty = get(&app(db.db(), bob.clone()), "/timeline/buckets", None).await;

        assert_eq!(empty.0, http::StatusCode::OK);
        assert_eq!(empty.2["buckets"], serde_json::json!([]));

        let mut tx = begin(db.db(), home).await;
        let shared_file = Uuid::now_v7();
        let shared = asset(&mut tx, &alice, shared_file, "2026-07-01 10:00:00").await;
        let album_only = asset(&mut tx, &alice, Uuid::now_v7(), "2026-06-01 10:00:00").await;
        let album = Uuid::now_v7();
        let grant = |object: ObjectRef, relation: &str, subject: SubjectRef| {
            TupleWrite::permanent(TupleKey::new(object, relation, subject))
        };
        let add = [
            grant(
                ObjectRef::new("files/file", shared_file),
                "viewer",
                account(&bob),
            ),
            grant(
                ObjectRef::new("photos/album", album),
                "owner",
                account(&alice),
            ),
            grant(
                ObjectRef::new("photos/album", album),
                "viewer",
                account(&bob),
            ),
            grant(
                ObjectRef::new("photos/asset", album_only),
                "in_album",
                SubjectRef::new("photos/album", album),
            ),
        ];
        engine().write(&mut tx, &alice, &add, &[]).await.unwrap();
        tx.commit().await.unwrap();
        let app = app(db.db(), bob);

        let list = get(&app, "/timeline/buckets", None).await;

        assert_eq!(list.0, http::StatusCode::OK);
        let buckets = list.2["buckets"].as_array().unwrap();
        assert_eq!(buckets.len(), 1);
        assert_eq!(buckets[0]["key"], "2026-07");
        assert_eq!(buckets[0]["count"], 1);
        for hidden in ["2026-06", "2026-05"] {
            let month = get(&app, &format!("/timeline/buckets/{hidden}"), None).await;
            assert_eq!(month.2["items"].as_array().unwrap().len(), 0, "{hidden}");
        }
        let month = get(&app, "/timeline/buckets/2026-07", None).await;
        assert_eq!(month.0, http::StatusCode::OK);
        let items = month.2["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], format!("stube:photos:asset:{shared}"));
        let body = month.2.to_string();
        assert!(!body.contains(&private.to_string()));
        assert!(!body.contains(&album_only.to_string()));
    }

    #[tokio::test]
    async fn bucket_contents_are_ordered_and_compact() {
        let db = migrated().await;
        let home = household(db.db(), "Timeline").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let earlier = asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-01 10:00:00").await;
        let later = asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-02 10:00:00").await;
        tx.commit().await.unwrap();

        let response = get(
            &app(db.db(), alice.clone()),
            "/timeline/buckets/2026-07",
            None,
        )
        .await;

        assert_eq!(
            response.0,
            http::StatusCode::OK,
            "contents response: {}",
            response.2
        );
        assert_eq!(response.2["items"].as_array().unwrap().len(), 2);
        assert_eq!(
            response.2["items"][0]["id"],
            format!("stube:photos:asset:{later}")
        );
        assert_eq!(
            response.2["items"][1]["id"],
            format!("stube:photos:asset:{earlier}")
        );
        assert_eq!(response.2["items"][0]["w"], 320);
        assert_eq!(response.2["items"][0]["h"], 240);
        assert_eq!(response.2["items"][0]["kind"], "photo");
        assert!(response.2["items"][0]["duration_ms"].is_null());
        assert!(!response.2["items"][0]["favourite"].as_bool().unwrap());
        assert_eq!(response.2["items"][0]["thumbhash"], "AQID");
        let etag = response.1[http::header::ETAG].to_str().unwrap().to_owned();
        let unchanged = get(
            &app(db.db(), alice),
            "/timeline/buckets/2026-07",
            Some(&etag),
        )
        .await;
        assert_eq!(unchanged.0, http::StatusCode::NOT_MODIFIED);
        assert_eq!(unchanged.1[http::header::ETAG], etag);
    }

    #[tokio::test]
    async fn rotated_photo_keeps_display_dimensions_in_bucket() {
        let db = migrated().await;
        let home = household(db.db(), "Timeline").await;
        let alice = member(db.db(), home, "owner").await;
        let mut tx = begin(db.db(), home).await;
        let rotated = asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-02 10:00:00").await;
        let upright = asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-01 10:00:00").await;
        // Stored dimensions are display-oriented already: a portrait photo shot with
        // orientation 6 is 3024 wide and 4032 high.
        for (id, orientation, width, height) in [
            (rotated, 6_i16, 3024_i32, 4032_i32),
            (upright, 1, 4032, 3024),
        ] {
            sqlx::query(
                "UPDATE m_photos.assets SET orientation = $2, width = $3, height = $4 WHERE id = $1",
            )
            .bind(id)
            .bind(orientation)
            .bind(width)
            .bind(height)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();

        let response = get(&app(db.db(), alice), "/timeline/buckets/2026-07", None).await;

        assert_eq!(response.0, http::StatusCode::OK);
        let items = &response.2["items"];
        assert_eq!(items[0]["id"], format!("stube:photos:asset:{rotated}"));
        assert_eq!(
            (items[0]["w"].clone(), items[0]["h"].clone()),
            (3024.into(), 4032.into())
        );
        assert_eq!(
            (items[1]["w"].clone(), items[1]["h"].clone()),
            (4032.into(), 3024.into())
        );
    }

    #[tokio::test]
    async fn link_timeline_is_403_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Timeline").await;
        let link = Principal::mint(
            PrincipalKind::Link,
            Jti::new("photos-link-test"),
            Scopes::default(),
        )
        .with_household_id(home);

        let response = get(&app(db.db(), link), "/timeline/buckets", None).await;

        assert_problem(
            &response,
            http::StatusCode::FORBIDDEN,
            "urn:stube:problem:forbidden",
        );
    }

    #[tokio::test]
    async fn hidden_view_step_up_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Timeline").await;
        let alice = member(db.db(), home, "owner").await;

        let response = get(&app(db.db(), alice), "/timeline/buckets?view=hidden", None).await;

        assert_problem(
            &response,
            http::StatusCode::UNAUTHORIZED,
            "urn:stube:problem:step-up-required",
        );
    }

    const SPACE: Uuid = Uuid::from_u128(0xa);

    async fn live_still(tx: &mut HouseholdTx, owner: &Principal) -> (Uuid, Uuid) {
        let file = Uuid::now_v7();
        let id = asset(tx, owner, file, "2026-07-12 10:00:00").await;
        sqlx::query("UPDATE m_photos.assets SET space_id = $2 WHERE id = $1")
            .bind(id)
            .bind(SPACE)
            .execute(tx.conn())
            .await
            .unwrap();
        (id, file)
    }

    /// A ready clip of `still`, in its space, folder and stem, readable by `viewer`.
    async fn clip_of(tx: &mut HouseholdTx, viewer: &Principal, still: Uuid) -> (Uuid, Uuid) {
        let (id, file) = (Uuid::now_v7(), Uuid::now_v7());
        sqlx::query(
            "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
             kind, media_type, size, file_name, folder_path, state, duration_ms, taken_local, \
             taken_at, taken_source, space_id, motion_of, file_etag) \
             SELECT household_id, $1, $2, 1, 'managed', 'video', 'video/quicktime', 17, 'a.mov', \
             folder_path, 'ready', 2800, taken_local, taken_at, 'mtime', space_id, id, '\"clip\"' \
             FROM m_photos.assets WHERE id = $3",
        )
        .bind(id)
        .bind(file)
        .bind(still)
        .execute(tx.conn())
        .await
        .unwrap();
        let add = [
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/asset", id),
                "source",
                SubjectRef::new("files/file", file),
            )),
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/file", file),
                "viewer",
                account(viewer),
            )),
        ];
        engine().write(tx, viewer, &add, &[]).await.unwrap();
        (id, file)
    }

    pub(crate) async fn live_photo(
        db: &Db,
        home: stube_sdk::HouseholdId,
        owner: &Principal,
    ) -> (Uuid, Uuid, Uuid) {
        let mut tx = begin(db, home).await;
        let (still, still_file) = live_still(&mut tx, owner).await;
        let (clip, _) = clip_of(&mut tx, owner, still).await;
        tx.commit().await.unwrap();
        (still, clip, still_file)
    }

    async fn execute(db: &Db, home: stube_sdk::HouseholdId, sql: &'static str, id: Uuid) {
        let mut tx = begin(db, home).await;
        sqlx::query(sql).bind(id).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    pub(crate) async fn motion(
        app: &Router,
        still: Uuid,
        query: &str,
        range: Option<&str>,
    ) -> (http::StatusCode, http::HeaderMap, Bytes) {
        motion_if_range(app, still, query, range, None).await
    }

    async fn motion_if_range(
        app: &Router,
        still: Uuid,
        query: &str,
        range: Option<&str>,
        if_range: Option<&str>,
    ) -> (http::StatusCode, http::HeaderMap, Bytes) {
        let uri = format!("/api/photos/v1/assets/{still}/motion{query}");
        fetch(app, &uri, range, if_range).await
    }

    async fn fetch(
        app: &Router,
        uri: &str,
        range: Option<&str>,
        if_range: Option<&str>,
    ) -> (http::StatusCode, http::HeaderMap, Bytes) {
        let mut request = http::Request::builder()
            .method(http::Method::GET)
            .uri(uri)
            .header(http::header::AUTHORIZATION, "Bearer timeline-test");
        if let Some(range) = range {
            request = request.header(http::header::RANGE, range);
        }
        if let Some(if_range) = if_range {
            request = request.header(http::header::IF_RANGE, if_range);
        }
        let response = app
            .clone()
            .oneshot(request.body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (status, headers, body)
    }

    fn not_found_problem(response: &(http::StatusCode, http::HeaderMap, Bytes), why: &str) {
        let body: serde_json::Value = serde_json::from_slice(&response.2).unwrap_or_default();
        assert_eq!(response.0, http::StatusCode::NOT_FOUND, "{why}");
        assert_eq!(body["type"], "urn:stube:problem:not-found", "{why}");
    }

    #[tokio::test]
    async fn motion_streams_the_paired_clip() {
        let db = migrated().await;
        let home = household(db.db(), "Motion").await;
        let owner = member(db.db(), home, "owner").await;
        let (still, ..) = live_photo(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), owner);

        let (status, headers, body) = motion(&app, still, "", None).await;

        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(&body[..], CLIP_BYTES);
        assert_eq!(headers[http::header::CONTENT_TYPE], "video/quicktime");
        assert_eq!(headers[http::header::ACCEPT_RANGES], "bytes");
        assert_eq!(headers[http::header::CONTENT_LENGTH], "17");
        assert_safe_headers(&headers);
    }

    #[tokio::test]
    async fn motion_range_returns_partial_content() {
        let db = migrated().await;
        let home = household(db.db(), "Motion range").await;
        let owner = member(db.db(), home, "owner").await;
        let (still, ..) = live_photo(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), owner);

        let (status, headers, body) = motion(&app, still, "", Some("bytes=7-10")).await;
        assert_eq!(status, http::StatusCode::PARTIAL_CONTENT);
        assert_eq!(&body[..], b"clip");
        assert_eq!(headers[http::header::CONTENT_RANGE], "bytes 7-10/17");
        assert_eq!(headers[http::header::CONTENT_LENGTH], "4");

        let (status, headers, body) = motion(&app, still, "", Some("bytes=-5")).await;
        assert_eq!(status, http::StatusCode::PARTIAL_CONTENT);
        assert_eq!(&body[..], b"bytes");
        assert_eq!(headers[http::header::CONTENT_RANGE], "bytes 12-16/17");

        let (status, headers, body) = motion(&app, still, "", Some("bytes=99-")).await;
        let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, http::StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(
            problem["type"],
            "urn:stube:problem:blobs:range-not-satisfiable"
        );
        assert_eq!(headers[http::header::CONTENT_RANGE], "bytes */17");
    }

    #[tokio::test]
    async fn if_range_match_returns_partial_content() {
        let db = migrated().await;
        let home = household(db.db(), "If-Range match").await;
        let owner = member(db.db(), home, "owner").await;
        let (still, ..) = live_photo(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), owner);

        let (status, headers, body) =
            motion_if_range(&app, still, "", Some("bytes=7-10"), Some("\"clip\"")).await;

        assert_eq!(status, http::StatusCode::PARTIAL_CONTENT);
        assert_eq!(&body[..], b"clip");
        assert_eq!(headers[http::header::ETAG], "\"clip\"");
    }

    #[tokio::test]
    async fn if_range_mismatch_returns_full_content() {
        let db = migrated().await;
        let home = household(db.db(), "If-Range mismatch").await;
        let owner = member(db.db(), home, "owner").await;
        let (still, ..) = live_photo(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), owner);

        for if_range in ["\"other\"", "W/\"clip\""] {
            let (status, headers, body) =
                motion_if_range(&app, still, "", Some("bytes=7-10"), Some(if_range)).await;

            assert_eq!(status, http::StatusCode::OK, "{if_range}");
            assert_eq!(&body[..], CLIP_BYTES, "{if_range}");
            assert!(
                !headers.contains_key(http::header::CONTENT_RANGE),
                "{if_range}"
            );
        }
    }

    #[tokio::test]
    async fn if_range_date_returns_full_content() {
        let db = migrated().await;
        let home = household(db.db(), "If-Range date").await;
        let owner = member(db.db(), home, "owner").await;
        let (still, ..) = live_photo(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), owner);

        let (status, _, body) = motion_if_range(
            &app,
            still,
            "",
            Some("bytes=7-10"),
            Some("Wed, 21 Oct 2015 07:28:00 GMT"),
        )
        .await;

        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(&body[..], CLIP_BYTES);
    }

    #[tokio::test]
    async fn motion_refuses_a_replaced_clip_version() {
        let db = migrated().await;
        let home = household(db.db(), "Replaced clip").await;
        let owner = member(db.db(), home, "owner").await;
        let (still, clip, _) = live_photo(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), owner);

        execute(
            db.db(),
            home,
            "UPDATE m_photos.assets SET file_etag = '\"older\"' WHERE id = $1",
            clip,
        )
        .await;
        not_found_problem(
            &motion(&app, still, "", None).await,
            "the stored etag is not the one read",
        );
    }

    #[tokio::test]
    async fn motion_without_a_stored_etag_is_404() {
        let db = migrated().await;
        let home = household(db.db(), "Unbound clip").await;
        let owner = member(db.db(), home, "owner").await;
        let (still, clip, _) = live_photo(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), owner);
        execute(
            db.db(),
            home,
            "UPDATE m_photos.assets SET file_etag = NULL WHERE id = $1",
            clip,
        )
        .await;

        not_found_problem(
            &motion(&app, still, "", None).await,
            "readiness cannot be tied to the bytes",
        );
    }

    #[tokio::test]
    async fn motion_denied_is_404_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Motion denied").await;
        let owner = member(db.db(), home, "owner").await;
        let stranger = member(db.db(), home, "member").await;
        let (still, ..) = live_photo(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), stranger);

        not_found_problem(&motion(&app, still, "", None).await, "no view on the still");
    }

    #[tokio::test]
    async fn private_clip_of_a_shared_still_is_404() {
        let db = migrated().await;
        let home = household(db.db(), "Private clip").await;
        let owner = member(db.db(), home, "owner").await;
        let friend = member(db.db(), home, "member").await;
        let (still, _, still_file) = live_photo(db.db(), home, &owner).await;
        let mut tx = begin(db.db(), home).await;
        let share = [TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/file", still_file),
            "viewer",
            account(&friend),
        ))];
        engine().write(&mut tx, &owner, &share, &[]).await.unwrap();
        let still_ref = ObjectRef::new("photos/asset", still);
        assert!(
            engine()
                .check(&mut tx, &friend, "view", &still_ref)
                .await
                .unwrap()
        );
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), friend);

        not_found_problem(&motion(&app, still, "", None).await, "no view on the clip");
    }

    #[tokio::test]
    async fn link_principal_motion_is_404_even_with_view_on_both() {
        let db = migrated().await;
        let home = household(db.db(), "Link motion").await;
        let owner = member(db.db(), home, "owner").await;
        let (still, clip, _) = live_photo(db.db(), home, &owner).await;
        let link = Uuid::now_v7();
        let mut tx = db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
             token_hash, expires_at, created_by) VALUES ($1, $2, 'photos/asset', $3, 'viewer', \
             $4, now() + interval '1 day', $1)",
        )
        .bind(link)
        .bind(home)
        .bind(still)
        .bind(vec![7_u8; 32])
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut tx = begin(db.db(), home).await;
        let add = [still, clip].map(|asset| {
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/asset", asset),
                "viewer",
                SubjectRef::new("core/link", link),
            ))
        });
        engine().write(&mut tx, &owner, &add, &[]).await.unwrap();
        tx.commit().await.unwrap();
        let principal = Principal::mint_link(
            stube_sdk::GlobalId::from_parts("core", "link", link).unwrap(),
            home,
            Jti::new("link"),
            ["core:read", "photos:read"].into_iter().collect(),
        );
        let app = gateway_app(db.db(), principal.clone());
        let mut tx = begin(db.db(), home).await;
        for asset in [still, clip] {
            assert!(
                engine()
                    .check(
                        &mut tx,
                        &principal,
                        "view",
                        &ObjectRef::new("photos/asset", asset)
                    )
                    .await
                    .unwrap(),
                "the link can view both assets"
            );
        }
        tx.commit().await.unwrap();

        not_found_problem(
            &motion(&app, still, "", None).await,
            "link principal until companions exist",
        );
    }

    #[tokio::test]
    async fn album_viewer_of_the_still_only_is_404() {
        let db = migrated().await;
        let home = household(db.db(), "Album viewer").await;
        let owner = member(db.db(), home, "owner").await;
        let guest = member(db.db(), home, "member").await;
        let (still, ..) = live_photo(db.db(), home, &owner).await;
        let album = Uuid::now_v7();
        let mut tx = begin(db.db(), home).await;
        let add = [
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/album", album),
                "owner",
                account(&owner),
            )),
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/album", album),
                "viewer",
                account(&guest),
            )),
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/asset", still),
                "in_album",
                SubjectRef::new("photos/album", album),
            )),
        ];
        engine().write(&mut tx, &owner, &add, &[]).await.unwrap();
        assert!(
            engine()
                .check(
                    &mut tx,
                    &guest,
                    "view",
                    &ObjectRef::new("photos/asset", still)
                )
                .await
                .unwrap()
        );
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), guest);

        not_found_problem(
            &motion(&app, still, "", None).await,
            "album viewer of the still",
        );
    }

    #[tokio::test]
    async fn unpaired_or_stale_pairing_is_404() {
        let db = migrated().await;
        let home = household(db.db(), "Stale pairing").await;
        let owner = member(db.db(), home, "owner").await;
        let app = gateway_app(db.db(), owner.clone());
        let stale = [
            (
                "no partner",
                "UPDATE m_photos.assets SET motion_of = NULL WHERE id = $1",
                true,
            ),
            (
                "other space",
                "UPDATE m_photos.assets SET space_id = gen_random_uuid() WHERE id = $1",
                true,
            ),
            (
                "clip without a space",
                "UPDATE m_photos.assets SET space_id = NULL WHERE id = $1",
                true,
            ),
            (
                "still without a space",
                "UPDATE m_photos.assets SET space_id = NULL WHERE id = $1",
                false,
            ),
            (
                "trashed clip",
                "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
                true,
            ),
            (
                "trashed still",
                "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
                false,
            ),
            (
                "40 s clip",
                "UPDATE m_photos.assets SET duration_ms = 40000 WHERE id = $1",
                true,
            ),
            (
                "different stem",
                "UPDATE m_photos.assets SET file_name = 'b.mov' WHERE id = $1",
                true,
            ),
            (
                "clip is a photo",
                "UPDATE m_photos.assets SET kind = 'photo' WHERE id = $1",
                true,
            ),
        ];

        for (why, sql, on_clip) in stale {
            let (still, clip, _) = live_photo(db.db(), home, &owner).await;
            let before = motion(&app, still, "", None).await;
            assert_eq!(before.0, http::StatusCode::OK, "{why}: fresh pair");
            execute(db.db(), home, sql, if on_clip { clip } else { still }).await;

            not_found_problem(&motion(&app, still, "", None).await, why);
        }
    }

    const ORIGINAL_NAME: &str = "Café 100%.jpg";

    /// A ready photo whose file `ClipContent` serves, extracted at the version it carries.
    async fn original_photo(
        db: &Db,
        home: stube_sdk::HouseholdId,
        owner: &Principal,
    ) -> (Uuid, Uuid) {
        let (file, mut tx) = (Uuid::now_v7(), begin(db, home).await);
        let id = asset(&mut tx, owner, file, "2026-07-12 10:00:00").await;
        sqlx::query(
            "UPDATE m_photos.assets SET file_etag = '\"clip\"', file_name = $2 WHERE id = $1",
        )
        .bind(id)
        .bind(ORIGINAL_NAME)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        serve_as(file, "image/jpeg");
        (id, file)
    }

    async fn original(
        app: &Router,
        id: Uuid,
        query: &str,
        range: Option<&str>,
    ) -> (http::StatusCode, http::HeaderMap, Bytes) {
        fetch(
            app,
            &format!("/api/photos/v1/assets/{id}/original{query}"),
            range,
            None,
        )
        .await
    }

    /// The headers that keep stored bytes out of the shell's origin (files design D7).
    fn assert_safe_headers(headers: &http::HeaderMap) {
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["cross-origin-resource-policy"], "same-origin");
        assert_eq!(
            headers[http::header::CONTENT_SECURITY_POLICY],
            "sandbox; default-src 'none'; img-src 'self'; media-src 'self'"
        );
    }

    fn problem_type(response: &(http::StatusCode, http::HeaderMap, Bytes)) -> String {
        let body: serde_json::Value = serde_json::from_slice(&response.2).unwrap_or_default();
        body["type"].as_str().unwrap_or_default().to_owned()
    }

    async fn hide_original(db: &Db, home: stube_sdk::HouseholdId, owner: &Principal, id: Uuid) {
        let mut tx = begin(db, home).await;
        sqlx::query(
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, \
             hidden) VALUES (core.current_household(), $1, $2, true)",
        )
        .bind(id)
        .bind(owner.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn ranged_original_206() {
        let db = migrated().await;
        let home = household(db.db(), "Original range").await;
        let owner = member(db.db(), home, "owner").await;
        let (id, _) = original_photo(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), owner);

        let (status, headers, body) = original(&app, id, "", Some("bytes=7-10")).await;

        assert_eq!(status, http::StatusCode::PARTIAL_CONTENT);
        assert_eq!(&body[..], b"clip");
        assert_eq!(headers[http::header::CONTENT_RANGE], "bytes 7-10/17");
        assert_eq!(headers[http::header::CONTENT_LENGTH], "4");
    }

    #[tokio::test]
    async fn original_full_200_has_inline_filename() {
        let db = migrated().await;
        let home = household(db.db(), "Original full").await;
        let owner = member(db.db(), home, "owner").await;
        let (id, _) = original_photo(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), owner);

        let (status, headers, body) = original(&app, id, "", None).await;

        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(&body[..], CLIP_BYTES);
        assert_eq!(
            headers[http::header::CONTENT_DISPOSITION],
            "inline; filename=\"Caf_ 100%.jpg\"; filename*=UTF-8''Caf%C3%A9%20100%25.jpg"
        );
        assert_safe_headers(&headers);
        assert_eq!(headers[http::header::ACCEPT_RANGES], "bytes");
        assert_eq!(headers[http::header::ETAG], "\"clip\"");
        assert_eq!(headers[http::header::CACHE_CONTROL], "private, no-cache");
    }

    #[tokio::test]
    async fn original_svg_is_attachment() {
        let db = migrated().await;
        let home = household(db.db(), "Original svg").await;
        let owner = member(db.db(), home, "owner").await;
        let (id, file) = original_photo(db.db(), home, &owner).await;
        serve_as(file, "image/svg+xml");
        let app = gateway_app(db.db(), owner);

        let (status, headers, _) = original(&app, id, "", None).await;

        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(
            headers[http::header::CONTENT_DISPOSITION],
            "attachment; filename=\"Caf_ 100%.jpg\"; filename*=UTF-8''Caf%C3%A9%20100%25.jpg"
        );
        assert_safe_headers(&headers);
    }

    #[tokio::test]
    async fn heic_original_keeps_its_type_and_name() {
        let db = migrated().await;
        let home = household(db.db(), "Original heic").await;
        let owner = member(db.db(), home, "owner").await;
        let (id, file) = original_photo(db.db(), home, &owner).await;
        serve_as(file, "image/heic");
        let app = gateway_app(db.db(), owner);

        let (status, headers, _) = original(&app, id, "", None).await;

        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(headers[http::header::CONTENT_TYPE], "image/heic");
        assert_eq!(
            headers[http::header::CONTENT_DISPOSITION],
            "attachment; filename=\"Caf_ 100%.jpg\"; filename*=UTF-8''Caf%C3%A9%20100%25.jpg"
        );
        assert_safe_headers(&headers);
    }

    #[tokio::test]
    async fn read_for_passes_asset_as_via() {
        let db = migrated().await;
        let home = household(db.db(), "Original via").await;
        let owner = member(db.db(), home, "owner").await;
        let (id, file) = original_photo(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), owner);

        let (status, ..) = original(&app, id, "", None).await;

        assert_eq!(status, http::StatusCode::OK);
        assert!(VIA_SEEN.lock().unwrap().contains(&(
            format!("stube:files:file:{file}"),
            format!("stube:photos:asset:{id}")
        )));
    }

    #[tokio::test]
    async fn album_viewer_downloads_without_file_access() {
        let db = migrated().await;
        let home = household(db.db(), "Original share").await;
        let owner = member(db.db(), home, "owner").await;
        let guest = member(db.db(), home, "member").await;
        let (id, file) = original_photo(db.db(), home, &owner).await;
        let mut tx = begin(db.db(), home).await;
        let share = crate::test_support::through_album(id, &guest);
        engine().write(&mut tx, &owner, &share, &[]).await.unwrap();
        assert!(
            !engine()
                .check(&mut tx, &guest, "view", &ObjectRef::new("files/file", file))
                .await
                .unwrap(),
            "the guest has no access to the file itself"
        );
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), guest);

        let (status, _, body) = original(&app, id, "", None).await;

        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(&body[..], CLIP_BYTES);
    }

    #[tokio::test]
    async fn original_denied_is_404_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Original denied").await;
        let other_home = household(db.db(), "Original elsewhere").await;
        let owner = member(db.db(), home, "owner").await;
        let stranger = member(db.db(), home, "member").await;
        let outsider = member(db.db(), other_home, "owner").await;
        let owner_app = gateway_app(db.db(), owner.clone());
        let (_, clip, _) = live_photo(db.db(), home, &owner).await;
        let (trashed, _) = original_photo(db.db(), home, &owner).await;
        execute(
            db.db(),
            home,
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
            trashed,
        )
        .await;
        let (visible, _) = original_photo(db.db(), home, &owner).await;
        let unknown = Uuid::now_v7();

        for (why, app, id) in [
            ("no access", gateway_app(db.db(), stranger), visible),
            ("other household", gateway_app(db.db(), outsider), visible),
            ("unknown asset", owner_app.clone(), unknown),
            ("trashed", owner_app.clone(), trashed),
            ("paired clip", owner_app, clip),
        ] {
            not_found_problem(&original(&app, id, "", None).await, why);
        }
    }

    #[tokio::test]
    async fn hidden_original_is_404_without_flag() {
        let db = migrated().await;
        let home = household(db.db(), "Original hidden").await;
        let owner = member(db.db(), home, "owner").await;
        let (id, _) = original_photo(db.db(), home, &owner).await;
        hide_original(db.db(), home, &owner, id).await;
        let fresh = owner.with_auth_time(time::OffsetDateTime::now_utc());
        let app = gateway_app(db.db(), fresh);

        not_found_problem(&original(&app, id, "", None).await, "hidden, no flag");
        let (status, _, body) = original(&app, id, "?include_hidden=true", None).await;
        assert_eq!(status, http::StatusCode::OK, "hidden, flag, recent sign-in");
        assert_eq!(&body[..], CLIP_BYTES);
    }

    #[tokio::test]
    async fn hidden_original_with_flag_needs_step_up() {
        let db = migrated().await;
        let home = household(db.db(), "Original step-up").await;
        let owner = member(db.db(), home, "owner").await;
        let (id, _) = original_photo(db.db(), home, &owner).await;
        hide_original(db.db(), home, &owner, id).await;
        let stale = owner.with_auth_time(time::OffsetDateTime::now_utc() - time::Duration::days(1));
        let app = gateway_app(db.db(), stale);

        let response = original(&app, id, "?include_hidden=true", None).await;

        assert_eq!(response.0, http::StatusCode::UNAUTHORIZED);
        assert_eq!(
            problem_type(&response),
            "urn:stube:problem:step-up-required"
        );
        assert!(response.1.contains_key(http::header::WWW_AUTHENTICATE));
    }

    #[tokio::test]
    async fn link_original_is_403_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Original link").await;
        let owner = member(db.db(), home, "owner").await;
        let (id, _) = original_photo(db.db(), home, &owner).await;
        let link = Uuid::now_v7();
        let mut tx = db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
             token_hash, expires_at, created_by) VALUES ($1, $2, 'photos/asset', $3, 'viewer', \
             $4, now() + interval '1 day', $1)",
        )
        .bind(link)
        .bind(home)
        .bind(id)
        .bind(vec![7_u8; 32])
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut tx = begin(db.db(), home).await;
        let share = [TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("photos/asset", id),
            "viewer",
            SubjectRef::new("core/link", link),
        ))];
        engine().write(&mut tx, &owner, &share, &[]).await.unwrap();
        tx.commit().await.unwrap();
        let principal = Principal::mint_link(
            stube_sdk::GlobalId::from_parts("core", "link", link).unwrap(),
            home,
            Jti::new("link"),
            ["core:read", "photos:read"].into_iter().collect(),
        );
        let mut tx = begin(db.db(), home).await;
        assert!(
            engine()
                .check(
                    &mut tx,
                    &principal,
                    "view",
                    &ObjectRef::new("photos/asset", id)
                )
                .await
                .unwrap(),
            "the link can view the asset"
        );
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), principal);

        let response = original(&app, id, "", None).await;

        assert_eq!(response.0, http::StatusCode::FORBIDDEN);
        assert_eq!(problem_type(&response), "urn:stube:problem:forbidden");
    }

    #[tokio::test]
    async fn offline_mount_is_source_unavailable_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Original offline").await;
        let owner = member(db.db(), home, "owner").await;
        let (id, _) = original_photo(db.db(), home, &owner).await;
        let app = gateway_app_with(db.db(), owner, true);

        let response = original(&app, id, "", None).await;

        assert_eq!(response.0, http::StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            problem_type(&response),
            "urn:stube:problem:photos:source-unavailable"
        );
        assert_eq!(response.1[http::header::RETRY_AFTER], "30");
    }

    #[tokio::test]
    async fn changed_file_etag_is_404_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Original replaced").await;
        let owner = member(db.db(), home, "owner").await;
        let (id, _) = original_photo(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), owner);
        execute(
            db.db(),
            home,
            "UPDATE m_photos.assets SET file_etag = '\"older\"' WHERE id = $1",
            id,
        )
        .await;

        not_found_problem(
            &original(&app, id, "", None).await,
            "the stored etag is not the one read",
        );
    }

    #[tokio::test]
    async fn motion_source_unavailable_is_503_with_retry_after() {
        let db = migrated().await;
        let home = household(db.db(), "Offline motion").await;
        let owner = member(db.db(), home, "owner").await;
        let (still, ..) = live_photo(db.db(), home, &owner).await;
        let app = gateway_app_with(db.db(), owner, true);

        let (status, headers, body) = motion(&app, still, "", None).await;

        let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, http::StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            problem["type"],
            "urn:stube:problem:photos:source-unavailable"
        );
        assert_eq!(headers[http::header::RETRY_AFTER], "30");
    }

    #[tokio::test]
    async fn denied_caller_with_offline_source_still_gets_404() {
        let db = migrated().await;
        let home = household(db.db(), "Offline denied").await;
        let owner = member(db.db(), home, "owner").await;
        let stranger = member(db.db(), home, "member").await;
        let friend = member(db.db(), home, "member").await;
        let (still, _, still_file) = live_photo(db.db(), home, &owner).await;
        let mut tx = begin(db.db(), home).await;
        let share = [TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/file", still_file),
            "viewer",
            account(&friend),
        ))];
        engine().write(&mut tx, &owner, &share, &[]).await.unwrap();
        tx.commit().await.unwrap();

        for (who, why) in [
            (stranger, "no view on the photo"),
            (friend, "view on the photo, none on the clip"),
        ] {
            let app = gateway_app_with(db.db(), who, true);
            not_found_problem(&motion(&app, still, "", None).await, why);
        }
    }

    #[tokio::test]
    async fn unready_clip_is_404() {
        let db = migrated().await;
        let home = household(db.db(), "Unready clip").await;
        let owner = member(db.db(), home, "owner").await;
        let app = gateway_app(db.db(), owner.clone());

        for (state, on_clip) in [("pending", true), ("failed", true), ("pending", false)] {
            let (still, clip, _) = live_photo(db.db(), home, &owner).await;
            let mut tx = begin(db.db(), home).await;
            sqlx::query("UPDATE m_photos.assets SET state = $2 WHERE id = $1")
                .bind(if on_clip { clip } else { still })
                .bind(state)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();

            not_found_problem(&motion(&app, still, "", None).await, state);
        }
    }

    #[tokio::test]
    async fn hidden_still_needs_step_up_for_motion() {
        let db = migrated().await;
        let home = household(db.db(), "Hidden motion").await;
        let owner = member(db.db(), home, "owner").await;
        let app = gateway_app(db.db(), owner.clone());

        for hide_clip in [false, true] {
            let (still, clip, _) = live_photo(db.db(), home, &owner).await;
            let mut tx = begin(db.db(), home).await;
            sqlx::query(
                "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, \
                 hidden) VALUES (core.current_household(), $1, $2, true)",
            )
            .bind(if hide_clip { clip } else { still })
            .bind(owner.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();

            not_found_problem(
                &motion(&app, still, "", None).await,
                "hidden without the flag",
            );
            let (status, headers, body) = motion(&app, still, "?include_hidden=true", None).await;
            let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(status, http::StatusCode::UNAUTHORIZED);
            assert_eq!(problem["type"], "urn:stube:problem:step-up-required");
            assert!(headers.contains_key(http::header::WWW_AUTHENTICATE));
        }
    }

    #[test]
    fn motion_route_is_registered_as_a_documented_binary_stream() {
        let routes = super::routes(&None);
        let route = routes
            .iter()
            .find(|route| route.path == "/assets/{id}/motion")
            .unwrap();
        assert_eq!(route.method, http::Method::GET);
        let operation = serde_json::to_value(super::motion_operation()).unwrap();
        assert_eq!(
            operation["responses"]["200"]["content"]["video/quicktime"]["schema"]["format"],
            "binary"
        );
        assert!(operation["responses"]["206"].is_object());
        assert!(operation["responses"]["416"].is_object());
        let range = operation["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|parameter| parameter["name"] == "Range")
            .unwrap();
        assert_eq!(
            (range["in"].as_str(), range["required"].as_bool()),
            (Some("header"), Some(false))
        );
        for (status, header) in [
            ("200", "Accept-Ranges"),
            ("206", "Accept-Ranges"),
            ("206", "Content-Range"),
            ("416", "Content-Range"),
            ("200", "ETag"),
            ("206", "ETag"),
            ("503", "Retry-After"),
        ] {
            assert!(
                operation["responses"][status]["headers"][header].is_object(),
                "{status} documents {header}"
            );
        }
    }

    #[test]
    fn photos_route_shapes_match_the_client_contract() {
        let routes = super::routes(&None);
        let paths: Vec<_> = routes.iter().map(|route| route.path).collect();

        assert_eq!(
            paths,
            [
                "/timeline/buckets",
                "/timeline/buckets/{key}",
                "/assets/{id}/thumbnail/{variant}",
                "/assets/{id}/motion",
                "/assets/{id}/original",
                "/assets/lookup",
                "/assets/state",
                "/assets/{id}",
                "/albums",
                "/albums",
                "/albums/left-behind",
                "/albums/left-behind/{id}",
                "/albums/{id}",
                "/albums/{id}",
                "/albums/{id}",
                "/albums/{id}/assets",
                "/albums/{id}/assets",
                "/albums/{id}/assets/remove",
                "/albums/{id}/seen",
                "/downloads",
                "/downloads/{token}",
                "/phone-backups",
                "/phone-backups",
            ]
        );
    }

    struct SharedPair {
        still: Uuid,
        clip: Uuid,
        clip_file: Uuid,
    }

    /// A live pair of `owner`'s that `friend` may view on the sides asked for.
    async fn shared_pair(
        db: &Db,
        home: stube_sdk::HouseholdId,
        owner: &Principal,
        friend: &Principal,
        on_still: bool,
        on_clip: bool,
    ) -> SharedPair {
        let mut tx = begin(db, home).await;
        let (still, still_file) = live_still(&mut tx, owner).await;
        let (clip, clip_file) = clip_of(&mut tx, owner, still).await;
        let shared = [(on_still, still_file), (on_clip, clip_file)]
            .into_iter()
            .filter(|(wanted, _)| *wanted)
            .map(|(_, file)| {
                TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/file", file),
                    "viewer",
                    account(friend),
                ))
            })
            .collect::<Vec<_>>();
        engine().write(&mut tx, owner, &shared, &[]).await.unwrap();
        tx.commit().await.unwrap();
        SharedPair {
            still,
            clip,
            clip_file,
        }
    }

    async fn flag(
        db: &Db,
        home: stube_sdk::HouseholdId,
        who: &Principal,
        asset: Uuid,
        (hidden, archived): (bool, bool),
    ) {
        let mut tx = begin(db, home).await;
        sqlx::query(
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, \
             hidden, archived) VALUES (core.current_household(), $1, $2, $3, $4)",
        )
        .bind(asset)
        .bind(who.account_id().unwrap().uuid())
        .bind(hidden)
        .bind(archived)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// The ids in July's bucket and its count in the bucket list, for `query` (`?view=..`).
    async fn listing(db: &Db, who: &Principal, query: &str) -> (Vec<String>, u64) {
        let recent = who.clone().with_auth_time(time::OffsetDateTime::now_utc());
        let app = app(db, recent);
        let items = get(&app, &format!("/timeline/buckets/2026-07{query}"), None).await;
        assert_eq!(items.0, http::StatusCode::OK, "{query}: {}", items.2);
        let ids = items.2["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                item["id"]
                    .as_str()
                    .unwrap()
                    .replace("stube:photos:asset:", "")
            })
            .collect();
        let list = get(&app, &format!("/timeline/buckets{query}"), None).await;
        let count = list.2["buckets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|bucket| bucket["key"] == "2026-07")
            .map_or(0, |bucket| bucket["count"].as_u64().unwrap());
        (ids, count)
    }

    async fn clip_visibility_setup() -> (
        stube_db::testing::TestDb,
        stube_sdk::HouseholdId,
        Principal,
        Principal,
    ) {
        let db = migrated().await;
        let home = household(db.db(), "Clip visibility").await;
        let owner = member(db.db(), home, "owner").await;
        let friend = member(db.db(), home, "member").await;
        (db, home, owner, friend)
    }

    #[tokio::test]
    async fn clip_only_viewer_sees_the_clip_in_timeline_items_and_counts() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, false, true).await;

        let (ids, count) = listing(db.db(), &friend, "").await;

        assert_eq!(ids, [pair.clip.to_string()]);
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn viewer_of_both_sees_only_the_still() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;

        for who in [&friend, &owner] {
            let (ids, count) = listing(db.db(), who, "").await;
            assert_eq!(ids, [pair.still.to_string()]);
            assert_eq!(count, 1);
        }
    }

    #[tokio::test]
    async fn clip_of_a_trashed_still_is_listed() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
        execute(
            db.db(),
            home,
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
            pair.still,
        )
        .await;

        for who in [&friend, &owner] {
            let (ids, count) = listing(db.db(), who, "").await;
            assert_eq!(ids, [pair.clip.to_string()]);
            assert_eq!(count, 1);
        }
    }

    #[tokio::test]
    async fn videos_filter_lists_a_clip_only_when_the_still_is_not_visible() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let clip_only = shared_pair(db.db(), home, &owner, &friend, false, true).await;

        let (ids, count) = listing(db.db(), &friend, "?kind=video").await;
        assert_eq!(ids, [clip_only.clip.to_string()]);
        assert_eq!(count, 1);
        let (ids, count) = listing(db.db(), &owner, "?kind=video").await;
        assert_eq!((ids, count), (Vec::new(), 0), "the owner sees the still");
    }

    #[tokio::test]
    async fn hidden_and_archive_views_follow_the_still_rule() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, false, true).await;
        flag(db.db(), home, &friend, pair.clip, (true, false)).await;

        let (ids, _) = listing(db.db(), &friend, "?view=hidden").await;
        assert_eq!(
            ids,
            [pair.clip.to_string()],
            "a hidden clip lists as hidden"
        );
        let (ids, _) = listing(db.db(), &friend, "").await;
        assert!(ids.is_empty(), "and not in the timeline");

        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, false, true).await;
        flag(db.db(), home, &friend, pair.clip, (false, true)).await;
        let (ids, _) = listing(db.db(), &friend, "?view=archive").await;
        assert_eq!(
            ids,
            [pair.clip.to_string()],
            "an archived clip lists as archived"
        );

        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
        flag(db.db(), home, &friend, pair.clip, (true, true)).await;
        for query in ["?view=hidden", "?view=archive"] {
            let (ids, count) = listing(db.db(), &friend, query).await;
            assert_eq!(
                (ids, count),
                (Vec::new(), 0),
                "{query}: the still is visible"
            );
        }
    }

    #[tokio::test]
    async fn counts_match_items_for_every_case() {
        for (on_still, on_clip, trash_still) in [
            (false, true, false),
            (true, false, false),
            (true, true, false),
            (true, true, true),
            (false, true, true),
        ] {
            let (db, home, owner, friend) = clip_visibility_setup().await;
            let pair = shared_pair(db.db(), home, &owner, &friend, on_still, on_clip).await;
            if trash_still {
                execute(
                    db.db(),
                    home,
                    "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
                    pair.still,
                )
                .await;
            }
            for who in [&friend, &owner] {
                for query in ["", "?kind=video", "?kind=photo"] {
                    let (ids, count) = listing(db.db(), who, query).await;
                    assert_eq!(
                        count,
                        u64::try_from(ids.len()).unwrap(),
                        "{on_still} {on_clip} {trash_still} {query}"
                    );
                }
            }
        }
    }

    async fn asset_detail(
        db: &Db,
        who: &Principal,
        id: Uuid,
    ) -> (http::StatusCode, serde_json::Value) {
        let response = get(&app(db, who.clone()), &format!("/assets/{id}"), None).await;
        (response.0, response.2)
    }

    #[tokio::test]
    async fn clip_only_viewer_can_open_the_clip_detail() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, false, true).await;

        let (status, body) = asset_detail(db.db(), &friend, pair.clip).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body["kind"], "video");
        assert_eq!(body["id"], format!("stube:photos:asset:{}", pair.clip));
    }

    #[tokio::test]
    async fn viewer_of_both_gets_404_for_the_clip_detail() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;

        for who in [&friend, &owner] {
            let (status, _) = asset_detail(db.db(), who, pair.clip).await;
            assert_eq!(status, http::StatusCode::NOT_FOUND);
        }
    }

    #[tokio::test]
    async fn clip_detail_never_reveals_the_still() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, false, true).await;

        let (status, body) = asset_detail(db.db(), &friend, pair.clip).await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert!(body.get("motion_of").is_none(), "{body}");
        assert!(
            !body.to_string().contains(&pair.still.to_string()),
            "{body}"
        );
    }

    #[tokio::test]
    async fn clip_only_viewer_can_fetch_the_clip_preview_and_original() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, false, true).await;
        let hash = blake3::hash(b"usable preview bytes").to_hex().to_string();
        let mut tx = begin(db.db(), home).await;
        sqlx::query(
            "INSERT INTO m_photos.derivatives (household_id, asset_id, variant, format, \
             blob_hash, width, height, bytes) VALUES (core.current_household(), $1, \
             'thumb', 'webp', $2, 256, 192, 20)",
        )
        .bind(pair.clip)
        .bind(&hash)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        serve_as(pair.clip_file, "video/quicktime");
        let app = gateway_app(db.db(), friend);

        let thumbnail = fetch(
            &app,
            &format!("/api/photos/v1/assets/{}/thumbnail/thumb", pair.clip),
            None,
            None,
        )
        .await;
        let original = original(&app, pair.clip, "", None).await;

        assert_eq!(thumbnail.0, http::StatusCode::OK, "thumbnail");
        assert_eq!(original.0, http::StatusCode::OK, "original");
    }

    /// `has_motion` of `still` as the July timeline lists it and as its detail answers.
    async fn has_motion(db: &Db, who: &Principal, still: Uuid) -> (bool, bool) {
        let app = app(
            db,
            who.clone().with_auth_time(time::OffsetDateTime::now_utc()),
        );
        let items = get(&app, "/timeline/buckets/2026-07", None).await;
        assert_eq!(items.0, http::StatusCode::OK, "{}", items.2);
        let id = format!("stube:photos:asset:{still}");
        let item = items.2["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id)
            .unwrap_or_else(|| panic!("{id} is listed: {}", items.2));
        let (status, detail) = asset_detail(db, who, still).await;
        assert_eq!(status, http::StatusCode::OK, "{detail}");
        let flag = |body: &serde_json::Value| body["has_motion"].as_bool().expect("a boolean");
        (flag(item), flag(&detail))
    }

    #[tokio::test]
    async fn has_motion_is_true_for_a_viewer_who_can_play_the_motion() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
        let mut tx = begin(db.db(), home).await;
        let plain_file = Uuid::now_v7();
        let plain = asset(&mut tx, &owner, plain_file, "2026-07-13 10:00:00").await;
        tx.commit().await.unwrap();

        for who in [&friend, &owner] {
            assert_eq!(has_motion(db.db(), who, pair.still).await, (true, true));
        }
        assert_eq!(has_motion(db.db(), &owner, plain).await, (false, false));
    }

    #[tokio::test]
    async fn has_motion_is_false_when_the_viewer_cannot_see_the_clip() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, false).await;

        assert_eq!(
            has_motion(db.db(), &friend, pair.still).await,
            (false, false)
        );
        assert_eq!(has_motion(db.db(), &owner, pair.still).await, (true, true));
    }

    #[tokio::test]
    async fn has_motion_is_false_for_an_ineligible_pending_trashed_etagless_or_cross_folder_clip() {
        let cases = [
            (
                "pending",
                "UPDATE m_photos.assets SET state = 'pending' WHERE id = $1",
            ),
            (
                "trashed",
                "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
            ),
            (
                "etagless",
                "UPDATE m_photos.assets SET file_etag = NULL WHERE id = $1",
            ),
            (
                "other folder",
                "UPDATE m_photos.assets SET folder_path = 'Elsewhere' WHERE id = $1",
            ),
            (
                "other space",
                "UPDATE m_photos.assets SET space_id = '00000000-0000-0000-0000-00000000000b' WHERE id = $1",
            ),
            (
                "too long",
                "UPDATE m_photos.assets SET duration_ms = 9000 WHERE id = $1",
            ),
            (
                "other stem",
                "UPDATE m_photos.assets SET file_name = 'b.mov' WHERE id = $1",
            ),
        ];
        for (why, sql) in cases {
            let (db, home, owner, friend) = clip_visibility_setup().await;
            let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
            assert_eq!(
                has_motion(db.db(), &friend, pair.still).await,
                (true, true),
                "{why}: control"
            );

            execute(db.db(), home, sql, pair.clip).await;

            for who in [&friend, &owner] {
                assert_eq!(
                    has_motion(db.db(), who, pair.still).await,
                    (false, false),
                    "{why}"
                );
            }
        }
    }

    #[tokio::test]
    async fn has_motion_is_false_when_the_clip_is_hidden_for_this_account() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
        flag(db.db(), home, &friend, pair.clip, (true, false)).await;

        assert_eq!(
            has_motion(db.db(), &friend, pair.still).await,
            (false, false)
        );
        assert_eq!(has_motion(db.db(), &owner, pair.still).await, (true, true));
    }

    #[tokio::test]
    async fn has_motion_is_false_on_a_clip_listed_to_a_clip_only_viewer() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, false, true).await;
        let app = app(db.db(), friend.clone());

        let items = get(&app, "/timeline/buckets/2026-07", None).await;
        let (status, detail) = asset_detail(db.db(), &friend, pair.clip).await;

        let listed = items.2["items"].as_array().unwrap();
        assert_eq!(listed.len(), 1, "{}", items.2);
        assert_eq!(listed[0]["has_motion"], false);
        assert_eq!(status, http::StatusCode::OK, "{detail}");
        assert_eq!(detail["has_motion"], false);
    }

    #[tokio::test]
    async fn has_motion_never_reveals_the_clip() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
        let app = app(db.db(), friend.clone());

        let items = get(&app, "/timeline/buckets/2026-07", None).await;
        let (_, detail) = asset_detail(db.db(), &friend, pair.still).await;

        for body in [&items.2, &detail] {
            let text = body.to_string();
            assert!(!text.contains(&pair.clip.to_string()), "{text}");
            assert!(!text.contains("motion_of"), "{text}");
            assert!(!text.contains("clip"), "{text}");
        }
        assert_eq!(items.2["items"][0]["has_motion"], true);
    }

    #[tokio::test]
    async fn has_motion_household_isolation() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
        let other_home = household(db.db(), "Elsewhere").await;
        let stranger = member(db.db(), other_home, "owner").await;
        let mut tx = begin(db.db(), other_home).await;
        let own = asset(&mut tx, &stranger, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        tx.commit().await.unwrap();

        assert_eq!(has_motion(db.db(), &stranger, own).await, (false, false));
        let (status, _) = asset_detail(db.db(), &stranger, pair.still).await;
        assert_eq!(status, http::StatusCode::NOT_FOUND);
        assert_eq!(has_motion(db.db(), &owner, pair.still).await, (true, true));
    }

    async fn july_bucket_etag(db: &Db, who: &Principal) -> String {
        let list = get(&app(db, who.clone()), "/timeline/buckets", None).await;
        list.2["buckets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|bucket| bucket["key"] == "2026-07")
            .unwrap()["etag"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[tokio::test]
    async fn gaining_view_of_the_clip_changes_the_stills_bucket_etag() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, false).await;
        let before = july_bucket_etag(db.db(), &friend).await;

        let mut tx = begin(db.db(), home).await;
        let grant = TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/file", pair.clip_file),
            "viewer",
            account(&friend),
        ));
        engine()
            .write(&mut tx, &owner, &[grant], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_ne!(july_bucket_etag(db.db(), &friend).await, before);
        assert_eq!(has_motion(db.db(), &friend, pair.still).await, (true, true));
    }

    /// Clears the pairing the way the `photos.pair` job does.
    async fn clear_pairing(db: &Db, home: stube_sdk::HouseholdId, clip: Uuid) {
        let mut tx = begin(db, home).await;
        let plan = crate::pairing_plan::Plan {
            clear: vec![clip],
            ..crate::pairing_plan::Plan::default()
        };
        crate::pairing_apply::apply(&mut tx, &plan, &crate::pairing_plan::Guards::new())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// Pairs `still` the way the `photos.pair` job does.
    async fn pair_again(db: &Db, home: stube_sdk::HouseholdId, still: Uuid, clip: Uuid) {
        let mut tx = begin(db, home).await;
        let outcome = crate::pairing_apply::reconcile(&mut tx, &engine(), &[still])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(outcome.set, [(still, clip)]);
    }

    #[tokio::test]
    async fn still_only_viewer_bucket_etag_is_unchanged_by_pairing_and_clearing() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, false).await;
        let paired = july_bucket_etag(db.db(), &friend).await;

        clear_pairing(db.db(), home, pair.clip).await;
        let cleared = july_bucket_etag(db.db(), &friend).await;
        pair_again(db.db(), home, pair.still, pair.clip).await;
        let repaired = july_bucket_etag(db.db(), &friend).await;

        assert_eq!(cleared, paired, "clearing");
        assert_eq!(repaired, paired, "pairing");
    }

    #[tokio::test]
    async fn still_only_viewer_bucket_etag_ignores_invisible_clip_changes() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, false).await;
        let before = july_bucket_etag(db.db(), &friend).await;

        for sql in [
            "UPDATE m_photos.assets SET revision = revision + 1 WHERE id = $1",
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
            "UPDATE m_photos.assets SET trashed_at = NULL WHERE id = $1",
            "UPDATE m_photos.assets SET file_etag = NULL WHERE id = $1",
            "UPDATE m_photos.assets SET content_identifier = 'X' WHERE id = $1",
        ] {
            execute(db.db(), home, sql, pair.clip).await;
            assert_eq!(july_bucket_etag(db.db(), &friend).await, before, "{sql}");
        }
    }

    #[tokio::test]
    async fn clip_only_viewer_sees_no_revision_or_etag_change_on_pair_and_clear() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, false, true).await;
        let snapshot = || async {
            let (_, detail) = asset_detail(db.db(), &friend, pair.clip).await;
            (
                detail["revision"].clone(),
                july_bucket_etag(db.db(), &friend).await,
            )
        };
        let paired = snapshot().await;

        clear_pairing(db.db(), home, pair.clip).await;
        let cleared = snapshot().await;
        pair_again(db.db(), home, pair.still, pair.clip).await;
        let repaired = snapshot().await;

        assert_eq!(cleared, paired, "clearing");
        assert_eq!(repaired, paired, "pairing");
    }

    #[tokio::test]
    async fn both_viewer_bucket_etag_changes_on_pair_and_clear() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
        let paired = july_bucket_etag(db.db(), &friend).await;

        clear_pairing(db.db(), home, pair.clip).await;
        let cleared = july_bucket_etag(db.db(), &friend).await;
        pair_again(db.db(), home, pair.still, pair.clip).await;
        let repaired = july_bucket_etag(db.db(), &friend).await;

        assert_ne!(cleared, paired, "clearing");
        assert_ne!(repaired, cleared, "pairing");
    }

    #[tokio::test]
    async fn both_viewer_bucket_etag_changes_when_identify_backfills_the_clip_etag_or_identifier() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
        let mut previous = july_bucket_etag(db.db(), &friend).await;

        for (why, sql, id) in [
            (
                "clip etag lost",
                "UPDATE m_photos.assets SET file_etag = NULL WHERE id = $1",
                pair.clip,
            ),
            (
                "clip etag backfilled",
                "UPDATE m_photos.assets SET file_etag = '\"clip\"' WHERE id = $1",
                pair.clip,
            ),
            (
                "clip identifier stored",
                "UPDATE m_photos.assets SET content_identifier = 'X' WHERE id = $1",
                pair.clip,
            ),
            (
                "still identifier stored",
                "UPDATE m_photos.assets SET content_identifier = 'X' WHERE id = $1",
                pair.still,
            ),
        ] {
            execute(db.db(), home, sql, id).await;
            let etag = july_bucket_etag(db.db(), &friend).await;
            assert_ne!(etag, previous, "{why}");
            previous = etag;
        }
    }

    const MOVED_CLIP: [(&str, &str); 4] = [
        (
            "other folder",
            "UPDATE m_photos.assets SET folder_path = 'Elsewhere' WHERE id = $1",
        ),
        (
            "other space",
            "UPDATE m_photos.assets SET space_id = '00000000-0000-0000-0000-00000000000b' WHERE id = $1",
        ),
        (
            "no etag",
            "UPDATE m_photos.assets SET file_etag = NULL WHERE id = $1",
        ),
        (
            "pending",
            "UPDATE m_photos.assets SET state = 'pending' WHERE id = $1",
        ),
    ];

    #[tokio::test]
    async fn timeline_lists_and_counts_a_clip_moved_to_another_folder() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
        execute(db.db(), home, MOVED_CLIP[0].1, pair.clip).await;

        for who in [&friend, &owner] {
            let (ids, count) = listing(db.db(), who, "").await;
            assert!(ids.contains(&pair.clip.to_string()), "{ids:?}");
            assert!(ids.contains(&pair.still.to_string()), "{ids:?}");
            assert_eq!(count, 2);
        }
    }

    #[tokio::test]
    async fn timeline_lists_a_clip_moved_to_another_space() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
        execute(db.db(), home, MOVED_CLIP[1].1, pair.clip).await;

        let (ids, count) = listing(db.db(), &friend, "").await;

        assert!(ids.contains(&pair.clip.to_string()), "{ids:?}");
        assert_eq!(count, u64::try_from(ids.len()).unwrap());
    }

    #[tokio::test]
    async fn etag_less_or_unready_paired_clip_is_listed() {
        for (why, sql) in &MOVED_CLIP[2..] {
            let (db, home, owner, friend) = clip_visibility_setup().await;
            let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
            execute(db.db(), home, sql, pair.clip).await;

            let (ids, _) = listing(db.db(), &friend, "").await;

            assert!(ids.contains(&pair.clip.to_string()), "{why}: {ids:?}");
        }
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
        execute(
            db.db(),
            home,
            "UPDATE m_photos.assets SET state = 'pending' WHERE id = $1",
            pair.still,
        )
        .await;
        let (ids, _) = listing(db.db(), &friend, "").await;
        assert!(
            ids.contains(&pair.clip.to_string()),
            "pending still: {ids:?}"
        );
    }

    #[tokio::test]
    async fn asset_detail_and_original_serve_a_clip_whose_pair_no_longer_holds() {
        for (why, sql) in &MOVED_CLIP[..3] {
            let (db, home, owner, friend) = clip_visibility_setup().await;
            let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;
            execute(db.db(), home, sql, pair.clip).await;
            serve_as(pair.clip_file, "video/quicktime");

            let (status, body) = asset_detail(db.db(), &friend, pair.clip).await;
            let original =
                original(&gateway_app(db.db(), friend.clone()), pair.clip, "", None).await;

            assert_eq!(status, http::StatusCode::OK, "{why}: detail {body}");
            // The original read itself refuses a file without a stored etag.
            if *why != "no etag" {
                assert_eq!(original.0, http::StatusCode::OK, "{why}: original");
            }
        }
    }

    #[tokio::test]
    async fn valid_pair_still_withholds_clip_from_viewer_of_still() {
        let (db, home, owner, friend) = clip_visibility_setup().await;
        let pair = shared_pair(db.db(), home, &owner, &friend, true, true).await;

        let (ids, count) = listing(db.db(), &friend, "").await;
        let (status, _) = asset_detail(db.db(), &friend, pair.clip).await;

        assert_eq!((ids, count), ([pair.still.to_string()].to_vec(), 1));
        assert_eq!(status, http::StatusCode::NOT_FOUND);
    }

    /// Puts `asset` of `owner` into a new album shared with `friend`.
    async fn share_through_album(
        db: &Db,
        home: stube_sdk::HouseholdId,
        owner: &Principal,
        friend: &Principal,
        asset: Uuid,
    ) {
        let mut tx = begin(db, home).await;
        let album = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_photos.albums (household_id, id, owner_account, title) \
             VALUES (core.current_household(), $1, $2, 'Trip')",
        )
        .bind(album)
        .bind(owner.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        crate::albums::tests::item(&mut tx, album, asset, owner).await;
        crate::albums::tests::share_album(&mut tx, owner, album, friend, &[asset]).await;
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn album_only_download_carries_no_file_name() {
        let db = migrated().await;
        let home = household(db.db(), "Original album").await;
        let owner = member(db.db(), home, "member").await;
        let bob = member(db.db(), home, "member").await;
        let (id, _) = original_photo(db.db(), home, &owner).await;
        share_through_album(db.db(), home, &owner, &bob, id).await;
        let app = gateway_app(db.db(), bob);

        let (status, headers, body) = original(&app, id, "", None).await;

        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(&body[..], CLIP_BYTES);
        assert_eq!(
            headers[http::header::CONTENT_DISPOSITION],
            "inline; filename=\"2026-07-12_100000.jpg\"; filename*=UTF-8''2026-07-12_100000.jpg"
        );
        assert!(
            headers
                .values()
                .all(|value| !value.to_str().unwrap_or_default().contains("100%"))
        );
        let (status, _, body) =
            fetch(&app, &format!("/api/photos/v1/assets/{id}"), None, None).await;
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body["file_name"], "2026-07-12_100000.jpg");
        assert_eq!(body["file_path"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn album_only_thumbnail_is_not_immutable() {
        let db = migrated().await;
        let home = household(db.db(), "Album thumbnail").await;
        let owner = member(db.db(), home, "member").await;
        let bob = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let id = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        let hash = blake3::hash(b"usable preview bytes").to_hex().to_string();
        sqlx::query(
            "INSERT INTO m_photos.derivatives (household_id, asset_id, variant, format, \
             blob_hash, width, height, bytes) VALUES (core.current_household(), $1, \
             'thumb', 'webp', $2, 256, 192, 20)",
        )
        .bind(id)
        .bind(&hash)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        share_through_album(db.db(), home, &owner, &bob, id).await;
        let app = gateway_app(db.db(), bob);
        let path = format!(
            "/api/photos/v1/assets/{id}/thumbnail/thumb?v={}",
            &hash[..12]
        );

        for if_none_match in [None, Some(format!("\"{hash}\""))] {
            let (status, headers, _) =
                get_raw_with_auth(&app, &path, if_none_match.as_deref(), Some("timeline-test"))
                    .await;

            assert!(status.is_success() || status == http::StatusCode::NOT_MODIFIED);
            assert_eq!(headers[http::header::CACHE_CONTROL], "private, no-cache");
        }
    }
}

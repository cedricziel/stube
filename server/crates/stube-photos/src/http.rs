//! REST routes for the Photos timeline.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use stube_sdk::ModuleCtx;
use stube_sdk::conditional::{ETag, IfNoneMatch, IfNoneMatchFailed};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::{
    Components, Content, ObjectBuilder, Ref, RefOr, Required, Response as ApiResponse, Schema,
    SchemaFormat, Type,
};
use stube_sdk::principal::{Principal, PrincipalKind};
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use stube_sdk::route::{RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::TxScope;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::config::PhotosConfig;
use crate::timeline::{self, AssetKind, BucketList, TimelineView};

#[derive(Debug, Default, Deserialize)]
struct TimelineQuery {
    view: Option<String>,
    kind: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct ThumbnailQuery {
    v: Option<String>,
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
struct PhotosTimelineBucketItem {
    id: String,
    taken_local: String,
    w: Option<i32>,
    h: Option<i32>,
    kind: String,
    duration_ms: Option<i32>,
    favourite: bool,
    thumbhash: Option<String>,
    thumb_v: String,
}

#[derive(sqlx::FromRow)]
struct PhotosTimelineBucketItemRow {
    id: Uuid,
    taken_local: time::PrimitiveDateTime,
    width: Option<i32>,
    height: Option<i32>,
    kind: String,
    duration_ms: Option<i32>,
    favourite: bool,
    thumbhash: Option<Vec<u8>>,
    thumb_v: String,
}

/// The REST routes of `/api/photos/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let meta = RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read);
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/timeline/buckets",
            get(bucket_list_route),
            list_operation(),
        )
        .with_components(list_components())
        .with_meta(meta.clone()),
        RouteSpec::new(
            1,
            Method::GET,
            "/timeline/buckets/{key}",
            get(bucket_contents_route),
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
    ]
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

fn thumbnail_response() -> ApiResponse {
    let binary = || -> RefOr<Schema> {
        Schema::Object(
            ObjectBuilder::new()
                .schema_type(Type::String)
                .format(Some(SchemaFormat::Custom("binary".to_owned())))
                .build(),
        )
        .into()
    };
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
    let immutable = query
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
        .read(
            &scope,
            &owner,
            &selected.hash,
            stube_sdk::blobs::ByteRange::Full,
        )
        .await
        .map_err(|_| derivative_unavailable())?;
    let media_type = media_type(&selected.format);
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
    Ok(response)
}

struct SelectedDerivative {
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
    let object = stube_sdk::authz::ObjectRef::new("photos/asset", asset_id);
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
        return Err(derivative_unavailable());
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
        return Err(derivative_unavailable());
    };
    let selected = SelectedDerivative {
        format: row.0.clone(),
        hash: row.1.parse().map_err(|error| Problem::internal(&error))?,
    };
    tx.commit().await?;
    Ok(selected)
}

fn check_hidden_access(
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

fn list_operation() -> stube_sdk::openapi::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("listTimelineBuckets"))
        .tag("photos")
        .parameter(query_parameter(
            "view",
            "timeline, favourites, archive or hidden",
        ))
        .parameter(query_parameter("kind", "photo or video"))
        .response(
            "200",
            json_response("Month buckets", "PhotosTimelineBucketList"),
        )
        .response("304", ApiResponse::new("The bucket list has not changed"))
        .response("400", ApiResponse::new("The view or kind is invalid"))
        .response("401", ApiResponse::new("Recent authentication is required"))
        .response(
            "403",
            ApiResponse::new("The principal cannot read a timeline"),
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
            ApiResponse::new("The month, view or kind is invalid"),
        )
        .response("401", ApiResponse::new("Recent authentication is required"))
        .response(
            "403",
            ApiResponse::new("The principal cannot read a timeline"),
        )
        .response(
            "503",
            ApiResponse::new("The visible library exceeds the configured limit"),
        )
        .build()
}

fn query_parameter(name: &str, description: &str) -> Parameter {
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

fn string_schema() -> RefOr<Schema> {
    Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into()
}

fn json_response(description: &str, name: &str) -> ApiResponse {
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
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Query(query): Query<TimelineQuery>,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    let config = config(&ctx)?;
    let (view, kind) = select_view(&principal, &query, &config)?;
    let scope = TxScope::from_principal(&principal)?;
    let authz = ctx.authz()?;
    let mut tx = ctx.begin(&scope).await?;
    let list = timeline::bucket_list(
        &mut tx,
        authz,
        &principal,
        view,
        kind,
        config.max_library_set,
    )
    .await?;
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
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(key): Path<String>,
    Query(query): Query<TimelineQuery>,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    validate_month(&key)?;
    let config = config(&ctx)?;
    let (view, kind) = select_view(&principal, &query, &config)?;
    let scope = TxScope::from_principal(&principal)?;
    let authz = ctx.authz()?;
    let mut tx = ctx.begin(&scope).await?;
    let (list, ids) = timeline::bucket_list_with_ids(
        &mut tx,
        authz,
        &principal,
        view,
        kind,
        config.max_library_set,
    )
    .await?;
    let bucket = list.buckets.iter().find(|bucket| bucket.key == key);
    let response = if let Some(bucket) = bucket {
        let tag =
            ETag::new(bucket.etag.clone()).ok_or_else(|| Problem::core(CoreProblem::Internal))?;
        match if_none_match.check(&tag) {
            Err(IfNoneMatchFailed::NotModified(not_modified)) => not_modified.into_response(),
            Err(failure @ IfNoneMatchFailed::PreconditionFailed(_)) => failure.into_response(),
            Ok(()) => {
                let items = bucket_items(&mut tx, &principal, &ids, &key, view, kind).await?;
                (tag, Json(PhotosTimelineBucketContents { items })).into_response()
            }
        }
    } else {
        Json(PhotosTimelineBucketContents { items: Vec::new() }).into_response()
    };
    tx.commit().await?;
    Ok(response)
}

fn config(ctx: &ModuleCtx) -> Result<PhotosConfig, Problem> {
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
    let view = match query.view.as_deref().unwrap_or("timeline") {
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

async fn bucket_items(
    tx: &mut stube_sdk::scope::HouseholdTx,
    principal: &Principal,
    ids: &[Uuid],
    key: &str,
    view: TimelineView,
    kind: Option<AssetKind>,
) -> Result<Vec<PhotosTimelineBucketItem>, Problem> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let account_id = principal.account_id().map(|id| id.uuid());
    let kind_name = kind.map(|kind| match kind {
        AssetKind::Photo => "photo",
        AssetKind::Video => "video",
    });
    let view_name = match view {
        TimelineView::Timeline => "timeline",
        TimelineView::Favourites => "favourites",
        TimelineView::Archive => "archive",
        TimelineView::Hidden => "hidden",
    };
    let rows = sqlx::query_as::<_, PhotosTimelineBucketItemRow>(
        "SELECT a.id, a.taken_local, \
           CASE WHEN a.orientation BETWEEN 5 AND 8 THEN a.height ELSE a.width END AS width, \
           CASE WHEN a.orientation BETWEEN 5 AND 8 THEN a.width ELSE a.height END AS height, \
           a.kind, a.duration_ms, COALESCE(s.favourite, false) AS favourite, a.thumbhash, \
            COALESCE((SELECT LEFT(d.blob_hash, 12) FROM m_photos.derivatives d \
                     WHERE d.household_id = a.household_id AND d.asset_id = a.id \
                       AND d.variant = 'thumb' ORDER BY d.format LIMIT 1), a.revision::text) AS thumb_v \
         FROM unnest($1::uuid[]) AS visible(id) \
         JOIN m_photos.assets a ON a.id = visible.id \
         LEFT JOIN m_photos.asset_account_state s \
           ON s.household_id = a.household_id AND s.asset_id = a.id AND s.account_id = $2 \
         WHERE a.trashed_at IS NULL AND a.motion_of IS NULL \
           AND to_char(a.taken_local, 'YYYY-MM') = $3 \
           AND ($4::text IS NULL OR a.kind = $4) \
           AND CASE $5::text \
             WHEN 'timeline' THEN NOT COALESCE(s.hidden, false) AND NOT COALESCE(s.archived, false) \
             WHEN 'favourites' THEN COALESCE(s.favourite, false) AND NOT COALESCE(s.hidden, false) \
             WHEN 'archive' THEN COALESCE(s.archived, false) AND NOT COALESCE(s.hidden, false) \
             WHEN 'hidden' THEN COALESCE(s.hidden, false) \
             ELSE false END \
         ORDER BY a.taken_local DESC, a.id DESC",
    )
    .bind(ids)
    .bind(account_id)
    .bind(key)
    .bind(kind_name)
    .bind(view_name)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    rows.into_iter()
        .map(|row| {
            let global_id = stube_sdk::ids::GlobalId::from_parts("photos", "asset", row.id)
                .map_err(|error| Problem::internal(&error))?;
            Ok(PhotosTimelineBucketItem {
                id: global_id.to_string(),
                taken_local: row.taken_local.to_string(),
                w: row.width,
                h: row.height,
                kind: row.kind,
                duration_ms: row.duration_ms,
                favourite: row.favourite,
                thumbhash: row
                    .thumbhash
                    .map(|hash| base64::engine::general_purpose::STANDARD.encode(hash)),
                thumb_v: row.thumb_v,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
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
    use stube_sdk::content::{Content, ContentRead};
    use stube_sdk::contributions::{
        AllContributions, ContributionError, ContributionValidator, collect,
    };
    use stube_sdk::ctx::{ModuleCtx, ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::idempotency::{IdemBegin, IdemKey, IdemTicket, Idempotency, StoredResponse};
    use stube_sdk::principal::{AppPasswordVerifier, TokenVerifier};
    use stube_sdk::principal::{Jti, PrincipalKind, Scopes};
    use stube_sdk::problem::{CoreProblem, Problem};
    use stube_sdk::scope::HouseholdTx;
    use stube_sdk::{
        BoxFuture, Capability, Manifest, Module, ModulesConfig, Principal, Registry, Validators,
    };
    use tower::ServiceExt as _;
    use uuid::Uuid;

    use crate::test_support::{begin, engine, household, member, migrated};

    fn account(principal: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", principal.account_id().unwrap().uuid())
    }

    async fn asset(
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
        .content(Arc::new(NoContent))
        .sealer(Arc::new(stube_testkit::fakes::NoSealer))
        .household_modules(Arc::new(stube_testkit::fakes::AllModulesOn))
        .cursors(Arc::new(stube_testkit::fakes::NoCursors))
        .build()
        .unwrap()
    }

    struct TestBlobs;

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

    struct NoContent;

    impl Content for NoContent {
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
            _: &'a stube_sdk::scope::TxScope,
            _: &'a stube_sdk::GlobalId,
            _: &'a stube_sdk::GlobalId,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
        }
    }

    fn app(db: &Db, principal: Principal) -> Router {
        let ctx = context(db);
        let app = super::routes()
            .into_iter()
            .fold(Router::new(), |app, route| {
                app.route(route.path, route.handler)
            });
        app.layer(Extension(principal)).with_state(ctx)
    }

    #[test]
    fn thumbnail_route_is_registered() {
        assert!(super::routes().iter().any(|route| {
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

    struct AuthzTypes;

    impl ContributionValidator for AuthzTypes {
        fn validate(&self, _: &AllContributions) -> Result<(), Vec<ContributionError>> {
            Ok(())
        }
    }

    struct WebBundles;

    impl ContributionValidator for WebBundles {
        fn validate(&self, _: &AllContributions) -> Result<(), Vec<ContributionError>> {
            Ok(())
        }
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

    fn gateway_app(db: &Db, principal: Principal) -> Router {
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
            .register::<stube_sdk::authz::AuthzTypeDef>(Box::new(AuthzTypes))
            .unwrap();
        validators
            .register::<stube_sdk::web::WebBundle>(Box::new(WebBundles))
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
        let idempotency: Arc<dyn Idempotency> = Arc::new(NoIdempotency);
        stube_gateway::with_error_rendering(table.router(
            &|_| context(db),
            &verifiers,
            &binding,
            &limits,
            &idempotency,
        ))
    }

    async fn get(
        app: &Router,
        uri: &str,
        if_none_match: Option<&str>,
    ) -> (http::StatusCode, http::HeaderMap, serde_json::Value) {
        get_with_auth(app, uri, if_none_match, None).await
    }

    async fn get_with_auth(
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
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), viewer);

        let (status, _, body) = get_with_auth(
            &app,
            &format!("/api/photos/v1/assets/{id}/thumbnail/thumb"),
            None,
            Some("timeline-test"),
        )
        .await;

        assert_eq!(status, http::StatusCode::NOT_FOUND);
        assert_eq!(body["type"], "urn:stube:problem:not-found");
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

        let (status, _, body) = get_with_auth(
            &app,
            &format!("/api/photos/v1/assets/{id}/thumbnail/thumb"),
            None,
            Some("timeline-test"),
        )
        .await;

        assert_eq!(status, http::StatusCode::NOT_FOUND);
        assert_eq!(body["type"], "urn:stube:problem:derivative-unavailable");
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

    fn assert_problem(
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

    #[test]
    fn photos_route_shapes_match_the_client_contract() {
        let routes = super::routes();
        let paths: Vec<_> = routes.iter().map(|route| route.path).collect();

        assert_eq!(
            paths,
            [
                "/timeline/buckets",
                "/timeline/buckets/{key}",
                "/assets/{id}/thumbnail/{variant}"
            ]
        );
    }
}

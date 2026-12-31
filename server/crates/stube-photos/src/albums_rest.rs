//! `POST /albums`, `GET /albums`, `GET /albums/{id}`, `PATCH /albums/{id}`,
//! `DELETE /albums/{id}`, `POST /albums/{id}/assets`, `POST /albums/{id}/assets/remove` and `GET /albums/{id}/assets`
//! (photo-albums, owner-only phase):
//! the routes over the album services, which the MCP tools `photos_create_album`,
//! `photos_list_albums`, `photos_get_album`, `photos_update_album`,
//! `photos_list_album_assets`, `photos_add_to_album` and `photos_remove_from_album` share. The delete has no tool yet:
//! an agent must be asked to confirm it, which waits on mcp-host 9.1 and 9.2.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use serde::Deserialize;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::header::Header;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{
    Components, Content, Ref, RefOr, Required, response::Response as ApiResponse,
};
use stube_sdk::problem::{FieldError, Problem};
use stube_sdk::route::{RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::TxScope;
use stube_sdk::{ETag, IdempotencyCompletion, IfMatch, ModuleCtx, Page, PageRequest};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::album_delete;
use crate::album_edit::{self, PhotosUpdateAlbum};
use crate::album_items::{
    self, PhotosAddAssets, PhotosAddedAssets, PhotosRemoveAssets, PhotosRemoveSkipReason,
    PhotosRemoveSkipped, PhotosRemovedAssets, PhotosSkipReason, PhotosSkippedAsset,
};
use crate::album_listing::{self, AlbumAssets};
use crate::albums::{self, Album, AlbumsQuery, NewAlbum, PhotosAlbumAudience, PhotosAlbumSummary};
use crate::http::{
    PhotosTimelineBucketItem, json_response, problem_response, query_parameter, string_schema,
};
use crate::left_behind::{self, PhotosLeftBehindAlbum};

/// The album routes of `/api/photos/v1`.
#[must_use]
pub(crate) fn routes() -> Vec<RouteSpec> {
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            "/albums",
            post(create_route),
            create_operation(),
        )
        .with_components(components())
        .with_meta(RouteMeta::rest(&Method::POST).with_scope(ScopeLevel::Write)),
        RouteSpec::new(1, Method::GET, "/albums", get(list_route), list_operation())
            .with_components(components())
            .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read)),
        RouteSpec::new(
            1,
            Method::GET,
            "/albums/left-behind",
            get(list_left_behind_route),
            list_left_behind_operation(),
        )
        .with_components(components())
        .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read)),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/albums/left-behind/{id}",
            delete(delete_left_behind_route),
            delete_left_behind_operation(),
        )
        .with_components(components())
        .with_meta(RouteMeta::rest(&Method::DELETE).with_scope(ScopeLevel::Write)),
        RouteSpec::new(
            1,
            Method::GET,
            "/albums/{id}",
            get(get_route),
            get_operation(),
        )
        .with_components(components())
        .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read)),
        RouteSpec::new(
            1,
            Method::PATCH,
            "/albums/{id}",
            patch(update_route),
            update_operation(),
        )
        .with_components(components())
        .with_meta(RouteMeta::rest(&Method::PATCH).with_scope(ScopeLevel::Write)),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/albums/{id}",
            delete(delete_route),
            delete_operation(),
        )
        .with_components(components())
        .with_meta(RouteMeta::rest(&Method::DELETE).with_scope(ScopeLevel::Write)),
        RouteSpec::new(
            1,
            Method::POST,
            "/albums/{id}/assets",
            post(add_route),
            add_operation(),
        )
        .with_components(components())
        .with_meta(RouteMeta::rest(&Method::POST).with_scope(ScopeLevel::Write)),
        RouteSpec::new(
            1,
            Method::GET,
            "/albums/{id}/assets",
            get(list_assets_route),
            list_assets_operation(),
        )
        .with_components(components())
        .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read)),
        RouteSpec::new(
            1,
            Method::POST,
            "/albums/{id}/assets/remove",
            post(remove_route),
            remove_operation(),
        )
        .with_components(components())
        .with_meta(RouteMeta::rest(&Method::POST).with_scope(ScopeLevel::Write)),
        // REST only: a person marks what they saw, an agent reading an album must not.
        RouteSpec::new(
            1,
            Method::POST,
            "/albums/{id}/seen",
            post(seen_route),
            seen_operation(),
        )
        .with_components(components())
        .with_meta(RouteMeta::rest(&Method::POST).with_scope(ScopeLevel::Write)),
    ]
}

/// The `OpenAPI` components of the album routes.
pub(crate) fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in [
        ("PhotosAlbum", Album::schema()),
        ("PhotosAlbumAudience", PhotosAlbumAudience::schema()),
        ("PhotosNewAlbum", NewAlbum::schema()),
        ("PhotosAlbumSeen", PhotosAlbumSeen::schema()),
        ("PhotosUpdateAlbum", PhotosUpdateAlbum::schema()),
        ("PhotosAlbumSummary", PhotosAlbumSummary::schema()),
        ("PhotosAlbumPage", PhotosAlbumPage::schema()),
        ("PhotosLeftBehindAlbum", PhotosLeftBehindAlbum::schema()),
        ("PhotosLeftBehindPage", PhotosLeftBehindPage::schema()),
        ("PhotosAlbumAssetPage", PhotosAlbumAssetPage::schema()),
        ("PhotosAlbumTotals", PhotosAlbumTotals::schema()),
        (
            "PhotosTimelineBucketItem",
            PhotosTimelineBucketItem::schema(),
        ),
        ("PhotosAddAssets", PhotosAddAssets::schema()),
        ("PhotosAddedAssets", PhotosAddedAssets::schema()),
        ("PhotosSkippedAsset", PhotosSkippedAsset::schema()),
        ("PhotosSkipReason", PhotosSkipReason::schema()),
        ("PhotosRemoveAssets", PhotosRemoveAssets::schema()),
        ("PhotosRemovedAssets", PhotosRemovedAssets::schema()),
        ("PhotosRemoveSkipped", PhotosRemoveSkipped::schema()),
        ("PhotosRemoveSkipReason", PhotosRemoveSkipReason::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

/// What `POST /albums/{id}/seen` takes.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PhotosAlbumSeen {
    /// The `read_at` of the album read whose photos were shown.
    #[serde(with = "stube_sdk::time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    through: OffsetDateTime,
}

fn seen_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some("The local Photos album UUID".to_owned());
    id.schema = Some(string_schema());
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name("PhotosAlbumSeen")))).into(),
    );
    OperationBuilder::new()
        .operation_id(Some("markAlbumSeen"))
        .tag("photos")
        .description(Some(
            "Records that the caller saw the album's photos as of `through`, which ends its \
             `never_opened` and `new_count` up to then. It never moves back or past now, and \
             only the caller is told. There is no MCP tool: an agent reading an album is not \
             the person looking at it.",
        ))
        .parameter(id)
        .request_body(Some(body))
        .response("204", ApiResponse::new("Recorded"))
        .response("400", problem_response("`validation`: no valid `through`"))
        .response(
            "404",
            problem_response("`not-found`: there is no such album for the caller"),
        )
        .build()
}

/// `POST /albums/{id}/seen`.
async fn seen_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<StatusCode, Problem> {
    let seen: PhotosAlbumSeen = serde_json::from_slice(&body)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    let scope = TxScope::from_principal(&principal)?;
    crate::album_visits::mark_seen_in_own_tx(&ctx, &scope, &principal, id, seen.through).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn create_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name("PhotosNewAlbum")))).into(),
    );
    OperationBuilder::new()
        .operation_id(Some("createAlbum"))
        .tag("photos")
        .request_body(Some(body))
        .response("201", created_response())
        .response(
            "400",
            problem_response(
                "`validation`: a blank or longer than 200 character title, a description over \
                 2000 characters or an unknown field",
            ),
        )
        .response(
            "403",
            problem_response(
                "`forbidden`: guests, share links and principals without a membership cannot \
                 create albums",
            ),
        )
        .build()
}

/// The `201` of a new album: its body and the `Location` of its path.
fn created_response() -> ApiResponse {
    let mut location = Header::new(string_schema());
    location.description = Some("The album's path, `/api/photos/v1/albums/{id}`".to_owned());
    let mut response = json_response(
        "The new album, private to the caller; `Location` names it",
        "PhotosAlbum",
    );
    response
        .headers
        .insert("Location".to_owned(), location.into());
    with_etag(response)
}

/// `response` with the `ETag` header an album carries: its revision, quoted.
pub(crate) fn with_etag(mut response: ApiResponse) -> ApiResponse {
    let mut etag = Header::new(string_schema());
    etag.description = Some("The revision, `\"<revision>\"`, for `If-Match`".to_owned());
    response.headers.insert("ETag".to_owned(), etag.into());
    response
}

/// One page of the caller's albums.
#[derive(Debug, serde::Serialize, ToSchema)]
pub(crate) struct PhotosAlbumPage {
    /// The albums, newest change first.
    items: Vec<PhotosAlbumSummary>,
    /// The cursor of the next page; `null` on the last page.
    next_cursor: Option<String>,
}

impl From<Page<PhotosAlbumSummary>> for PhotosAlbumPage {
    fn from(page: Page<PhotosAlbumSummary>) -> Self {
        Self {
            items: page.items,
            next_cursor: page.next_cursor,
        }
    }
}

/// One page of the shared albums whose owner left.
#[derive(Debug, serde::Serialize, ToSchema)]
pub(crate) struct PhotosLeftBehindPage {
    /// The albums, longest left first.
    items: Vec<PhotosLeftBehindAlbum>,
    /// The cursor of the next page; `null` on the last page.
    next_cursor: Option<String>,
}

fn list_left_behind_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut limit = query_parameter("limit", "The page size, 1 to 200 (default 50)");
    limit.schema =
        Some(Schema::Object(ObjectBuilder::new().schema_type(Type::Integer).build()).into());
    OperationBuilder::new()
        .operation_id(Some("listLeftBehindAlbums"))
        .tag("photos")
        .description(Some(
            "For household owners: the shared albums whose owner left the household, with the \
             title, who left and how many people see each, and nothing of what they show. A page \
             may hold fewer than `limit` albums and still have a next one.",
        ))
        .parameter(query_parameter(
            "cursor",
            "`next_cursor` of the previous page",
        ))
        .parameter(limit)
        .response(
            "200",
            json_response("The left-behind albums", "PhotosLeftBehindPage"),
        )
        .response(
            "403",
            problem_response("`forbidden`: the caller is not an owner of the household"),
        )
        .build()
}

fn delete_left_behind_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some("The local Photos album UUID".to_owned());
    id.schema = Some(string_schema());
    OperationBuilder::new()
        .operation_id(Some("deleteLeftBehindAlbum"))
        .tag("photos")
        .description(Some(
            "Ends a left-behind album for everyone, as a household owner. No photo or file is \
             deleted. Retried with the same `Idempotency-Key` it replays.",
        ))
        .parameter(id)
        .response("204", ApiResponse::new("The album is deleted"))
        .response(
            "403",
            problem_response("`forbidden`: someone who sees the album but owns no household"),
        )
        .response(
            "404",
            problem_response("`not-found`: there is no such left-behind album for the caller"),
        )
        .build()
}

async fn list_left_behind_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Query(page): Query<PageRequest>,
) -> Result<Json<PhotosLeftBehindPage>, Problem> {
    let scope = TxScope::from_principal(&principal)?;
    left_behind::list_left_behind(&ctx, &scope, &principal, &page)
        .await
        .map(|page| {
            Json(PhotosLeftBehindPage {
                items: page.items,
                next_cursor: page.next_cursor,
            })
        })
}

async fn delete_left_behind_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    let scope = TxScope::from_principal(&principal)?;
    let completion = completion.map(|Extension(completion)| completion);
    left_behind::delete_left_behind(&ctx, &scope, &principal, id, completion.as_ref())
        .await
        .map(|()| StatusCode::NO_CONTENT)
}

/// One page of the photos of an album.
#[derive(Debug, serde::Serialize, ToSchema)]
pub(crate) struct PhotosAlbumAssetPage {
    /// The photos, in the album's sort order.
    items: Vec<PhotosTimelineBucketItem>,
    /// The cursor of the next page; `null` on the last page.
    next_cursor: Option<String>,
    /// What all pages hold together; on the first page only.
    #[serde(skip_serializing_if = "Option::is_none")]
    totals: Option<PhotosAlbumTotals>,
}

/// What an album's list shows its caller, over all of its pages.
#[derive(Debug, serde::Serialize, ToSchema)]
pub(crate) struct PhotosAlbumTotals {
    /// The items that are not videos.
    pub(crate) photos: i64,
    pub(crate) videos: i64,
    /// The earliest and the latest `taken_local` of the items; absent in an empty list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) first_taken: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) last_taken: Option<String>,
    /// How many items are new to the caller, up to 100, counted as the album list counts.
    pub(crate) new: i64,
    /// Whether the caller never opened this album that is shared with them.
    pub(crate) never_opened: bool,
    /// The look the new items are counted from; send it back to mark from it again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) new_since: Option<String>,
}

impl From<AlbumAssets> for PhotosAlbumAssetPage {
    fn from(page: AlbumAssets) -> Self {
        Self {
            items: page.items,
            next_cursor: page.next_cursor,
            totals: page.totals,
        }
    }
}

fn list_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut limit = query_parameter("limit", "The page size, 1 to 200 (default 50)");
    limit.schema =
        Some(Schema::Object(ObjectBuilder::new().schema_type(Type::Integer).build()).into());
    OperationBuilder::new()
        .operation_id(Some("listAlbums"))
        .tag("photos")
        .description(Some(
            "Lists albums, newest change first. `filter` is `owned` (the default, the caller's \
             own), `shared` (albums others share with the caller) or `all`. In the caller's own \
             album `count` is the photos the caller holds that are not in the trash; in a shared \
             one it is the photos the caller may see. `cover` is the chosen cover while it is \
             one of those, otherwise the newest of them. A guest gets an empty page.",
        ))
        .parameter(query_parameter(
            "filter",
            "`owned` (default), `shared` or `all`",
        ))
        .parameter(query_parameter(
            "cursor",
            "The `next_cursor` of the previous page",
        ))
        .parameter(limit)
        .response(
            "200",
            json_response("A page of the caller's albums", "PhotosAlbumPage"),
        )
        .response(
            "400",
            problem_response(
                "`validation`: an unknown `filter`, or a `cursor` not issued for this query",
            ),
        )
        .response(
            "403",
            problem_response("`forbidden`: share links and principals without an account"),
        )
        .response(
            "503",
            problem_response(
                "`library-too-large`: the caller's library exceeds the configured limit",
            ),
        )
        .build()
}

fn get_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some("The local Photos album UUID".to_owned());
    id.schema = Some(string_schema());
    OperationBuilder::new()
        .operation_id(Some("getAlbum"))
        .tag("photos")
        .parameter(id)
        .response(
            "200",
            with_etag(json_response(
                "The album; its cover is a photo the caller may see",
                "PhotosAlbum",
            )),
        )
        .response(
            "400",
            problem_response("`validation`: the album id is not a UUID"),
        )
        .response(
            "404",
            problem_response(
                "`not-found`: the album is unknown, or neither the caller's nor shared with them",
            ),
        )
        .build()
}

fn list_assets_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some("The local Photos album UUID".to_owned());
    id.schema = Some(string_schema());
    let mut limit = query_parameter("limit", "The page size, 1 to 200 (default 50)");
    limit.schema =
        Some(Schema::Object(ObjectBuilder::new().schema_type(Type::Integer).build()).into());
    OperationBuilder::new()
        .operation_id(Some("listAlbumAssets"))
        .tag("photos")
        .description(Some(
            "Lists an album's photos in the album's `sort`. In the caller's own album these are \
             the photos they hold that are not in the trash and that they have not hidden; in one \
             shared with them, the photos they may see. A clip that belongs to a listed still is \
             not an entry of its own. In a shared album an item somebody else added since the \
             caller's last look has `new`, and the first page's `totals` counts them.",
        ))
        .parameter(id)
        .parameter(query_parameter(
            "cursor",
            "The `next_cursor` of the previous page",
        ))
        .parameter(limit)
        .parameter(query_parameter(
            "new_since",
            "A `totals.new_since` of an earlier read: the first page and those after it count \
             new items from it instead of from the last look. No time after now.",
        ))
        .response(
            "200",
            json_response("A page of the album's photos", "PhotosAlbumAssetPage"),
        )
        .response(
            "400",
            problem_response(
                "`validation`: the album id is not a UUID, a `cursor` not issued for this \
                 caller, album and sort, or a `new_since` that is no time up to now",
            ),
        )
        .response(
            "403",
            problem_response("`forbidden`: share links and principals without an account"),
        )
        .response(
            "404",
            problem_response(
                "`not-found`: the album is unknown, or neither the caller's nor shared with them",
            ),
        )
        .response(
            "503",
            problem_response(
                "`library-too-large`: the caller's library exceeds the configured limit",
            ),
        )
        .build()
}

fn update_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some("The local Photos album UUID".to_owned());
    id.schema = Some(string_schema());
    let mut if_match = Parameter::new("If-Match");
    if_match.parameter_in = ParameterIn::Header;
    if_match.required = Required::True;
    if_match.description = Some(
        "The album's `ETag` as the caller last read it, `\"<revision>\"`; `*` matches \
             any revision and skips the check, a weak tag (`W/\"<revision>\"`) never matches"
            .to_owned(),
    );
    if_match.schema = Some(string_schema());
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name("PhotosUpdateAlbum")))).into(),
    );
    OperationBuilder::new()
        .operation_id(Some("updateAlbum"))
        .tag("photos")
        .description(Some(
            "Changes the title, description, sort and cover of the caller's own album and \
             answers it with its new `ETag`. A field left out is kept; a request that changes \
             no value changes nothing and answers the album as it is. `cover` is a photo the \
             album shows the caller, or `null` to drop the chosen cover so the album shows its \
             newest photo again; any other photo is refused alike, with no reason. Changing \
             `sort` ends the paging cursors of the album's photos. Retried with the same \
             `Idempotency-Key` it replays.",
        ))
        .parameter(id)
        .parameter(if_match)
        .request_body(Some(body))
        .response(
            "200",
            with_etag(json_response("The album after the edit", "PhotosAlbum")),
        )
        .response(
            "400",
            problem_response(
                "`validation`: the album id is not a UUID, the body names no field, a title \
                 blank or over 200 characters, a description over 2000, an unknown sort, a cover \
                 that is not a photo the album shows the caller (`/cover`), or a field that \
                 cannot be edited, which the pointer names",
            ),
        )
        .response(
            "403",
            problem_response(
                "`forbidden`: a share link or a principal without an account; an album that is \
                 not the caller's is `404`, never `403`",
            ),
        )
        .response(
            "404",
            problem_response(
                "`not-found`: the album is unknown, or neither the caller's nor shared with them",
            ),
        )
        .response(
            "409",
            problem_response(
                "`conflict`: a request with the same `Idempotency-Key` is still running",
            ),
        )
        .response(
            "412",
            problem_response("`precondition-failed`: `If-Match` is not the album's current `ETag`"),
        )
        .response(
            "428",
            problem_response("`photos:precondition-required`: the request has no `If-Match`"),
        )
        .build()
}

fn add_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some("The local Photos album UUID".to_owned());
    id.schema = Some(string_schema());
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name("PhotosAddAssets")))).into(),
    );
    OperationBuilder::new()
        .operation_id(Some("addAlbumAssets"))
        .tag("photos")
        .description(Some(
            "Adds up to 500 of the caller's photos to the caller's own album and answers which \
             were added and which skipped. A skipped id is `not-found` (missing, in the trash, \
             or not viewable by the caller), `forbidden` (viewable but not in the caller's \
             library) or `already-present`; the reasons never say more than the caller may \
             know. An add that adds nothing changes nothing. Retried with the same \
             `Idempotency-Key` it replays.",
        ))
        .parameter(id)
        .request_body(Some(body))
        .response(
            "200",
            json_response("What was added and what was skipped", "PhotosAddedAssets"),
        )
        .response(
            "400",
            problem_response(
                "`validation`: the album id is not a UUID, `assets` is empty, over 500 ids or \
                 holds an id that is not `stube:photos:asset:<uuid>`, or the body has an \
                 unknown field",
            ),
        )
        .response(
            "403",
            problem_response(
                "`forbidden`: a share link or a principal without an account; an album that is not \
                 the caller's is `404`, never `403`",
            ),
        )
        .response(
            "404",
            problem_response(
                "`not-found`: the album is unknown, or neither the caller's nor shared with them",
            ),
        )
        .response(
            "409",
            problem_response(
                "`photos:album-limit`: the album would pass 50 000 items, and nothing was \
                 added; or `conflict`: a request with the same `Idempotency-Key` is still running",
            ),
        )
        .build()
}

fn remove_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some("The local Photos album UUID".to_owned());
    id.schema = Some(string_schema());
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name(
            "PhotosRemoveAssets",
        ))))
        .into(),
    );
    OperationBuilder::new()
        .operation_id(Some("removeAlbumAssets"))
        .tag("photos")
        .description(Some(
            "Takes up to 500 photos out of the caller's own album and answers which were \
             removed and which skipped. Only what the caller's own listing of the album shows \
             can be removed; every other id, whatever the reason (in the trash, no longer in \
             the library, hidden by the caller, a clip held back by its still, or not in the \
             album), is skipped as `not-found` and left as it is. Removing a still also removes \
             its paired clip from the album. Only the album's membership changes: no photo, \
             file or permission does. A removal that removes nothing changes nothing. Retried \
             with the same `Idempotency-Key` it replays.",
        ))
        .parameter(id)
        .request_body(Some(body))
        .response(
            "200",
            json_response(
                "What was removed and what was skipped",
                "PhotosRemovedAssets",
            ),
        )
        .response(
            "400",
            problem_response(
                "`validation`: the album id is not a UUID, `assets` is empty, over 500 ids or \
                 holds an id that is not `stube:photos:asset:<uuid>`, or the body has an \
                 unknown field",
            ),
        )
        .response(
            "403",
            problem_response(
                "`forbidden`: a share link or a principal without an account; an album that is not \
                 the caller's is `404`, never `403`",
            ),
        )
        .response(
            "404",
            problem_response(
                "`not-found`: the album is unknown, or neither the caller's nor shared with them",
            ),
        )
        .response(
            "409",
            problem_response(
                "`conflict`: a request with the same `Idempotency-Key` is still running",
            ),
        )
        .build()
}

fn delete_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some("The local Photos album UUID".to_owned());
    id.schema = Some(string_schema());
    OperationBuilder::new()
        .operation_id(Some("deleteAlbum"))
        .tag("photos")
        .description(Some(
            "Deletes the caller's own album for good, whatever its revision, and ends its share \
             links. The photos in it stay in the library and their files are untouched. Retried \
             with the same `Idempotency-Key` it replays; without one, a second delete is \
             `not-found`.",
        ))
        .parameter(id)
        .response("204", ApiResponse::new("The album is deleted"))
        .response(
            "400",
            problem_response("`validation`: the album id is not a UUID"),
        )
        .response(
            "403",
            problem_response(
                "`forbidden`: a share link or a principal without an account; an album that is not \
                 the caller's is `404`, never `403`",
            ),
        )
        .response(
            "404",
            problem_response(
                "`not-found`: the album is unknown, or neither the caller's nor shared with them",
            ),
        )
        .response(
            "409",
            problem_response(
                "`conflict`: a request with the same `Idempotency-Key` is still running",
            ),
        )
        .build()
}

/// `POST /albums`; the counterpart is `photos_create_album`.
async fn create_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let new = NewAlbum::parse(&body)?;
    let scope = TxScope::from_principal(&principal)?;
    let completion = completion.map(|Extension(completion)| completion);
    let album = albums::create_album(&ctx, &scope, &principal, new, completion.as_ref()).await?;
    let location = album.location();
    let etag = album.etag();
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        etag,
        Json(album),
    )
        .into_response())
}

/// `GET /albums`; the counterpart is `photos_list_albums`.
async fn list_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Query(query): Query<AlbumsQuery>,
) -> Result<Json<PhotosAlbumPage>, Problem> {
    let scope = TxScope::from_principal(&principal)?;
    albums::list_albums(&ctx, &scope, &principal, &query)
        .await
        .map(|page| Json(page.into()))
}

/// `GET /albums/{id}`; the counterpart is `photos_get_album`.
async fn get_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
) -> Result<(ETag, Json<Album>), Problem> {
    let scope = TxScope::from_principal(&principal)?;
    albums::get_album(&ctx, &scope, &principal, id)
        .await
        .map(|album| (album.etag(), Json(album)))
}

/// `PATCH /albums/{id}`; the counterpart is `photos_update_album`. The `If-Match` it needs is
/// judged after the caller is authorized, so a caller who may not see the album is told `404`
/// whatever it sent.
async fn update_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    if_match: IfMatch,
    body: Bytes,
) -> Result<(ETag, Json<Album>), Problem> {
    let patch = PhotosUpdateAlbum::parse(&body)?;
    let scope = TxScope::from_principal(&principal)?;
    let completion = completion.map(|Extension(completion)| completion);
    let precondition = |revision: i64| {
        if !headers.contains_key(header::IF_MATCH) {
            return Err(album_edit::precondition_required());
        }
        if_match.check(&ETag::strong(u64::try_from(revision).unwrap_or_default()))
    };
    album_edit::update_album(
        &ctx,
        &scope,
        &principal,
        id,
        precondition,
        patch,
        completion.as_ref(),
    )
    .await
    .map(|album| (album.etag(), Json(album)))
}

/// `DELETE /albums/{id}`; no tool until the host can ask an agent's user to confirm.
async fn delete_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    let scope = TxScope::from_principal(&principal)?;
    let completion = completion.map(|Extension(completion)| completion);
    album_delete::delete_album(&ctx, &scope, &principal, id, completion.as_ref())
        .await
        .map(|()| StatusCode::NO_CONTENT)
}

/// What `GET /albums/{id}/assets` takes beside the page.
#[derive(serde::Deserialize)]
struct AlbumMarks {
    new_since: Option<String>,
}

/// `GET /albums/{id}/assets`; the counterpart is `photos_list_album_assets`.
async fn list_assets_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    Query(page): Query<PageRequest>,
    Query(marks): Query<AlbumMarks>,
) -> Result<Json<PhotosAlbumAssetPage>, Problem> {
    let scope = TxScope::from_principal(&principal)?;
    let since = marks.new_since.as_deref();
    album_listing::list_album_assets(&ctx, &scope, &principal, id, &page, since)
        .await
        .map(|page| Json(page.into()))
}

/// `POST /albums/{id}/assets`; the counterpart is `photos_add_to_album`.
async fn add_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Json<PhotosAddedAssets>, Problem> {
    let request = PhotosAddAssets::parse(&body)?;
    let scope = TxScope::from_principal(&principal)?;
    let completion = completion.map(|Extension(completion)| completion);
    album_items::add_assets(&ctx, &scope, &principal, id, request, completion.as_ref())
        .await
        .map(Json)
}

/// `POST /albums/{id}/assets/remove`; the counterpart is `photos_remove_from_album`.
async fn remove_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Json<PhotosRemovedAssets>, Problem> {
    let request = PhotosRemoveAssets::parse(&body)?;
    let scope = TxScope::from_principal(&principal)?;
    let completion = completion.map(|Extension(completion)| completion);
    album_items::remove_assets(&ctx, &scope, &principal, id, request, completion.as_ref())
        .await
        .map(Json)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use axum::Router;
    use stube_sdk::principal::{Jti, PrincipalKind};
    use stube_sdk::{GlobalId, Principal};
    use tower::ServiceExt as _;
    use uuid::Uuid;

    use crate::albums::tests::harness;
    use crate::http::tests::{asset, gateway_app_in};
    use crate::test_support::{
        begin, household, member, migrated, wait_for_in_flight_key, wait_for_lock_waiter,
    };

    type Reply = (http::StatusCode, http::HeaderMap, serde_json::Value);

    async fn database() -> stube_db::testing::TestDb {
        let db = migrated().await;
        stube_db::migrate::migrate(db.db(), &[stube_gateway::migrations()])
            .await
            .unwrap();
        db
    }

    fn app(db: &stube_db::Db, principal: Principal) -> Router {
        app_with(db, principal, &pg_idempotency(db))
    }

    fn pg_idempotency(db: &stube_db::Db) -> Arc<dyn stube_sdk::Idempotency> {
        let sealer = Arc::new(stube_testkit::fakes::NoSealer);
        Arc::new(stube_gateway::PgIdempotency::new(db.clone(), sealer).unwrap())
    }

    fn app_with(
        db: &stube_db::Db,
        principal: Principal,
        idempotency: &Arc<dyn stube_sdk::Idempotency>,
    ) -> Router {
        let ctx = harness(db).ctx;
        gateway_app_in(db, principal, idempotency, &|_| ctx.clone())
    }

    /// The real store, except that it cannot store a response, in or after the transaction.
    struct CannotStore(Arc<dyn stube_sdk::Idempotency>);

    impl stube_sdk::Idempotency for CannotStore {
        fn begin<'a>(
            &'a self,
            key: stube_sdk::IdemKey<'a>,
        ) -> stube_sdk::BoxFuture<'a, Result<stube_sdk::IdemBegin, stube_sdk::Problem>> {
            self.0.begin(key)
        }

        fn complete<'a>(
            &'a self,
            _: stube_sdk::IdemTicket,
            _: &'a stube_sdk::StoredResponse,
        ) -> stube_sdk::BoxFuture<'a, Result<(), stube_sdk::Problem>> {
            Box::pin(async { Err(stube_sdk::Problem::core(stube_sdk::CoreProblem::Internal)) })
        }

        fn abandon(&self, ticket: stube_sdk::IdemTicket) -> stube_sdk::BoxFuture<'_, ()> {
            self.0.abandon(ticket)
        }
    }

    async fn send(
        app: &Router,
        method: http::Method,
        uri: &str,
        key: Option<&str>,
        body: &str,
    ) -> Reply {
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header(http::header::AUTHORIZATION, "Bearer timeline-test")
            .header(http::header::CONTENT_TYPE, "application/json");
        if let Some(key) = key {
            request = request.header("idempotency-key", format!("\"{key}\""));
        }
        let body = axum::body::Body::from(body.to_owned());
        let response = app
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (
            status,
            headers,
            serde_json::from_slice(&bytes).unwrap_or_default(),
        )
    }

    async fn post(app: &Router, body: serde_json::Value, key: Option<&str>) -> Reply {
        send(
            app,
            http::Method::POST,
            "/api/photos/v1/albums",
            key,
            &body.to_string(),
        )
        .await
    }

    async fn get(app: &Router, id: &str) -> Reply {
        send(
            app,
            http::Method::GET,
            &format!("/api/photos/v1/albums/{id}"),
            None,
            "",
        )
        .await
    }

    /// An album without the time of the read, which no two reads share.
    fn without_read_time(album: &serde_json::Value) -> serde_json::Value {
        let mut album = album.clone();
        assert!(album.as_object_mut().unwrap().remove("read_at").is_some());
        album
    }

    /// The module-local UUID of the album a reply names.
    fn local(album: &serde_json::Value) -> Uuid {
        album["id"]
            .as_str()
            .unwrap()
            .parse::<GlobalId>()
            .unwrap()
            .uuid()
    }

    /// A `403 forbidden` answer to creating an album as `principal`.
    async fn create_is_forbidden(db: &stube_db::Db, principal: Principal) {
        let (status, _, body) = post(
            &app(db, principal),
            serde_json::json!({"title": "No"}),
            None,
        )
        .await;
        assert_eq!(status, http::StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:forbidden");
    }

    #[tokio::test]
    async fn create_album_returns_201_with_location() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);

        let (status, headers, album) = post(
            &app,
            serde_json::json!({"title": " Summer ", "description": "Sea"}),
            None,
        )
        .await;

        assert_eq!(status, http::StatusCode::CREATED, "{album}");
        let location = format!("/api/photos/v1/albums/{}", local(&album));
        assert_eq!(headers[http::header::LOCATION], location.as_str());
        assert_eq!(album["title"], "Summer");
        assert_eq!(album["description"], "Sea");
        assert_eq!(album["role"], "owner");
        assert_eq!(album["cover"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn retried_create_with_same_key_replays_one_album() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        let body = serde_json::json!({"title": "Once"});

        let first = post(&app, body.clone(), Some("k1")).await;
        let again = post(&app, body, Some("k1")).await;

        assert_eq!(first.0, http::StatusCode::CREATED, "{}", first.2);
        assert_eq!((again.0, &again.2), (http::StatusCode::CREATED, &first.2));
        assert_eq!(again.1["idempotency-replayed"], "true");
        let mut tx = begin(db.db(), home).await;
        let albums: i64 = sqlx::query_scalar("SELECT count(*) FROM albums")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(albums, 1);
    }

    #[tokio::test]
    async fn create_rolls_back_when_replay_cannot_be_stored() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let owner = member(db.db(), home, "member").await;
        let count = || async {
            let mut tx = begin(db.db(), home).await;
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM albums")
                .fetch_one(tx.conn())
                .await
                .unwrap()
        };
        let broken: Arc<dyn stube_sdk::Idempotency> =
            Arc::new(CannotStore(pg_idempotency(db.db())));
        let failing = app_with(db.db(), owner.clone(), &broken);
        let body = serde_json::json!({"title": "Once"});

        let failed = post(&failing, body.clone(), Some("k1")).await;

        assert_eq!(
            failed.0,
            http::StatusCode::INTERNAL_SERVER_ERROR,
            "{}",
            failed.2
        );
        assert_eq!(
            count().await,
            0,
            "the album must not outlive its lost replay"
        );
        let retried = post(&app(db.db(), owner), body, Some("k1")).await;
        assert_eq!(retried.0, http::StatusCode::CREATED, "{}", retried.2);
        assert_eq!(count().await, 1);
    }

    #[tokio::test]
    async fn guest_create_is_403_problem() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        create_is_forbidden(db.db(), member(db.db(), home, "guest").await).await;
    }

    #[tokio::test]
    async fn principal_without_membership_role_is_403_problem() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        // A real member, whose token carries no membership role.
        let account = member(db.db(), home, "member").await.account_id().unwrap();
        let scopes = ["photos:read", "photos:write"].into_iter().collect();
        let roleless = Principal::mint(PrincipalKind::User, Jti::new("roleless"), scopes)
            .with_account_id(account)
            .with_household_id(home);
        create_is_forbidden(db.db(), roleless).await;
    }

    #[tokio::test]
    async fn link_create_is_403_problem() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let id = GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap();
        let scopes = ["core:read", "photos:read", "photos:write"]
            .into_iter()
            .collect();
        let link = Principal::mint_link(id, home, Jti::new("link"), scopes);
        create_is_forbidden(db.db(), link).await;
    }

    #[tokio::test]
    async fn blank_title_is_400_validation_problem() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);

        for body in [
            serde_json::json!({"title": "  "}),
            serde_json::json!({"title": "ok", "colour": "red"}),
            serde_json::json!({}),
        ] {
            let (status, _, problem) = post(&app, body, None).await;
            assert_eq!(status, http::StatusCode::BAD_REQUEST, "{problem}");
            assert_eq!(problem["type"], "urn:stube:problem:validation");
        }
    }

    #[tokio::test]
    async fn owner_gets_album() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        let (_, _, made) = post(&app, serde_json::json!({"title": "Summer"}), None).await;

        let (status, _, got) = get(&app, &local(&made).to_string()).await;

        assert_eq!(status, http::StatusCode::OK, "{got}");
        assert_eq!((&got["id"], &got["title"]), (&made["id"], &"Summer".into()));
        assert_eq!(
            (&got["sort"], &got["revision"]),
            (&"taken_desc".into(), &1.into())
        );
    }

    #[tokio::test]
    async fn other_member_admin_and_other_household_get_404() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let elsewhere = household(db.db(), "B").await;
        let owner = member(db.db(), home, "member").await;
        let id = local(
            &post(
                &app(db.db(), owner),
                serde_json::json!({"title": "P"}),
                None,
            )
            .await
            .2,
        );

        for who in [
            member(db.db(), home, "member").await,
            member(db.db(), home, "admin").await,
            member(db.db(), elsewhere, "owner").await,
        ] {
            let (status, _, body) = get(&app(db.db(), who), &id.to_string()).await;
            assert_eq!(status, http::StatusCode::NOT_FOUND, "{body}");
            assert_eq!(body["type"], "urn:stube:problem:not-found");
        }
    }

    /// Runs `statement` with `a` as `$1` and `b` as `$2` in `home`.
    async fn exec(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        statement: &'static str,
        a: Uuid,
        b: Uuid,
    ) {
        let mut tx = begin(db, home).await;
        sqlx::query(statement)
            .bind(a)
            .bind(b)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn cover_hidden_without_library() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let owner = member(db.db(), home, "member").await;
        let other = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let mine = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        let theirs = asset(&mut tx, &other, Uuid::now_v7(), "2026-07-12 11:00:00").await;
        let trashed = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 12:00:00").await;
        tx.commit().await.unwrap();
        exec(
            db.db(),
            home,
            "UPDATE assets SET trashed_at = now() WHERE id = $1 AND $2 = $2",
            trashed,
            trashed,
        )
        .await;
        let app = app(db.db(), owner);
        let id = local(
            &post(&app, serde_json::json!({"title": "Covers"}), None)
                .await
                .2,
        );

        for (cover, shown) in [(mine, true), (theirs, false), (trashed, false)] {
            exec(
                db.db(),
                home,
                "DELETE FROM album_items WHERE album_id = $2 AND asset_id <> $1",
                cover,
                id,
            )
            .await;
            exec(
                db.db(),
                home,
                "INSERT INTO album_items (household_id, album_id, asset_id, added_by) \
                 SELECT household_id, id, $1, owner_account FROM albums WHERE id = $2 \
                 ON CONFLICT DO NOTHING",
                cover,
                id,
            )
            .await;
            exec(
                db.db(),
                home,
                "UPDATE albums SET cover_asset_id = $1 WHERE id = $2",
                cover,
                id,
            )
            .await;
            let (_, _, got) = get(&app, &id.to_string()).await;
            let expected = shown.then(|| format!("stube:photos:asset:{cover}"));
            assert_eq!(got["cover"], serde_json::json!(expected), "cover {cover}");
        }
    }

    #[tokio::test]
    async fn role_derived_from_owner() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let owner = member(db.db(), home, "member").await;
        let other = member(db.db(), home, "member").await;
        let app = app(db.db(), owner);
        let id = local(
            &post(&app, serde_json::json!({"title": "Mine"}), None)
                .await
                .2,
        );
        assert_eq!(get(&app, &id.to_string()).await.2["role"], "owner");

        let other = other.account_id().unwrap().uuid();
        exec(
            db.db(),
            home,
            "UPDATE albums SET owner_account = $1 WHERE id = $2",
            other,
            id,
        )
        .await;

        assert_eq!(
            get(&app, &id.to_string()).await.0,
            http::StatusCode::NOT_FOUND
        );
    }

    async fn list(app: &Router, query: &str) -> Reply {
        send(
            app,
            http::Method::GET,
            &format!("/api/photos/v1/albums{query}"),
            None,
            "",
        )
        .await
    }

    fn titles(page: &serde_json::Value) -> Vec<&str> {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|album| album["title"].as_str().unwrap())
            .collect()
    }

    #[tokio::test]
    async fn list_albums_returns_owned_page() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        for title in ["First", "Second"] {
            post(&app, serde_json::json!({"title": title}), None).await;
        }

        let (status, _, page) = list(&app, "").await;

        assert_eq!(status, http::StatusCode::OK, "{page}");
        assert_eq!(titles(&page), ["Second", "First"]);
        assert_eq!(page["next_cursor"], serde_json::Value::Null);
        let first = &page["items"][0];
        assert_eq!(first["count"], 0);
        assert_eq!(first["cover"], serde_json::Value::Null);
        assert_eq!(
            (first["role"].as_str(), first["shared"].as_bool()),
            (Some("owner"), Some(false))
        );
        let (_, _, shared) = list(&app, "?filter=shared").await;
        assert_eq!(shared["items"], serde_json::json!([]));
    }

    #[tokio::test]
    async fn list_albums_hidden_from_other_member_admin_and_other_household() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let elsewhere = household(db.db(), "B").await;
        let owner = member(db.db(), home, "member").await;
        post(
            &app(db.db(), owner),
            serde_json::json!({"title": "P"}),
            None,
        )
        .await;

        for who in [
            member(db.db(), home, "member").await,
            member(db.db(), home, "admin").await,
            member(db.db(), elsewhere, "owner").await,
        ] {
            let (status, _, page) = list(&app(db.db(), who), "?filter=all").await;
            assert_eq!(status, http::StatusCode::OK, "{page}");
            assert_eq!(page["items"], serde_json::json!([]));
        }
    }

    #[tokio::test]
    async fn link_list_is_403_problem() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let id = GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap();
        let scopes = ["core:read", "photos:read"].into_iter().collect();
        let link = Principal::mint_link(id, home, Jti::new("link"), scopes);

        let (status, _, body) = list(&app(db.db(), link), "").await;

        assert_eq!(status, http::StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:forbidden");
    }

    #[tokio::test]
    async fn list_albums_unknown_filter_is_400() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);

        let (status, _, body) = list(&app, "?filter=mine").await;

        assert_eq!(status, http::StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:validation");
        assert_eq!(body["errors"][0]["pointer"], "/filter");
    }

    #[tokio::test]
    async fn list_albums_paginates_with_next_cursor() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        for title in ["One", "Two", "Three"] {
            post(&app, serde_json::json!({"title": title}), None).await;
        }

        let (_, _, first) = list(&app, "?limit=2").await;
        let cursor = first["next_cursor"].as_str().unwrap();
        let (status, _, second) = list(&app, &format!("?limit=2&cursor={cursor}")).await;

        assert_eq!(titles(&first), ["Three", "Two"]);
        assert_eq!(status, http::StatusCode::OK, "{second}");
        assert_eq!(titles(&second), ["One"]);
        assert_eq!(second["next_cursor"], serde_json::Value::Null);
        let (status, _, bad) = list(&app, "?limit=2&cursor=garbage").await;
        assert_eq!(status, http::StatusCode::BAD_REQUEST, "{bad}");
    }

    /// An app over `harness`, so a test can read what the routes recorded.
    fn app_over(
        db: &stube_db::Db,
        principal: Principal,
        harness: &crate::albums::tests::Harness,
    ) -> Router {
        let ctx = harness.ctx.clone();
        gateway_app_in(db, principal, &pg_idempotency(db), &|_| ctx.clone())
    }

    async fn add(app: &Router, album: &str, body: serde_json::Value, key: Option<&str>) -> Reply {
        send(
            app,
            http::Method::POST,
            &format!("/api/photos/v1/albums/{album}/assets"),
            key,
            &body.to_string(),
        )
        .await
    }

    fn global_asset(id: Uuid) -> String {
        format!("stube:photos:asset:{id}")
    }

    async fn remove(
        app: &Router,
        album: &str,
        body: serde_json::Value,
        key: Option<&str>,
    ) -> Reply {
        send(
            app,
            http::Method::POST,
            &format!("/api/photos/v1/albums/{album}/assets/remove"),
            key,
            &body.to_string(),
        )
        .await
    }

    fn removals(h: &crate::albums::tests::Harness) -> usize {
        h.activity
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.kind == stube_sdk::activity::ActivityType::Remove)
            .count()
    }

    /// `owner_with_photos` with every photo in the album already.
    async fn album_holding(
        db: &stube_db::Db,
        n: usize,
    ) -> (stube_sdk::HouseholdId, Principal, Uuid, Vec<Uuid>) {
        let (home, owner, album, photos) = owner_with_photos(db, n).await;
        let body = serde_json::json!({"assets": photos.iter().map(|id| global_asset(*id)).collect::<Vec<_>>()});
        let (status, _, got) = add(&app(db, owner.clone()), &album.to_string(), body, None).await;
        assert_eq!(status, http::StatusCode::OK, "{got}");
        (home, owner, album, photos)
    }

    /// An owner with one album and `n` photos they hold.
    async fn owner_with_photos(
        db: &stube_db::Db,
        n: usize,
    ) -> (stube_sdk::HouseholdId, Principal, Uuid, Vec<Uuid>) {
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let mut tx = begin(db, home).await;
        let album = crate::albums::tests::album_of(&harness(db), &mut tx, &owner, "Trip").await;
        let mut photos = Vec::new();
        for _ in 0..n {
            photos.push(asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await);
        }
        tx.commit().await.unwrap();
        (home, owner, album, photos)
    }

    async fn rows(db: &stube_db::Db, home: stube_sdk::HouseholdId, album: Uuid) -> i64 {
        let mut tx = begin(db, home).await;
        sqlx::query_scalar("SELECT count(*) FROM album_items WHERE album_id = $1")
            .bind(album)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    fn adds(h: &crate::albums::tests::Harness) -> usize {
        h.activity
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.kind == stube_sdk::activity::ActivityType::Add)
            .count()
    }

    #[tokio::test]
    async fn add_returns_added_and_skipped() {
        let db = database().await;
        let (home, owner, album, photos) = owner_with_photos(db.db(), 2).await;
        let other = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let theirs = asset(&mut tx, &other, Uuid::now_v7(), "2026-07-12 11:00:00").await;
        tx.commit().await.unwrap();
        let app = app(db.db(), owner);
        let body = serde_json::json!({"assets": [
            global_asset(photos[0]), global_asset(theirs), global_asset(photos[1]),
            global_asset(photos[0])
        ]});

        let (status, _, got) = add(&app, &album.to_string(), body, None).await;

        assert_eq!(status, http::StatusCode::OK, "{got}");
        assert_eq!(
            got,
            serde_json::json!({
                "added": [global_asset(photos[0]), global_asset(photos[1])],
                "skipped": [{"id": global_asset(theirs), "reason": "not-found"}],
            })
        );
        assert_eq!(rows(db.db(), home, album).await, 2);
        let (_, _, again) = add(
            &app,
            &album.to_string(),
            serde_json::json!({"assets": [global_asset(photos[0])]}),
            None,
        )
        .await;
        assert_eq!(
            again["skipped"],
            serde_json::json!([{"id": global_asset(photos[0]), "reason": "already-present"}])
        );
    }

    #[tokio::test]
    async fn remove_returns_removed_and_skipped() {
        let db = database().await;
        let (home, owner, album, photos) = album_holding(db.db(), 3).await;
        let other = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let theirs = asset(&mut tx, &other, Uuid::now_v7(), "2026-07-12 11:00:00").await;
        tx.commit().await.unwrap();
        let app = app(db.db(), owner);
        let body = serde_json::json!({"assets": [
            global_asset(photos[0]), global_asset(theirs), global_asset(photos[2]),
            global_asset(photos[0])
        ]});

        let (status, _, got) = remove(&app, &album.to_string(), body, None).await;

        assert_eq!(status, http::StatusCode::OK, "{got}");
        assert_eq!(
            got,
            serde_json::json!({
                "removed": [global_asset(photos[0]), global_asset(photos[2])],
                "skipped": [{"id": global_asset(theirs), "reason": "not-found"}],
            })
        );
        assert_eq!(rows(db.db(), home, album).await, 1);
        let (_, _, again) = remove(
            &app,
            &album.to_string(),
            serde_json::json!({"assets": [global_asset(photos[0])]}),
            None,
        )
        .await;
        assert_eq!(
            again,
            serde_json::json!({
                "removed": [],
                "skipped": [{"id": global_asset(photos[0]), "reason": "not-found"}],
            })
        );
    }

    #[tokio::test]
    async fn retried_remove_with_same_key_records_one_activity() {
        let db = database().await;
        let (home, owner, album, photos) = album_holding(db.db(), 2).await;
        let h = harness(db.db());
        let app = app_over(db.db(), owner, &h);
        let body = serde_json::json!({"assets": [global_asset(photos[0])]});

        let first = remove(&app, &album.to_string(), body.clone(), Some("k1")).await;
        let again = remove(&app, &album.to_string(), body, Some("k1")).await;

        assert_eq!(first.0, http::StatusCode::OK, "{}", first.2);
        assert_eq!((again.0, &again.2), (http::StatusCode::OK, &first.2));
        assert_eq!(again.1["idempotency-replayed"], "true");
        assert_eq!(removals(&h), 1);
        assert_eq!(rows(db.db(), home, album).await, 1);
    }

    #[tokio::test]
    async fn remove_rolls_back_when_replay_cannot_be_stored() {
        let db = database().await;
        let (home, owner, album, photos) = album_holding(db.db(), 1).await;
        let broken: Arc<dyn stube_sdk::Idempotency> =
            Arc::new(CannotStore(pg_idempotency(db.db())));
        let failing = app_with(db.db(), owner.clone(), &broken);
        let body = serde_json::json!({"assets": [global_asset(photos[0])]});

        let failed = remove(&failing, &album.to_string(), body.clone(), Some("k1")).await;

        assert_eq!(
            failed.0,
            http::StatusCode::INTERNAL_SERVER_ERROR,
            "{}",
            failed.2
        );
        assert_eq!(
            rows(db.db(), home, album).await,
            1,
            "the removal must not outlive its lost replay"
        );
        let retried = remove(&app(db.db(), owner), &album.to_string(), body, Some("k1")).await;
        assert_eq!(retried.0, http::StatusCode::OK, "{}", retried.2);
        assert_eq!(rows(db.db(), home, album).await, 0);
    }

    #[tokio::test]
    async fn remove_from_other_members_album_is_404() {
        let db = database().await;
        let (home, owner, album, photos) = album_holding(db.db(), 1).await;
        let elsewhere = household(db.db(), "B").await;
        let body = serde_json::json!({"assets": [global_asset(photos[0])]});

        for who in [
            member(db.db(), home, "member").await,
            member(db.db(), home, "admin").await,
            member(db.db(), elsewhere, "owner").await,
        ] {
            let (status, _, problem) =
                remove(&app(db.db(), who), &album.to_string(), body.clone(), None).await;
            assert_eq!(status, http::StatusCode::NOT_FOUND, "{problem}");
            assert_eq!(problem["type"], "urn:stube:problem:not-found");
        }
        assert_eq!(rows(db.db(), home, album).await, 1);
        let (status, _, ok) = remove(&app(db.db(), owner), &album.to_string(), body, None).await;
        assert_eq!(status, http::StatusCode::OK, "{ok}");
        assert_eq!(rows(db.db(), home, album).await, 0);
    }

    #[tokio::test]
    async fn guest_and_roleless_former_owner_remove_is_404() {
        let db = database().await;
        let (home, owner, album, photos) = album_holding(db.db(), 1).await;
        let body = serde_json::json!({"assets": [global_asset(photos[0])]});
        let account = owner.account_id().unwrap();
        let scopes = ["photos:read", "photos:write"].into_iter().collect();
        let roleless = Principal::mint(PrincipalKind::User, Jti::new("roleless"), scopes)
            .with_account_id(account)
            .with_household_id(home);

        for who in [
            owner
                .clone()
                .with_membership_role(stube_sdk::principal::Role::Guest),
            roleless,
        ] {
            let (status, _, problem) =
                remove(&app(db.db(), who), &album.to_string(), body.clone(), None).await;
            assert_eq!(status, http::StatusCode::NOT_FOUND, "{problem}");
        }
        assert_eq!(rows(db.db(), home, album).await, 1);
    }

    #[tokio::test]
    async fn link_remove_is_403() {
        let db = database().await;
        let (home, _, album, photos) = album_holding(db.db(), 1).await;
        let id = GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap();
        let scopes = ["core:read", "photos:read", "photos:write"]
            .into_iter()
            .collect();
        let link = Principal::mint_link(id, home, Jti::new("link"), scopes);
        let body = serde_json::json!({"assets": [global_asset(photos[0])]});

        let (status, _, problem) =
            remove(&app(db.db(), link), &album.to_string(), body, None).await;

        assert_eq!(status, http::StatusCode::FORBIDDEN, "{problem}");
        assert_eq!(problem["type"], "urn:stube:problem:forbidden");
        assert_eq!(rows(db.db(), home, album).await, 1);
    }

    async fn delete(app: &Router, album: Uuid, key: Option<&str>) -> Reply {
        let uri = format!("/api/photos/v1/albums/{album}");
        send(app, http::Method::DELETE, &uri, key, "").await
    }

    /// The albums and assets in `home`.
    async fn kept(db: &stube_db::Db, home: stube_sdk::HouseholdId) -> (i64, i64) {
        let mut tx = begin(db, home).await;
        sqlx::query_as("SELECT (SELECT count(*) FROM albums), (SELECT count(*) FROM assets)")
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn delete_keeps_photos_and_drops_the_albums_tuple() {
        let db = database().await;
        let (home, owner, album, _) = album_holding(db.db(), 3).await;
        let h = harness(db.db());
        let app = app_over(db.db(), owner, &h);

        let (status, _, body) = delete(&app, album, None).await;

        assert_eq!(status, http::StatusCode::NO_CONTENT, "{body}");
        assert_eq!(kept(db.db(), home).await, (0, 3));
        assert_eq!(rows(db.db(), home, album).await, 0);
        assert_eq!(
            get(&app, &album.to_string()).await.0,
            http::StatusCode::NOT_FOUND
        );
        let mut tx = begin(db.db(), home).await;
        let object = stube_sdk::authz::ObjectRef::new("photos/album", album);
        let holders = h
            .authz
            .list_subjects(&mut tx, &object, "view")
            .await
            .unwrap();
        assert!(holders.is_empty(), "{holders:?}");
        let events = h.events.0.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].type_, crate::album_delete::ALBUM_DELETED);
        assert_eq!(events[0].subject.uuid(), album);
        let changes = h.changes.0.lock().unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].0, "photos/albums");
        assert_eq!(changes[0].1[0].1, stube_sdk::ChangeKind::Destroyed);
    }

    #[tokio::test]
    async fn retried_delete_with_same_key_replays() {
        let db = database().await;
        let (_, owner, album, _) = album_holding(db.db(), 1).await;
        let app = app(db.db(), owner);

        assert_eq!(
            delete(&app, album, Some("k1")).await.0,
            http::StatusCode::NO_CONTENT
        );
        let again = delete(&app, album, Some("k1")).await;
        assert_eq!(again.0, http::StatusCode::NO_CONTENT);
        assert_eq!(again.1["idempotency-replayed"], "true");
        assert_eq!(
            delete(&app, album, None).await.0,
            http::StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn delete_rolls_back_when_replay_cannot_be_stored() {
        let db = database().await;
        let (home, owner, album, _) = album_holding(db.db(), 1).await;
        let broken: Arc<dyn stube_sdk::Idempotency> =
            Arc::new(CannotStore(pg_idempotency(db.db())));

        let failed = delete(
            &app_with(db.db(), owner.clone(), &broken),
            album,
            Some("k1"),
        )
        .await;

        assert_eq!(failed.0, http::StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(kept(db.db(), home).await, (1, 1));
        let retried = delete(&app(db.db(), owner), album, Some("k1")).await;
        assert_eq!(retried.0, http::StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn delete_by_anyone_but_the_owner_is_refused() {
        let db = database().await;
        let (home, owner, album, _) = album_holding(db.db(), 1).await;
        let elsewhere = household(db.db(), "B").await;
        let id = GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap();
        let scopes = ["core:read", "photos:read", "photos:write"]
            .into_iter()
            .collect();
        let link = Principal::mint_link(id, home, Jti::new("link"), scopes);

        for (who, expected) in [
            (member(db.db(), home, "member").await, 404),
            (member(db.db(), home, "admin").await, 404),
            (member(db.db(), elsewhere, "owner").await, 404),
            (
                owner.with_membership_role(stube_sdk::principal::Role::Guest),
                404,
            ),
            (link, 403),
        ] {
            let (status, _, problem) = delete(&app(db.db(), who), album, None).await;
            assert_eq!(status.as_u16(), expected, "{problem}");
        }
        assert_eq!(kept(db.db(), home).await, (1, 1));
        assert_eq!(rows(db.db(), home, album).await, 1);
    }

    #[tokio::test]
    async fn remove_with_the_same_key_and_another_body_is_refused() {
        let db = database().await;
        let (home, owner, album, photos) = album_holding(db.db(), 2).await;
        let app = app(db.db(), owner);
        let first = remove(
            &app,
            &album.to_string(),
            serde_json::json!({"assets": [global_asset(photos[0])]}),
            Some("k1"),
        )
        .await;
        assert_eq!(first.0, http::StatusCode::OK, "{}", first.2);

        let other = remove(
            &app,
            &album.to_string(),
            serde_json::json!({"assets": [global_asset(photos[1])]}),
            Some("k1"),
        )
        .await;

        assert!(other.0.is_client_error(), "{}", other.2);
        assert!(other.1.get("idempotency-replayed").is_none());
        // The second body was not run: its photo is still in the album.
        assert_eq!(rows(db.db(), home, album).await, 1);
    }

    #[tokio::test]
    async fn remove_validation_is_400_problem() {
        let db = database().await;
        let (home, owner, album, photos) = album_holding(db.db(), 1).await;
        let app = app(db.db(), owner);

        for (body, pointer) in [
            (serde_json::json!({"assets": []}), "/assets"),
            (serde_json::json!({}), "/assets"),
            (serde_json::json!({"assets": ["junk"]}), "/assets/0"),
            (
                serde_json::json!({"assets": [global_asset(photos[0])], "extra": 1}),
                "",
            ),
        ] {
            let (status, _, problem) = remove(&app, &album.to_string(), body, None).await;
            assert_eq!(status, http::StatusCode::BAD_REQUEST, "{problem}");
            assert_eq!(problem["type"], "urn:stube:problem:validation");
            assert_eq!(problem["errors"][0]["pointer"], pointer, "{problem}");
        }
        assert_eq!(rows(db.db(), home, album).await, 1);
    }

    #[tokio::test]
    async fn retried_add_with_same_key_records_one_activity() {
        let db = database().await;
        let (home, owner, album, photos) = owner_with_photos(db.db(), 1).await;
        let h = harness(db.db());
        let app = app_over(db.db(), owner, &h);
        let body = serde_json::json!({"assets": [global_asset(photos[0])]});

        let first = add(&app, &album.to_string(), body.clone(), Some("k1")).await;
        let again = add(&app, &album.to_string(), body, Some("k1")).await;

        assert_eq!(first.0, http::StatusCode::OK, "{}", first.2);
        assert_eq!((again.0, &again.2), (http::StatusCode::OK, &first.2));
        assert_eq!(again.1["idempotency-replayed"], "true");
        assert_eq!(adds(&h), 1);
        assert_eq!(rows(db.db(), home, album).await, 1);
    }

    #[tokio::test]
    async fn add_rolls_back_when_replay_cannot_be_stored() {
        let db = database().await;
        let (home, owner, album, photos) = owner_with_photos(db.db(), 1).await;
        let broken: Arc<dyn stube_sdk::Idempotency> =
            Arc::new(CannotStore(pg_idempotency(db.db())));
        let failing = app_with(db.db(), owner.clone(), &broken);
        let body = serde_json::json!({"assets": [global_asset(photos[0])]});

        let failed = add(&failing, &album.to_string(), body.clone(), Some("k1")).await;

        assert_eq!(
            failed.0,
            http::StatusCode::INTERNAL_SERVER_ERROR,
            "{}",
            failed.2
        );
        assert_eq!(
            rows(db.db(), home, album).await,
            0,
            "the items must not outlive their lost replay"
        );
        let retried = add(&app(db.db(), owner), &album.to_string(), body, Some("k1")).await;
        assert_eq!(retried.0, http::StatusCode::OK, "{}", retried.2);
        assert_eq!(rows(db.db(), home, album).await, 1);
    }

    #[tokio::test]
    async fn add_to_other_members_album_is_404() {
        let db = database().await;
        let (home, owner, album, photos) = owner_with_photos(db.db(), 1).await;
        let elsewhere = household(db.db(), "B").await;
        let body = serde_json::json!({"assets": [global_asset(photos[0])]});

        for who in [
            member(db.db(), home, "member").await,
            member(db.db(), home, "admin").await,
            member(db.db(), elsewhere, "owner").await,
        ] {
            let (status, _, problem) =
                add(&app(db.db(), who), &album.to_string(), body.clone(), None).await;
            assert_eq!(status, http::StatusCode::NOT_FOUND, "{problem}");
            assert_eq!(problem["type"], "urn:stube:problem:not-found");
        }
        assert_eq!(rows(db.db(), home, album).await, 0);
        let (status, _, ok) = add(&app(db.db(), owner), &album.to_string(), body, None).await;
        assert_eq!(status, http::StatusCode::OK, "{ok}");
    }

    #[tokio::test]
    async fn album_limit_is_409_problem() {
        let db = database().await;
        let (home, owner, album, photos) = owner_with_photos(db.db(), 1).await;
        let mut tx = begin(db.db(), home).await;
        sqlx::query(
            "WITH filler AS (INSERT INTO m_photos.assets (household_id, id, file_id, \
               content_version, origin, kind, media_type, size, file_name, folder_path, state, \
               taken_local, taken_at, taken_source) \
             SELECT core.current_household(), gen_random_uuid(), gen_random_uuid(), 1, 'managed', \
               'photo', 'image/jpeg', 4, 'f.jpg', 'F', 'ready', now(), now(), 'mtime' \
             FROM generate_series(1, 50000) RETURNING id) \
             INSERT INTO album_items (household_id, album_id, asset_id, added_by) \
             SELECT core.current_household(), $1, id, $2 FROM filler",
        )
        .bind(album)
        .bind(owner.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let app = app(db.db(), owner);

        let (status, _, problem) = add(
            &app,
            &album.to_string(),
            serde_json::json!({"assets": [global_asset(photos[0])]}),
            None,
        )
        .await;

        assert_eq!(status, http::StatusCode::CONFLICT, "{problem}");
        assert_eq!(problem["type"], "urn:stube:problem:photos:album-limit");
        assert_eq!(rows(db.db(), home, album).await, 50_000);
    }

    #[tokio::test]
    async fn add_validation_is_400_problem() {
        let db = database().await;
        let (_, owner, album, photos) = owner_with_photos(db.db(), 1).await;
        let app = app(db.db(), owner);

        for (body, pointer) in [
            (serde_json::json!({"assets": []}), "/assets"),
            (serde_json::json!({}), "/assets"),
            (serde_json::json!({"assets": ["junk"]}), "/assets/0"),
            (
                serde_json::json!({"assets": [global_asset(photos[0])], "extra": 1}),
                "",
            ),
        ] {
            let (status, _, problem) = add(&app, &album.to_string(), body, None).await;
            assert_eq!(status, http::StatusCode::BAD_REQUEST, "{problem}");
            assert_eq!(problem["type"], "urn:stube:problem:validation");
            assert_eq!(problem["errors"][0]["pointer"], pointer, "{problem}");
        }
    }

    /// A request that is still running holds its key: a second one with the same key is a
    /// `409 conflict` that stores nothing, and a retry after the first finishes replays it.
    #[tokio::test]
    async fn concurrent_same_key_add_is_conflict_then_replays() {
        let db = database().await;
        let (home, owner, album, photos) = owner_with_photos(db.db(), 1).await;
        let h = harness(db.db());
        let app = app_over(db.db(), owner, &h);
        let body = serde_json::json!({"assets": [global_asset(photos[0])]});
        // Holding the album row keeps the first request inside the handler.
        let mut holder = begin(db.db(), home).await;
        sqlx::query("SELECT id FROM albums WHERE id = $1 FOR UPDATE")
            .bind(album)
            .fetch_one(holder.conn())
            .await
            .unwrap();
        let running = {
            let (app, body) = (app.clone(), body.clone());
            tokio::spawn(async move { add(&app, &album.to_string(), body, Some("k1")).await })
        };
        // The first request holds its key and waits on the album row inside the handler.
        wait_for_in_flight_key(db.db(), "k1").await;
        wait_for_lock_waiter(db.db(), "FOR UPDATE").await;

        let second = tokio::time::timeout(
            Duration::from_secs(10),
            add(&app, &album.to_string(), body.clone(), Some("k1")),
        )
        .await;
        let Ok(second) = second else {
            running.abort();
            holder.rollback().await.unwrap();
            panic!(
                "the second request with the same key did not answer; it never saw the key held"
            );
        };

        assert_eq!(second.0, http::StatusCode::CONFLICT, "{}", second.2);
        assert_eq!(second.2["type"], "urn:stube:problem:conflict");
        holder.commit().await.unwrap();
        let first = tokio::time::timeout(Duration::from_secs(10), running)
            .await
            .expect("the first request did not finish after the album row was released")
            .unwrap();
        assert_eq!(first.0, http::StatusCode::OK, "{}", first.2);
        let replay = add(&app, &album.to_string(), body, Some("k1")).await;
        assert_eq!((replay.0, &replay.2), (http::StatusCode::OK, &first.2));
        assert_eq!(replay.1["idempotency-replayed"], "true");
        assert_eq!(adds(&h), 1);
        assert_eq!(rows(db.db(), home, album).await, 1);
    }

    async fn list_assets(app: &Router, album: &str, query: &str) -> Reply {
        send(
            app,
            http::Method::GET,
            &format!("/api/photos/v1/albums/{album}/assets{query}"),
            None,
            "",
        )
        .await
    }

    /// An owner whose album holds one photo per entry of `taken`, in that order.
    async fn owner_album(
        db: &stube_db::Db,
        taken: &[&str],
    ) -> (stube_sdk::HouseholdId, Principal, Uuid, Vec<Uuid>) {
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let mut tx = begin(db, home).await;
        let album = crate::albums::tests::album_of(&harness(db), &mut tx, &owner, "Trip").await;
        let mut photos = Vec::new();
        for taken in taken {
            let photo = asset(&mut tx, &owner, Uuid::now_v7(), taken).await;
            crate::albums::tests::item(&mut tx, album, photo, &owner).await;
            photos.push(photo);
        }
        tx.commit().await.unwrap();
        (home, owner, album, photos)
    }

    fn listed(page: &serde_json::Value) -> Vec<&str> {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect()
    }

    #[tokio::test]
    async fn list_album_assets_returns_owner_page() {
        let db = database().await;
        let (_, owner, album, photos) = owner_album(
            db.db(),
            &[
                "2026-07-12 10:00:00",
                "2026-07-12 12:00:00",
                "2026-07-12 11:00:00",
            ],
        )
        .await;
        let app = app(db.db(), owner);

        let (status, _, page) = list_assets(&app, &album.to_string(), "").await;

        assert_eq!(status, http::StatusCode::OK, "{page}");
        assert_eq!(
            listed(&page),
            [
                global_asset(photos[1]),
                global_asset(photos[2]),
                global_asset(photos[0])
            ]
        );
        assert_eq!(page["next_cursor"], serde_json::Value::Null);
        let first = &page["items"][0];
        assert_eq!(first["kind"], "photo");
        assert_eq!(first["taken_local"], "2026-07-12 12:00:00.0");
    }

    #[tokio::test]
    async fn list_album_assets_other_member_admin_and_other_household_404() {
        let db = database().await;
        let (home, _, album, _) = owner_album(db.db(), &["2026-07-12 10:00:00"]).await;
        let elsewhere = household(db.db(), "B").await;

        for who in [
            member(db.db(), home, "member").await,
            member(db.db(), home, "admin").await,
            member(db.db(), elsewhere, "owner").await,
        ] {
            let (status, _, problem) =
                list_assets(&app(db.db(), who), &album.to_string(), "").await;
            assert_eq!(status, http::StatusCode::NOT_FOUND, "{problem}");
            assert_eq!(problem["type"], "urn:stube:problem:not-found");
        }
    }

    #[tokio::test]
    async fn link_list_album_assets_is_403() {
        let db = database().await;
        let (home, _, album, _) = owner_album(db.db(), &["2026-07-12 10:00:00"]).await;
        let id = GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap();
        let scopes = ["core:read", "photos:read"].into_iter().collect();
        let link = Principal::mint_link(id, home, Jti::new("link"), scopes);

        let (status, _, problem) = list_assets(&app(db.db(), link), &album.to_string(), "").await;

        assert_eq!(status, http::StatusCode::FORBIDDEN, "{problem}");
        assert_eq!(problem["type"], "urn:stube:problem:forbidden");
    }

    #[tokio::test]
    async fn bad_cursor_is_400_problem() {
        let db = database().await;
        let (_, owner, album, _) = owner_album(db.db(), &["2026-07-12 10:00:00"]).await;
        let app = app(db.db(), owner);

        for query in ["?cursor=not-a-cursor", "?cursor=", "?limit=x"] {
            let (status, _, problem) = list_assets(&app, &album.to_string(), query).await;
            assert_eq!(status, http::StatusCode::BAD_REQUEST, "{query}: {problem}");
            assert_eq!(problem["type"], "urn:stube:problem:validation", "{query}");
        }
        let (status, _, problem) = list_assets(&app, "not-a-uuid", "").await;
        assert_eq!(status, http::StatusCode::BAD_REQUEST, "{problem}");
    }

    #[tokio::test]
    async fn hidden_asset_not_listed_over_http() {
        let db = database().await;
        let (home, owner, album, photos) =
            owner_album(db.db(), &["2026-07-12 10:00:00", "2026-07-12 11:00:00"]).await;
        let mut tx = begin(db.db(), home).await;
        crate::albums::tests::hide(&mut tx, photos[1], &owner).await;
        tx.commit().await.unwrap();

        let (status, _, page) = list_assets(&app(db.db(), owner), &album.to_string(), "").await;

        assert_eq!(status, http::StatusCode::OK, "{page}");
        assert_eq!(listed(&page), [global_asset(photos[0])]);
    }

    #[tokio::test]
    async fn withheld_clip_not_listed_over_http() {
        let db = database().await;
        let (home, owner, album, _) = owner_album(db.db(), &[]).await;
        let (still, clip, _) = crate::http::tests::live_photo(db.db(), home, &owner).await;
        let mut tx = begin(db.db(), home).await;
        crate::albums::tests::item(&mut tx, album, still, &owner).await;
        crate::albums::tests::item(&mut tx, album, clip, &owner).await;
        tx.commit().await.unwrap();

        let (status, _, page) = list_assets(&app(db.db(), owner), &album.to_string(), "").await;

        assert_eq!(status, http::StatusCode::OK, "{page}");
        assert_eq!(listed(&page), [global_asset(still)]);
        assert_eq!(page["items"][0]["has_motion"], true);
    }

    #[tokio::test]
    async fn include_hidden_query_is_not_a_bypass() {
        let db = database().await;
        let (home, owner, album, photos) =
            owner_album(db.db(), &["2026-07-12 10:00:00", "2026-07-12 11:00:00"]).await;
        let mut tx = begin(db.db(), home).await;
        crate::albums::tests::hide(&mut tx, photos[1], &owner).await;
        tx.commit().await.unwrap();
        let app = app(db.db(), owner);

        for query in ["?include_hidden=true", "?include_hidden=true&limit=50"] {
            let (status, _, page) = list_assets(&app, &album.to_string(), query).await;
            // Step-up listings of hidden photos stay open (13.2b): the flag is ignored here.
            assert_eq!(status, http::StatusCode::OK, "{query}: {page}");
            assert_eq!(listed(&page), [global_asset(photos[0])], "{query}");
        }
    }

    #[tokio::test]
    async fn list_album_assets_paginates_with_next_cursor() {
        let db = database().await;
        let (_, owner, album, photos) = owner_album(
            db.db(),
            &[
                "2026-07-12 10:00:00",
                "2026-07-12 11:00:00",
                "2026-07-12 12:00:00",
                "2026-07-12 13:00:00",
                "2026-07-12 14:00:00",
            ],
        )
        .await;
        let app = app(db.db(), owner);
        let mut seen = Vec::new();
        let mut sizes = Vec::new();
        let mut cursor: Option<String> = None;

        loop {
            let query = match &cursor {
                Some(cursor) => format!("?limit=2&cursor={cursor}"),
                None => "?limit=2".to_owned(),
            };
            let (status, _, page) = list_assets(&app, &album.to_string(), &query).await;
            assert_eq!(status, http::StatusCode::OK, "{page}");
            sizes.push(listed(&page).len());
            seen.extend(listed(&page).into_iter().map(str::to_owned));
            match page["next_cursor"].as_str() {
                Some(next) => cursor = Some(next.to_owned()),
                None => break,
            }
        }

        assert_eq!(sizes, [2, 2, 1]);
        let newest_first: Vec<String> = photos.iter().rev().map(|id| global_asset(*id)).collect();
        assert_eq!(seen, newest_first);
    }

    /// `PATCH /albums/{id}`, with an `If-Match` when `if_match` is given.
    async fn patch_album(
        app: &Router,
        album: &str,
        if_match: Option<&str>,
        body: serde_json::Value,
        key: Option<&str>,
    ) -> Reply {
        let mut request = http::Request::builder()
            .method(http::Method::PATCH)
            .uri(format!("/api/photos/v1/albums/{album}"))
            .header(http::header::AUTHORIZATION, "Bearer timeline-test")
            .header(http::header::CONTENT_TYPE, "application/json");
        if let Some(tag) = if_match {
            request = request.header(http::header::IF_MATCH, tag);
        }
        if let Some(key) = key {
            request = request.header("idempotency-key", format!("\"{key}\""));
        }
        let body = axum::body::Body::from(body.to_string());
        let response = app
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (
            status,
            headers,
            serde_json::from_slice(&bytes).unwrap_or_default(),
        )
    }

    /// What an album's row holds: its title and revision.
    async fn album_row(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        album: Uuid,
    ) -> (String, i64) {
        let mut tx = begin(db, home).await;
        sqlx::query_as("SELECT title, revision FROM albums WHERE id = $1")
            .bind(album)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    fn etag(headers: &http::HeaderMap) -> &str {
        headers[http::header::ETAG].to_str().unwrap()
    }

    #[tokio::test]
    async fn create_and_get_carry_the_revision_as_etag() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);

        let (_, made, album) = post(&app, serde_json::json!({"title": "Trip"}), None).await;
        let (status, read, _) = get(&app, &local(&album).to_string()).await;

        assert_eq!(etag(&made), "\"1\"");
        assert_eq!((status, etag(&read)), (http::StatusCode::OK, "\"1\""));
    }

    #[tokio::test]
    async fn patch_with_the_current_etag_is_200_with_the_next() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        let (_, _, album) = post(&app, serde_json::json!({"title": "Trip"}), None).await;
        let id = local(&album).to_string();

        let (status, headers, edited) = patch_album(
            &app,
            &id,
            Some("\"1\""),
            serde_json::json!({"title": " Alps ", "sort": "taken_asc"}),
            None,
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{edited}");
        assert_eq!(etag(&headers), "\"2\"");
        assert_eq!(edited["title"], "Alps");
        assert_eq!(edited["sort"], "taken_asc");
        assert_eq!(edited["revision"], 2);
        let (_, read, again) = get(&app, &id).await;
        assert_eq!(
            (etag(&read), without_read_time(&again)),
            ("\"2\"", without_read_time(&edited))
        );
    }

    /// `parse` refuses a `null` for every field but the cover, so the schema offers one only
    /// there; the fields stay optional.
    #[test]
    fn the_update_schema_offers_null_only_for_the_cover_and_requires_nothing() {
        let components = serde_json::to_value(super::components()).unwrap();
        let schema = &components["schemas"]["PhotosUpdateAlbum"];

        for field in ["title", "description", "sort"] {
            assert_eq!(schema["properties"][field]["type"], "string", "{field}");
        }
        assert_eq!(
            schema["properties"]["cover"]["type"],
            serde_json::json!(["string", "null"])
        );
        assert_eq!(schema["required"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn patch_with_star_skips_the_revision_check() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        let (_, _, album) = post(&app, serde_json::json!({"title": "Trip"}), None).await;
        let id = local(&album).to_string();
        patch_album(
            &app,
            &id,
            Some("\"1\""),
            serde_json::json!({"title": "Alps"}),
            None,
        )
        .await;

        let (status, headers, edited) = patch_album(
            &app,
            &id,
            Some("*"),
            serde_json::json!({"title": "Dolomites"}),
            None,
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{edited}");
        assert_eq!(etag(&headers), "\"3\"");
        assert_eq!(
            album_row(db.db(), home, local(&album)).await,
            ("Dolomites".to_owned(), 3)
        );
    }

    #[tokio::test]
    async fn a_weak_etag_never_authorizes_a_write() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        let (_, _, album) = post(&app, serde_json::json!({"title": "Trip"}), None).await;
        let id = local(&album).to_string();
        patch_album(
            &app,
            &id,
            Some("\"1\""),
            serde_json::json!({"title": "Alps"}),
            None,
        )
        .await;

        // Strong comparison: `W/"2"` names the current revision and still does not match, and
        // neither does a weak tag of a revision that has gone.
        for tag in ["W/\"2\"", "W/\"1\"", "W/\"2\", W/\"1\""] {
            let (status, _, problem) = patch_album(
                &app,
                &id,
                Some(tag),
                serde_json::json!({"title": "Dolomites"}),
                None,
            )
            .await;
            assert_eq!(
                status,
                http::StatusCode::PRECONDITION_FAILED,
                "{tag}: {problem}"
            );
            assert_eq!(problem["type"], "urn:stube:problem:precondition-failed");
        }
        assert_eq!(
            album_row(db.db(), home, local(&album)).await,
            ("Alps".to_owned(), 2)
        );
    }

    #[tokio::test]
    async fn patch_without_if_match_is_428_problem() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        let (_, _, album) = post(&app, serde_json::json!({"title": "Trip"}), None).await;

        let (status, _, problem) = patch_album(
            &app,
            &local(&album).to_string(),
            None,
            serde_json::json!({"title": "Alps"}),
            None,
        )
        .await;

        assert_eq!(status, http::StatusCode::PRECONDITION_REQUIRED, "{problem}");
        assert_eq!(
            problem["type"],
            "urn:stube:problem:photos:precondition-required"
        );
        assert_eq!(
            album_row(db.db(), home, local(&album)).await,
            ("Trip".to_owned(), 1)
        );
    }

    #[tokio::test]
    async fn a_revision_from_before_a_restore_is_412_after_new_edits() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        let (_, _, album) = post(&app, serde_json::json!({"title": "Trip"}), None).await;
        let id = local(&album).to_string();
        let edit = async |tag: &str, title: &str| {
            let body = serde_json::json!({"title": title});
            patch_album(&app, &id, Some(tag), body, None).await.0
        };
        assert_eq!(
            edit("\"1\"", "after the backup").await,
            http::StatusCode::OK
        );

        // The restore: the row is back at the backup, and the floor is raised.
        let mut admin = sqlx::PgPool::connect(db.admin_url())
            .await
            .unwrap()
            .acquire()
            .await
            .unwrap();
        sqlx::query("UPDATE m_photos.albums SET revision = 1")
            .execute(&mut *admin)
            .await
            .unwrap();
        stube_db::versions::record_floor(&mut admin).await.unwrap();
        stube_db::versions::raise_floor(db.db()).await.unwrap();

        assert_eq!(
            edit("\"1\"", "since the restore").await,
            http::StatusCode::OK
        );
        assert_eq!(
            edit("\"2\"", "the old client's").await,
            http::StatusCode::PRECONDITION_FAILED
        );
    }

    #[tokio::test]
    async fn stale_patch_is_412_problem() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        let (_, _, album) = post(&app, serde_json::json!({"title": "Trip"}), None).await;
        let id = local(&album).to_string();
        patch_album(
            &app,
            &id,
            Some("\"1\""),
            serde_json::json!({"title": "A"}),
            None,
        )
        .await;

        let (status, _, problem) = patch_album(
            &app,
            &id,
            Some("\"1\""),
            serde_json::json!({"title": "B"}),
            None,
        )
        .await;

        assert_eq!(status, http::StatusCode::PRECONDITION_FAILED, "{problem}");
        assert_eq!(problem["type"], "urn:stube:problem:precondition-failed");
        assert_eq!(
            album_row(db.db(), home, local(&album)).await,
            ("A".to_owned(), 2)
        );
    }

    #[tokio::test]
    async fn patch_with_the_etag_from_before_a_real_add_is_412() {
        let db = database().await;
        let (home, owner, album, photos) = owner_with_photos(db.db(), 1).await;
        let app = app(db.db(), owner);
        let id = album.to_string();
        let (_, read, _) = get(&app, &id).await;
        let before = etag(&read).to_owned();
        let added = add(
            &app,
            &id,
            serde_json::json!({"assets": [global_asset(photos[0])]}),
            None,
        )
        .await;
        assert_eq!(added.0, http::StatusCode::OK, "{}", added.2);

        let (status, _, problem) = patch_album(
            &app,
            &id,
            Some(&before),
            serde_json::json!({"title": "Too late"}),
            None,
        )
        .await;

        assert_eq!(status, http::StatusCode::PRECONDITION_FAILED, "{problem}");
        assert_eq!(problem["type"], "urn:stube:problem:precondition-failed");
        assert_eq!(
            album_row(db.db(), home, album).await,
            ("Trip".to_owned(), 2)
        );
        assert_eq!(rows(db.db(), home, album).await, 1);
        // Read again, the album takes the edit.
        let (_, read, _) = get(&app, &id).await;
        let (status, headers, edited) = patch_album(
            &app,
            &id,
            Some(etag(&read)),
            serde_json::json!({"title": "On time"}),
            None,
        )
        .await;
        assert_eq!(status, http::StatusCode::OK, "{edited}");
        assert_eq!(etag(&headers), "\"3\"");
    }

    #[tokio::test]
    async fn noop_patch_is_200_with_the_same_etag() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        let (_, _, album) = post(&app, serde_json::json!({"title": "Trip"}), None).await;

        let (status, headers, same) = patch_album(
            &app,
            &local(&album).to_string(),
            Some("\"1\""),
            serde_json::json!({"title": "Trip", "description": ""}),
            None,
        )
        .await;

        assert_eq!(status, http::StatusCode::OK, "{same}");
        assert_eq!(
            (etag(&headers), without_read_time(&same)),
            ("\"1\"", without_read_time(&album))
        );
    }

    #[tokio::test]
    async fn patch_gate_answers_404_and_403_before_any_precondition() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let owner = member(db.db(), home, "member").await;
        let (_, _, album) = post(
            &app(db.db(), owner.clone()),
            serde_json::json!({"title": "Trip"}),
            None,
        )
        .await;
        let id = local(&album).to_string();
        let elsewhere = household(db.db(), "B").await;
        let guest = owner
            .clone()
            .with_membership_role(stube_sdk::principal::Role::Guest);
        let link = Principal::mint_link(
            GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap(),
            home,
            Jti::new("link"),
            ["core:read", "photos:read", "photos:write"]
                .into_iter()
                .collect(),
        );
        let callers = [
            ("another member", member(db.db(), home, "member").await, 404),
            (
                "an administrator",
                member(db.db(), home, "admin").await,
                404,
            ),
            ("a guest", guest, 404),
            (
                "another household",
                member(db.db(), elsewhere, "member").await,
                404,
            ),
            ("a link", link, 403),
        ];

        for (who, principal, expected) in callers {
            let app = app(db.db(), principal);
            // No `If-Match`, a stale one and a current one: the answer is the same.
            for tag in [None, Some("\"9\""), Some("\"1\"")] {
                let (status, _, problem) = patch_album(
                    &app,
                    &id,
                    tag,
                    serde_json::json!({"title": "Mine now"}),
                    None,
                )
                .await;
                assert_eq!(status.as_u16(), expected, "{who} {tag:?}: {problem}");
            }
        }
        assert_eq!(
            album_row(db.db(), home, local(&album)).await,
            ("Trip".to_owned(), 1)
        );
    }

    #[tokio::test]
    async fn patch_validation_is_400_problem_with_the_field() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        let (_, _, album) = post(&app, serde_json::json!({"title": "Trip"}), None).await;
        let id = local(&album).to_string();

        for (body, pointer) in [
            (
                serde_json::json!({"cover_asset_id": "stube:photos:asset:x"}),
                "/cover_asset_id",
            ),
            (
                serde_json::json!({"link_allow_download": true}),
                "/link_allow_download",
            ),
            (serde_json::json!({"title": "   "}), "/title"),
            (serde_json::json!({"sort": "newest"}), "/sort"),
            (serde_json::json!({}), ""),
        ] {
            let (status, _, problem) =
                patch_album(&app, &id, Some("\"1\""), body.clone(), None).await;
            assert_eq!(status, http::StatusCode::BAD_REQUEST, "{body}: {problem}");
            assert_eq!(problem["type"], "urn:stube:problem:validation");
            assert_eq!(problem["errors"][0]["pointer"], pointer, "{body}");
        }
        assert_eq!(
            album_row(db.db(), home, local(&album)).await,
            ("Trip".to_owned(), 1)
        );
    }

    #[tokio::test]
    async fn retried_patch_with_same_key_replays_one_edit() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let harness = harness(db.db());
        let owner = member(db.db(), home, "member").await;
        let app = app_over(db.db(), owner, &harness);
        let (_, _, album) = post(&app, serde_json::json!({"title": "Trip"}), None).await;
        let id = local(&album).to_string();
        let body = serde_json::json!({"title": "Alps"});

        let first = patch_album(&app, &id, Some("\"1\""), body.clone(), Some("k1")).await;
        // The retry names the revision the first call read, which is stale by now: only the
        // replay can answer it.
        let again = patch_album(&app, &id, Some("\"1\""), body, Some("k1")).await;

        assert_eq!(first.0, http::StatusCode::OK, "{}", first.2);
        assert_eq!((again.0, &again.2), (http::StatusCode::OK, &first.2));
        assert_eq!(again.1["idempotency-replayed"], "true");
        assert_eq!(etag(&again.1), "\"2\"");
        assert_eq!(
            album_row(db.db(), home, local(&album)).await,
            ("Alps".to_owned(), 2)
        );
        let updates = harness
            .activity
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.kind == stube_sdk::activity::ActivityType::Update)
            .count();
        assert_eq!(updates, 1);
    }

    /// A cover edit replays like any edit: the retry names the revision the first call read,
    /// which is stale by now, and only the stored answer can serve it. A `null` cover is part
    /// of the replayed body, so the clearing is one edit too.
    #[tokio::test]
    async fn retried_cover_patch_with_same_key_replays_one_edit() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let harness = harness(db.db());
        let owner = member(db.db(), home, "member").await;
        let mut tx = begin(db.db(), home).await;
        let older = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-10 10:00:00").await;
        let newer = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        tx.commit().await.unwrap();
        let app = app_over(db.db(), owner, &harness);
        let (_, _, album) = post(&app, serde_json::json!({"title": "Trip"}), None).await;
        let id = local(&album).to_string();
        for photo in [older, newer] {
            exec(
                db.db(),
                home,
                "INSERT INTO album_items (household_id, album_id, asset_id, added_by) \
                 SELECT household_id, id, $1, owner_account FROM albums WHERE id = $2",
                photo,
                local(&album),
            )
            .await;
        }
        let choose = serde_json::json!({"cover": global_asset(older)});

        let first = patch_album(&app, &id, Some("\"1\""), choose.clone(), Some("k1")).await;
        let again = patch_album(&app, &id, Some("\"1\""), choose, Some("k1")).await;
        let clear = patch_album(
            &app,
            &id,
            Some("\"2\""),
            serde_json::json!({"cover": null}),
            Some("k2"),
        )
        .await;
        let clear_again = patch_album(
            &app,
            &id,
            Some("\"2\""),
            serde_json::json!({"cover": null}),
            Some("k2"),
        )
        .await;

        assert_eq!(first.0, http::StatusCode::OK, "{}", first.2);
        assert_eq!(first.2["cover"], serde_json::json!(global_asset(older)));
        assert_eq!((again.0, &again.2), (http::StatusCode::OK, &first.2));
        assert_eq!(again.1["idempotency-replayed"], "true");
        assert_eq!(clear.0, http::StatusCode::OK, "{}", clear.2);
        assert_eq!(clear.2["cover"], serde_json::json!(global_asset(newer)));
        assert_eq!(
            (clear_again.0, &clear_again.2),
            (http::StatusCode::OK, &clear.2)
        );
        assert_eq!(clear_again.1["idempotency-replayed"], "true");
        assert_eq!(album_row(db.db(), home, local(&album)).await.1, 3);
        let updates = harness
            .activity
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.kind == stube_sdk::activity::ActivityType::Update)
            .count();
        assert_eq!(updates, 2);
    }

    #[tokio::test]
    async fn same_key_with_another_body_is_refused() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let app = app(db.db(), member(db.db(), home, "member").await);
        let (_, _, album) = post(&app, serde_json::json!({"title": "Trip"}), None).await;
        let id = local(&album).to_string();
        patch_album(
            &app,
            &id,
            Some("\"1\""),
            serde_json::json!({"title": "Alps"}),
            Some("k1"),
        )
        .await;

        let other = patch_album(
            &app,
            &id,
            Some("\"1\""),
            serde_json::json!({"title": "Coast"}),
            Some("k1"),
        )
        .await;
        let other_tag = patch_album(
            &app,
            &id,
            Some("\"2\""),
            serde_json::json!({"title": "Alps"}),
            Some("k1"),
        )
        .await;

        for refused in [&other, &other_tag] {
            assert!(refused.0.is_client_error(), "{}", refused.2);
            assert_ne!(refused.0, http::StatusCode::OK);
            assert!(refused.1.get("idempotency-replayed").is_none());
        }
        assert_eq!(
            album_row(db.db(), home, local(&album)).await,
            ("Alps".to_owned(), 2)
        );
    }

    #[tokio::test]
    async fn patch_rolls_back_when_replay_cannot_be_stored() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let owner = member(db.db(), home, "member").await;
        let (_, _, album) = post(
            &app(db.db(), owner.clone()),
            serde_json::json!({"title": "Trip"}),
            None,
        )
        .await;
        let id = local(&album).to_string();
        let broken: Arc<dyn stube_sdk::Idempotency> =
            Arc::new(CannotStore(pg_idempotency(db.db())));
        let failing = app_with(db.db(), owner.clone(), &broken);
        let body = serde_json::json!({"title": "Alps"});

        let failed = patch_album(&failing, &id, Some("\"1\""), body.clone(), Some("k1")).await;

        assert_eq!(
            failed.0,
            http::StatusCode::INTERNAL_SERVER_ERROR,
            "{}",
            failed.2
        );
        assert_eq!(
            album_row(db.db(), home, local(&album)).await,
            ("Trip".to_owned(), 1),
            "the edit must not outlive its lost replay"
        );
        let retried = patch_album(&app(db.db(), owner), &id, Some("\"1\""), body, Some("k1")).await;
        assert_eq!(retried.0, http::StatusCode::OK, "{}", retried.2);
        assert_eq!(
            album_row(db.db(), home, local(&album)).await,
            ("Alps".to_owned(), 2)
        );
    }

    #[tokio::test]
    async fn seen_is_recorded_for_a_viewer_of_the_album_only() {
        let db = database().await;
        let home = household(db.db(), "A").await;
        let owner = app(db.db(), member(db.db(), home, "member").await);
        let other = app(db.db(), member(db.db(), home, "member").await);
        let (_, _, album) = post(&owner, serde_json::json!({"title": "Trip"}), None).await;
        let uri = format!("/api/photos/v1/albums/{}/seen", local(&album));
        let body = serde_json::json!({ "through": album["read_at"] }).to_string();

        let (status, _, reply) =
            send(&owner, http::Method::POST, &uri, Some("seen-1"), &body).await;
        assert_eq!(status, http::StatusCode::NO_CONTENT, "{reply}");
        let (status, _, reply) =
            send(&other, http::Method::POST, &uri, Some("seen-2"), &body).await;
        assert_eq!(status, http::StatusCode::NOT_FOUND, "{reply}");
        let (status, _, reply) = send(&owner, http::Method::POST, &uri, Some("seen-3"), "{}").await;
        assert_eq!(status, http::StatusCode::BAD_REQUEST, "{reply}");
    }
}

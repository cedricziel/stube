//! `photos_create_album`, `photos_list_albums`, `photos_get_album`, `photos_list_album_assets`
//! and `photos_add_to_album` (photo-albums, owner-only phase): the same services and the same
//! authorization as `POST /albums`, `GET /albums`, `GET /albums/{id}`,
//! `GET /albums/{id}/assets` and `POST /albums/{id}/assets`.

use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use stube_sdk::{ModuleCtx, PageRequest};
use uuid::Uuid;

use crate::album_items::{
    self, PhotosAddAssets, PhotosAddedAssets, PhotosSkipReason, PhotosSkippedAsset,
};
use crate::album_listing;
use crate::albums::{self, Album, AlbumsQuery, NewAlbum, PhotosAlbumSummary};
use crate::albums_rest::{PhotosAlbumAssetPage, PhotosAlbumPage};
use crate::http::PhotosTimelineBucketItem;

/// The album tools.
pub(crate) fn tools() -> Result<[ToolSpec; 5], IncompleteTool> {
    let output = serde_json::to_value(Album::schema()).unwrap_or_default();
    let create = ToolSpec::builder(
        "create_album",
        "Create album",
        "Creates an album that only the caller can see and returns it. Guests, share-link \
         callers and callers without a household role are refused. The title is trimmed and \
         is 1 to 200 characters; the description is at most 2000. A repeated call creates another \
         album.",
    )
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "title": {"type": "string", "minLength": 1, "maxLength": 200},
            "description": {"type": "string", "maxLength": 2000},
        },
        "required": ["title"],
        "additionalProperties": false,
    }))
    .output_schema(output.clone())
    // Not idempotent: a retried call creates another album. The host only reserves
    // `idempotency_key` so far; replaying a retry waits on mcp-host 10.1 and 10.2.
    .annotations(ToolAnnotations::new(false, false, false, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("POST", "/albums")
    .build()?;
    let get = ToolSpec::builder(
        "get_album",
        "Get album",
        "Reads one of the caller's albums. An album that is unknown or not the caller's is \
         `not-found`, whatever the reason. The cover is shown only while the caller holds that \
         photo in their library.",
    )
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "The global album id, `stube:photos:album:<uuid>`."},
        },
        "required": ["id"],
        "additionalProperties": false,
    }))
    .output_schema(output)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", "/albums/{id}")
    .build()?;
    let list = ToolSpec::builder(
        "list_albums",
        "List albums",
        "Lists the caller's own albums, newest change first, a page at a time. `filter` is \
         `owned` (the default), `shared` or `all`; while albums are owner-only `shared` is empty \
         and `all` is the same as `owned`. `count` is the photos in the album that the caller \
         holds and that are not in the trash; `cover` is the chosen cover while it is one of \
         them, otherwise the newest of them. Pass `next_cursor` as `cursor` for the next page.",
    )
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "filter": {"type": "string", "description": "`owned` (default), `shared` or `all`."},
            "cursor": {"type": "string", "description": "The `next_cursor` of the previous page."},
            "limit": {"type": "integer", "description": "The page size; 1 to 200, default 50."},
        },
        "additionalProperties": false,
    }))
    .output_schema(page_schema())
    .annotations(ToolAnnotations::new(true, false, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", "/albums")
    .build()?;
    Ok([create, list, get, list_assets_tool()?, add_tool()?])
}

/// `photos_list_album_assets`.
fn list_assets_tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "list_album_assets",
        "List the photos of an album",
        "Lists the photos of one of the caller's albums in the album's sort, a page at a time. \
         It lists only photos the caller holds that are not in the trash and that they have not \
         hidden; a clip that belongs to a listed still is not an entry of its own. An album that \
         is unknown or not the caller's is `not-found`, whatever the reason. Pass `next_cursor` \
         as `cursor` for the next page.",
    )
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "The global album id, `stube:photos:album:<uuid>`."},
            "cursor": {"type": "string", "description": "The `next_cursor` of the previous page."},
            "limit": {"type": "integer", "description": "The page size; 1 to 200, default 50."},
        },
        "required": ["id"],
        "additionalProperties": false,
    }))
    .output_schema(asset_page_schema())
    .annotations(ToolAnnotations::new(true, false, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", "/albums/{id}/assets")
    .build()
}

/// `photos_add_to_album`.
fn add_tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "add_to_album",
        "Add photos to an album",
        "Adds photos to one of the caller's albums and says which it added and which it skipped \
         and why: `not-found` (missing, in the trash, hidden by the caller or not visible to \
         them, or a clip that belongs to a photo they hold), `forbidden` (visible but not in \
         their library) or `already-present`. 1 to 500 global asset ids; repeats count once. An \
         album that is unknown or not the caller's is `not-found`. Adding changes nothing about \
         who can see a photo, and adding a photo twice is the same as adding it once.",
    )
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "The global album id, `stube:photos:album:<uuid>`."},
            "assets": {
                "type": "array",
                "items": {"type": "string"},
                "description": "Global asset ids, `stube:photos:asset:<uuid>`, 1 to 500.",
            },
        },
        "required": ["id", "assets"],
        "additionalProperties": false,
    }))
    .output_schema(added_schema())
    // Idempotent in effect, not in its answer: a repeat is `already-present`. The host only
    // reserves `idempotency_key` so far; replaying the first answer waits on mcp-host 10.1
    // and 10.2.
    .annotations(ToolAnnotations::new(false, false, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("POST", "/albums/{id}/assets")
    .build()
}

/// The schema of a page, with the album entry inlined: a tool schema has no components to
/// resolve a `$ref` against.
fn page_schema() -> serde_json::Value {
    let mut root = serde_json::to_value(PhotosAlbumPage::schema()).unwrap_or_default();
    if let Some(items) = root.pointer_mut("/properties/items/items") {
        *items = serde_json::to_value(PhotosAlbumSummary::schema()).unwrap_or_default();
    }
    root
}

/// The schema of a page of photos, with the item inlined for the same reason.
fn asset_page_schema() -> serde_json::Value {
    let mut root = serde_json::to_value(PhotosAlbumAssetPage::schema()).unwrap_or_default();
    if let Some(items) = root.pointer_mut("/properties/items/items") {
        *items = serde_json::to_value(PhotosTimelineBucketItem::schema()).unwrap_or_default();
    }
    root
}

/// The schema of an add's answer, with the skipped entry and its reason inlined for the same
/// reason.
fn added_schema() -> serde_json::Value {
    let mut skipped = serde_json::to_value(PhotosSkippedAsset::schema()).unwrap_or_default();
    if let Some(reason) = skipped.pointer_mut("/properties/reason") {
        *reason = serde_json::to_value(PhotosSkipReason::schema()).unwrap_or_default();
    }
    let mut root = serde_json::to_value(PhotosAddedAssets::schema()).unwrap_or_default();
    if let Some(items) = root.pointer_mut("/properties/skipped/items") {
        *items = skipped;
    }
    root
}

/// Serves the album tools: the arguments are the REST body or path, the answer the REST body.
pub(crate) async fn call_tool(
    ctx: &ModuleCtx,
    tool: &dyn ToolCallCtx,
    action: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, Problem> {
    let album = match action {
        "create_album" => {
            let body = serde_json::to_vec(&args).map_err(|error| Problem::internal(&error))?;
            let new = NewAlbum::parse(&body)?;
            albums::create_album(ctx, tool.scope(), tool.principal(), new, None).await?
        }
        "list_albums" => {
            let query: AlbumsQuery = serde_json::from_value(args)
                .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
            let page = albums::list_albums(ctx, tool.scope(), tool.principal(), &query).await?;
            return serde_json::to_value(PhotosAlbumPage::from(page))
                .map_err(|error| Problem::internal(&error));
        }
        "list_album_assets" => {
            let id = album_id(&args)?;
            let page: PageRequest = serde_json::from_value(args)
                .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
            let page =
                album_listing::list_album_assets(ctx, tool.scope(), tool.principal(), id, &page)
                    .await?;
            return serde_json::to_value(PhotosAlbumAssetPage::from(page))
                .map_err(|error| Problem::internal(&error));
        }
        "add_to_album" => {
            let id = album_id(&args)?;
            let mut body = args;
            if let Some(map) = body.as_object_mut() {
                map.remove("id");
            }
            let body = serde_json::to_vec(&body).map_err(|error| Problem::internal(&error))?;
            let request = PhotosAddAssets::parse(&body)?;
            let added =
                album_items::add_assets(ctx, tool.scope(), tool.principal(), id, request, None)
                    .await?;
            return serde_json::to_value(added).map_err(|error| Problem::internal(&error));
        }
        "get_album" => {
            let id = album_id(&args)?;
            albums::get_album(ctx, tool.scope(), tool.principal(), id).await?
        }
        _ => return Err(Problem::core(CoreProblem::NotFound)),
    };
    serde_json::to_value(album).map_err(|error| Problem::internal(&error))
}

fn album_id(args: &serde_json::Value) -> Result<Uuid, Problem> {
    args.get("id")
        .and_then(serde_json::Value::as_str)
        .and_then(|id| id.parse::<stube_sdk::GlobalId>().ok())
        .filter(|id| id.module() == "photos" && id.type_name() == "album")
        .map(|id| id.uuid())
        .ok_or_else(|| Problem::validation([FieldError::new("/id", "not a photos album id")]))
}

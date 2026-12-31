//! `photos_create_album`, `photos_list_albums`, `photos_get_album`, `photos_update_album`,
//! `photos_list_album_assets`, `photos_add_to_album` and `photos_remove_from_album`
//! (photo-albums, owner-only phase): the
//! same services and the same authorization as `POST /albums`, `GET /albums`,
//! `GET /albums/{id}`, `PATCH /albums/{id}`, `GET /albums/{id}/assets` and
//! `POST /albums/{id}/assets` and `POST /albums/{id}/assets/remove`.

use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use stube_sdk::{ModuleCtx, PageRequest};
use uuid::Uuid;

use crate::album_edit::{self, PhotosUpdateAlbum};
use crate::album_items::{
    self, PhotosAddAssets, PhotosAddedAssets, PhotosRemoveAssets, PhotosRemoveSkipReason,
    PhotosRemoveSkipped, PhotosRemovedAssets, PhotosSkipReason, PhotosSkippedAsset,
};
use crate::album_listing;
use crate::albums::{self, Album, AlbumsQuery, NewAlbum, PhotosAlbumAudience, PhotosAlbumSummary};
use crate::albums_rest::{PhotosAlbumAssetPage, PhotosAlbumPage, PhotosAlbumTotals};
use crate::http::PhotosTimelineBucketItem;

/// The album tools.
pub(crate) fn tools() -> Result<[ToolSpec; 7], IncompleteTool> {
    let output = album_schema();
    let create = ToolSpec::builder(
        "create_album",
        "Create album",
        "Creates an album that only the caller can see and returns it. Guests, share-link \
         callers and callers without a household role are refused. The title is trimmed and \
         is 1 to 200 characters; the description is at most 2000. A repeated call creates another \
         album.",
    )
    .title_in("de", "Album anlegen")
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
        "Reads an album of the caller's own or shared with them. An album that is unknown or \
         neither is `not-found`, whatever the reason. The cover is a photo the caller may see.",
    ).title_in("de", "Album lesen")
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
        "Lists albums, newest change first, a page at a time. `filter` is `owned` (the default, \
         the caller's own), `shared` (albums others share with the caller) or `all`. In the \
         caller's own album `count` is the photos the caller holds that are not in the trash; \
         in a shared one it is the photos the caller may see. `cover` is the chosen cover while \
         it is one of those, otherwise the newest of them. Pass `next_cursor` as `cursor` for \
         the next page.",
    )
    .title_in("de", "Alben auflisten")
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
    Ok([
        create,
        list,
        get,
        update_tool()?,
        list_assets_tool()?,
        add_tool()?,
        remove_tool()?,
    ])
}

/// `photos_update_album`.
fn update_tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "update_album",
        "Edit an album",
        "Changes the title, description, sort and cover of one of the caller's albums and \
         returns it. `revision` is the album's revision as the caller last read it; if the album \
         has moved on the answer is `precondition-failed`, so read it again first. Name at \
         least one of `title` (trimmed, 1 to 200 characters), `description` (at most 2000; \
         empty clears it), `sort` and `cover` (a photo the album shows the caller, as \
         `stube:photos:asset:<uuid>`; `null` drops the chosen cover so the album shows its \
         newest photo again); one left out is kept. Values that all equal the stored ones \
         change nothing. Changing `sort` ends the paging cursors of the album's photos. An \
         album that is unknown or not the caller's is `not-found`.",
    ).title_in("de", "Album bearbeiten")
    // Only the shape is in the schema. The host checks a schema before the tool runs, so a
    // value keyword (`enum`, `minLength`, `maxLength`, `minimum`) would refuse a value before
    // the caller is authorized or the revision is compared; the service judges values, in the
    // same order as `PATCH` does.
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "album": {"type": "string", "description": "The global album id, `stube:photos:album:<uuid>`."},
            "revision": {"type": "integer", "description": "The album's `revision` as last read; the edit is refused if it has moved on."},
            "title": {"type": "string", "description": "1 to 200 characters, trimmed."},
            "description": {"type": "string", "description": "At most 2000 characters; empty clears it."},
            "sort": {"type": "string", "description": "One of `taken_desc`, `taken_asc` or `added_desc`."},
            "cover": {"type": ["string", "null"], "description": "A global photo id, `stube:photos:asset:<uuid>`, of a photo the album shows you; `null` drops the chosen cover; left out keeps it."},
        },
        "required": ["album", "revision"],
        "additionalProperties": false,
    }))
    .output_schema(album_schema())
    // Idempotent in effect: the same call again is `precondition-failed` once it has changed
    // the album, and changes nothing if it did not.
    .annotations(ToolAnnotations::new(false, false, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("PATCH", "/albums/{id}")
    .build()
}

/// `photos_list_album_assets`.
fn list_assets_tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "list_album_assets",
        "List the photos of an album",
        "Lists an album's photos in the album's sort, a page at a time. In the caller's own \
         album these are the photos they hold that are not in the trash and that they have not \
         hidden; in one shared with them, the photos they may see. A clip that belongs to a \
         listed still is not an entry of its own. An album that is unknown, or neither the \
         caller's nor shared with them, is `not-found`, whatever the reason. Pass `next_cursor` \
         as `cursor` for the next page. The first page also says in `totals` how many photos and \
         videos all pages hold and their first and last date. An item somebody else added since \
         the caller's last look has `new`; `totals.new` counts them and `totals.new_since` may \
         be passed back as `new_since` to count from the same look again.",
    ).title_in("de", "Fotos eines Albums auflisten")
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "The global album id, `stube:photos:album:<uuid>`."},
            "cursor": {"type": "string", "description": "The `next_cursor` of the previous page."},
            "limit": {"type": "integer", "description": "The page size; 1 to 200, default 50."},
            "new_since": {"type": "string", "description": "A `totals.new_since` of an earlier read."},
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
    ).title_in("de", "Fotos zu einem Album hinzufügen")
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

/// `photos_remove_from_album`.
fn remove_tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "remove_from_album",
        "Remove photos from an album",
        "Takes photos out of one of the caller's albums and says which it removed and which it \
         skipped. Only what the album shows the caller can be removed; any other id, whatever \
         the reason (in the trash, not in their library, hidden by them, a clip that belongs to \
         a photo they hold, or not in the album), is skipped as `not-found` and left as it is. \
         1 to 500 global asset ids; repeats count once. Removing a still also removes its paired \
         clip from the album. Only the album's membership changes: the photos stay in the \
         library, and nobody gains or loses access to one. An album that is unknown or not the \
         caller's is `not-found`. Adding the photos again undoes it.",
    ).title_in("de", "Fotos aus einem Album entfernen")
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "The global album id, `stube:photos:album:<uuid>`."},
            "assets": {
                "type": "array",
                "title": "photos",
                "items": {"type": "string"},
                "description": "Global asset ids, `stube:photos:asset:<uuid>`, 1 to 500.",
            },
        },
        "required": ["id", "assets"],
        "additionalProperties": false,
    }))
    .output_schema(removed_schema())
    // Destructive to the album's contents, idempotent in effect: a repeat is `not-found`. The
    // host only reserves `idempotency_key` so far, as for `photos_add_to_album`.
    .annotations(ToolAnnotations::new(false, true, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("POST", "/albums/{id}/assets/remove")
    .build()
}

/// The schema of one album, with its audience inlined: a tool schema has no components to
/// resolve a `$ref` against.
fn album_schema() -> serde_json::Value {
    let mut root = serde_json::to_value(Album::schema()).unwrap_or_default();
    if let Some(audience) = root.pointer_mut("/properties/audience/oneOf/0") {
        *audience = serde_json::to_value(PhotosAlbumAudience::schema()).unwrap_or_default();
    }
    root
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
    if let Some(totals) = root.pointer_mut("/properties/totals/oneOf/0") {
        *totals = serde_json::to_value(PhotosAlbumTotals::schema()).unwrap_or_default();
    }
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

/// The schema of a removal's answer, with the skipped entry and its reason inlined.
fn removed_schema() -> serde_json::Value {
    let mut skipped = serde_json::to_value(PhotosRemoveSkipped::schema()).unwrap_or_default();
    if let Some(reason) = skipped.pointer_mut("/properties/reason") {
        *reason = serde_json::to_value(PhotosRemoveSkipReason::schema()).unwrap_or_default();
    }
    let mut root = serde_json::to_value(PhotosRemovedAssets::schema()).unwrap_or_default();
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
            let id = album_id(&args, "id")?;
            let new_since = args
                .get("new_since")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            let page: PageRequest = serde_json::from_value(args)
                .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
            let page = album_listing::list_album_assets(
                ctx,
                tool.scope(),
                tool.principal(),
                id,
                &page,
                new_since.as_deref(),
            )
            .await?;
            return serde_json::to_value(PhotosAlbumAssetPage::from(page))
                .map_err(|error| Problem::internal(&error));
        }
        "add_to_album" => {
            let id = album_id(&args, "id")?;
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
        "remove_from_album" => {
            let id = album_id(&args, "id")?;
            let mut body = args;
            if let Some(map) = body.as_object_mut() {
                map.remove("id");
            }
            let body = serde_json::to_vec(&body).map_err(|error| Problem::internal(&error))?;
            let request = PhotosRemoveAssets::parse(&body)?;
            let removed =
                album_items::remove_assets(ctx, tool.scope(), tool.principal(), id, request, None)
                    .await?;
            return serde_json::to_value(removed).map_err(|error| Problem::internal(&error));
        }
        "get_album" => {
            let id = album_id(&args, "id")?;
            albums::get_album(ctx, tool.scope(), tool.principal(), id).await?
        }
        "update_album" => {
            let id = album_id(&args, "album")?;
            let revision = args
                .get("revision")
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(|| {
                    Problem::validation([FieldError::new("/revision", "an integer revision")])
                })?;
            let mut body = args;
            if let Some(map) = body.as_object_mut() {
                map.remove("album");
                map.remove("revision");
            }
            let body = serde_json::to_vec(&body).map_err(|error| Problem::internal(&error))?;
            let patch = PhotosUpdateAlbum::parse(&body)?;
            album_edit::update_album(
                ctx,
                tool.scope(),
                tool.principal(),
                id,
                album_edit::expecting(revision),
                patch,
                None,
            )
            .await?
        }
        _ => return Err(Problem::core(CoreProblem::NotFound)),
    };
    serde_json::to_value(album).map_err(|error| Problem::internal(&error))
}

fn album_id(args: &serde_json::Value, name: &str) -> Result<Uuid, Problem> {
    args.get(name)
        .and_then(serde_json::Value::as_str)
        .and_then(|id| id.parse::<stube_sdk::GlobalId>().ok())
        .filter(|id| id.module() == "photos" && id.type_name() == "album")
        .map(|id| id.uuid())
        .ok_or_else(|| {
            Problem::validation([FieldError::new(format!("/{name}"), "not a photos album id")])
        })
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_tool_schema_refers_to_a_component() {
        for tool in super::tools().unwrap() {
            let schemas = format!("{}{}", tool.input_schema, tool.output_schema);
            assert!(!schemas.contains("$ref"), "{}: {schemas}", tool.action);
        }
    }

    /// The question before a removal calls the listed objects what the schema calls them.
    #[test]
    fn removal_names_its_list() {
        let tool = super::remove_tool().unwrap();
        assert_eq!(tool.input_schema["properties"]["assets"]["title"], "photos");
    }
}

//! Reading one asset (photos design D7, D8): the service `GET /assets/{id}` calls, and
//! that `photos_get_asset` will call, so both surfaces share one authorization path.

use base64::Engine as _;
use serde::Serialize;
use stube_sdk::authz::{Authz, ObjectRef, SubjectRef};
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::Components;
use stube_sdk::principal::{Principal, PrincipalKind};
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{Language, ModuleCtx};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use utoipa::ToSchema;
use uuid::Uuid;

pub(crate) mod link;

use crate::http::{check_hidden_access, config};
use crate::motion;

/// One asset as its reader may see it. Fields a caller may not see are absent, not null.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosAsset {
    /// The global asset id, `stube:photos:asset:<uuid>`.
    id: String,
    /// `photo` or `video`.
    kind: String,
    media_type: String,
    size: i64,
    /// The file's name, or one made from the capture time for a reader without the file.
    file_name: String,
    /// `pending`, `ready` or `failed`.
    state: String,
    /// Pixel size as displayed, after orientation.
    width: Option<i32>,
    height: Option<i32>,
    duration_ms: Option<i32>,
    /// The wall clock of the capture; the timeline orders by it.
    taken_local: String,
    /// The capture instant as RFC 3339; with an unknown offset the wall clock counts as UTC.
    taken_at: String,
    tz_offset_min: Option<i16>,
    camera: PhotosAssetCamera,
    description: Option<String>,
    rating: Option<i16>,
    /// Counts every change to the asset's own metadata.
    revision: i64,
    /// A base64 `ThumbHash` for a blurred placeholder.
    thumbhash: Option<String>,
    /// True when `GET /assets/{id}/motion` would serve this caller the Live Photo's clip.
    has_motion: bool,
    sources: PhotosAssetSources,
    /// The caller's own flags.
    account_state: PhotosAssetAccountState,
    #[serde(skip_serializing_if = "Option::is_none")]
    location: Option<PhotosAssetLocation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    place: Option<PhotosAssetPlace>,
    /// Files identity of the bytes; only for callers who hold `library` on the asset.
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<PhotosAssetSource>,
    /// Only for callers who hold `library` on the asset.
    #[serde(skip_serializing_if = "Option::is_none")]
    file_path: Option<String>,
    /// Only for callers who hold `library` on the asset.
    #[serde(skip_serializing_if = "Option::is_none")]
    folder_path: Option<String>,
    /// Whether any other person, or anyone with a link, can see it: through its file or folder,
    /// an album or a share of its own. It does not say who. Only for a copy that Stube stores
    /// in the caller's own home space.
    #[serde(skip_serializing_if = "Option::is_none")]
    seen_by_others: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosAssetCamera {
    make: Option<String>,
    model: Option<String>,
    lens: Option<String>,
    f_number: Option<f32>,
    exposure_s: Option<f32>,
    iso: Option<i32>,
    focal_mm: Option<f32>,
}

/// Where each value comes from.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosAssetSources {
    /// What decided the capture time, such as `exif`, `filename` or `override`.
    taken: String,
    /// `override` when a member set the description; absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    /// `override` when a member set or cleared the location; absent otherwise or for
    /// share-link principals.
    #[serde(skip_serializing_if = "Option::is_none")]
    location: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosAssetAccountState {
    favourite: bool,
    archived: bool,
    hidden: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosAssetLocation {
    latitude: f64,
    longitude: f64,
    altitude: Option<f32>,
}

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosAssetPlace {
    /// In the language of the reader, as the region and the country's name; a tool gets English.
    city: Option<String>,
    region: Option<String>,
    /// The ISO 3166-1 alpha-2 code.
    country: Option<String>,
    /// The name of the country, for people to read; absent when the data has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    country_name: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosAssetSource {
    /// The global id of the Files file, `stube:files:file:<uuid>`.
    file: String,
}

/// The `OpenAPI` components `PhotosAsset` and its parts need, for the route's schema.
pub(crate) fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in [
        ("PhotosAsset", PhotosAsset::schema()),
        // What the same read answers a share link.
        ("PhotosLinkAsset", link::PhotosLinkAsset::schema()),
        ("PhotosAssetCamera", PhotosAssetCamera::schema()),
        ("PhotosAssetSources", PhotosAssetSources::schema()),
        ("PhotosAssetAccountState", PhotosAssetAccountState::schema()),
        ("PhotosAssetLocation", PhotosAssetLocation::schema()),
        ("PhotosAssetPlace", PhotosAssetPlace::schema()),
        ("PhotosAssetSource", PhotosAssetSource::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

/// `photos_get_asset`: the same read as `GET /assets/{id}`, over the same service.
pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "get_asset",
        "Get asset",
        "Reads one photo or video's metadata as the caller may see it: capture time, camera, \
         location, the caller's own flags and, for callers who may open the file in Files, its \
         path. For a copy in the caller's own home space it says whether anyone else can see it. Share-link callers never get location or Files data.",
    ).title_in("de", "Foto oder Video lesen")
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "The global asset id, `stube:photos:asset:<uuid>`."},
            "include_hidden": {
                "type": "boolean",
                "description": "Allow a hidden asset after recent authentication; defaults to false.",
            },
        },
        "required": ["id"],
        "additionalProperties": false,
    }))
    .output_schema(output_schema())
    .annotations(ToolAnnotations::new(true, false, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", "/assets/{id}")
    .build()
}

/// The schema of [`PhotosAsset`] for its tool.
fn output_schema() -> serde_json::Value {
    let mut parts = components();
    parts.schemas.remove("PhotosLinkAsset");
    self_contained("PhotosAsset", parts)
}

/// The schema `name` of `parts` as one document, the other parts under `$defs`.
pub(crate) fn self_contained(name: &str, parts: Components) -> serde_json::Value {
    fn local(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                if let Some(serde_json::Value::String(reference)) = map.get_mut("$ref")
                    && let Some(name) = reference.strip_prefix("#/components/schemas/")
                {
                    *reference = format!("#/$defs/{name}");
                }
                map.values_mut().for_each(local);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(local),
            _ => {}
        }
    }
    let mut defs = serde_json::to_value(parts.schemas).unwrap_or_default();
    let mut root = defs
        .as_object_mut()
        .and_then(|defs| defs.remove(name))
        .unwrap_or_default();
    if let Some(root) = root.as_object_mut() {
        root.insert("$defs".to_owned(), defs);
    }
    local(&mut root);
    root
}

/// Serves the module's tools: `get_asset`, else `not-found`.
pub(crate) async fn call_tool(
    ctx: &ModuleCtx,
    tool: &dyn ToolCallCtx,
    action: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, Problem> {
    if action != "get_asset" {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let invalid = || Problem::validation([FieldError::new("/id", "not a photos asset id")]);
    let id = args
        .get("id")
        .and_then(serde_json::Value::as_str)
        .and_then(|id| id.parse::<stube_sdk::GlobalId>().ok())
        .filter(|id| id.module() == "photos" && id.type_name() == "asset")
        .ok_or_else(invalid)?;
    let include_hidden = args
        .get("include_hidden")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let asset = get_asset(
        ctx,
        tool.scope(),
        tool.principal(),
        id.uuid(),
        include_hidden,
        // A tool gets English, as it does in notices.
        Language::English,
    )
    .await?;
    serde_json::to_value(asset).map_err(|error| Problem::internal(&error))
}

#[derive(sqlx::FromRow)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one flag per column of the row"
)]
struct AssetRow {
    file_id: Uuid,
    file_etag: Option<String>,
    kind: String,
    media_type: String,
    size: i64,
    file_name: String,
    folder_path: String,
    state: String,
    width: Option<i32>,
    height: Option<i32>,
    duration_ms: Option<i32>,
    taken_local: time::PrimitiveDateTime,
    taken_at: OffsetDateTime,
    tz_offset_min: Option<i16>,
    taken_source: String,
    latitude: Option<f64>,
    longitude: Option<f64>,
    altitude: Option<f32>,
    place_city: Option<String>,
    place_region: Option<String>,
    place_country: Option<String>,
    place_geoname: Option<i32>,
    camera_make: Option<String>,
    camera_model: Option<String>,
    lens: Option<String>,
    f_number: Option<f32>,
    exposure_s: Option<f32>,
    iso: Option<i32>,
    focal_mm: Option<f32>,
    description: Option<String>,
    rating: Option<i16>,
    revision: i64,
    thumbhash: Option<Vec<u8>>,
    motion_of: Option<Uuid>,
    favourite: bool,
    archived: bool,
    hidden: bool,
    description_source: Option<String>,
    location_source: Option<String>,
    at_home: bool,
}

/// The library asset `id` the caller may see, with the transaction it was read in: `view`
/// on the asset, a live row (not trashed) and the hidden gate. Every refusal that could
/// reveal the asset's existence is the same `404`. A paired Live Photo clip is a library
/// item only for a caller who cannot view its live still; for the others `/motion` reaches it.
async fn visible_asset(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
    include_hidden: bool,
) -> Result<(HouseholdTx, AssetRow), Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let config = config(ctx)?;
    let authz = ctx.authz()?;
    let mut tx = ctx.begin(scope).await?;
    let object = ObjectRef::new("photos/asset", id);
    if !authz.check(&mut tx, principal, "view", &object).await? {
        return Err(not_found());
    }
    let row = sqlx::query_as::<_, AssetRow>(
        "SELECT a.file_id, a.file_etag, a.kind, a.media_type, a.size, a.file_name, a.folder_path, \
           a.state, \
           a.width, a.height, a.duration_ms, a.taken_local, a.taken_at, a.tz_offset_min, \
           a.taken_source, a.latitude, a.longitude, a.altitude, a.place_city, a.place_region, \
           a.place_country, a.place_geoname, a.camera_make, a.camera_model, a.lens, a.f_number, a.exposure_s, \
           a.iso, a.focal_mm, a.description, a.rating, a.revision, a.thumbhash, a.motion_of, \
           COALESCE(s.favourite, false) AS favourite, COALESCE(s.archived, false) AS archived, \
           COALESCE(s.hidden, false) AS hidden, \
           CASE WHEN o.description IS NOT NULL THEN 'override' END AS description_source, \
           CASE WHEN o.latitude IS NOT NULL OR o.location_cleared THEN 'override' END AS location_source, \
           a.origin = 'managed' AND EXISTS (SELECT 1 FROM m_photos.home_spaces h \
             WHERE h.household_id = a.household_id AND h.space_id = a.space_id \
               AND h.account_id = $3) AS at_home \
         FROM m_photos.assets a \
         LEFT JOIN m_photos.asset_account_state s \
           ON s.household_id = a.household_id AND s.asset_id = a.id AND s.account_id = $3 \
         LEFT JOIN m_photos.asset_overrides o \
           ON o.household_id = a.household_id AND o.asset_id = a.id \
         WHERE a.household_id = $1 AND a.id = $2 \
           AND a.trashed_at IS NULL",
    )
    .bind(tx.household())
    .bind(id)
    .bind(principal.account_id().map(|account| account.uuid()))
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(not_found)?;
    if let Some(still) = row.motion_of
        && still_withholds(&mut tx, authz, principal, still, id).await?
    {
        return Err(not_found());
    }
    check_hidden_access(principal, row.hidden, include_hidden, config.hidden_reauth)?;
    Ok((tx, row))
}

/// A transaction in which the caller sees the asset `id`; see [`visible_asset`].
pub(crate) async fn open_visible(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
    include_hidden: bool,
) -> Result<HouseholdTx, Problem> {
    let (tx, _) = visible_asset(ctx, scope, principal, id, include_hidden).await?;
    Ok(tx)
}

/// Whether `still` withholds `clip` from the caller: the still is live, its pair with the
/// clip still holds (see `pair_holds!`) and the caller may view it. Otherwise the caller
/// sees the clip as an ordinary video.
pub(crate) async fn still_withholds(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    still: Uuid,
    clip: Uuid,
) -> Result<bool, Problem> {
    let holds: bool = sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM m_photos.assets still \
         JOIN m_photos.assets clip ON clip.household_id = still.household_id AND clip.id = $3 \
         WHERE still.household_id = $1 AND still.id = $2 AND still.trashed_at IS NULL AND ",
        crate::timeline::pair_holds!("clip", "still"),
        ")"
    ))
    .bind(tx.household())
    .bind(still)
    .bind(clip)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(holds
        && authz
            .check(
                tx,
                principal,
                "view",
                &ObjectRef::new("photos/asset", still),
            )
            .await?)
}

/// The asset `id` as the caller may see it; see [`visible_asset`] for the refusals.
pub(crate) async fn get_asset(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
    include_hidden: bool,
    language: Language,
) -> Result<PhotosAsset, Problem> {
    // A link has its own answer, [`link::get_link_asset`].
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let (mut tx, row) = visible_asset(ctx, scope, principal, id, include_hidden).await?;
    let library = ctx
        .authz()?
        .check(
            &mut tx,
            principal,
            "library",
            &ObjectRef::new("photos/asset", id),
        )
        .await?;
    let has_motion = can_play_motion(ctx, &mut tx, principal, id, &row).await?;
    let seen_by_others = if library && row.at_home {
        Some(seen_by_others(ctx.authz()?, &mut tx, principal, id).await?)
    } else {
        None
    };
    tx.commit().await?;
    let mut asset = view(id, row, library, has_motion, language)?;
    asset.seen_by_others = seen_by_others;
    Ok(asset)
}

/// Whether anyone but the caller, a link included, may view the asset.
async fn seen_by_others(
    authz: &dyn Authz,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<bool, Problem> {
    let own = principal
        .account_id()
        .map(|account| SubjectRef::new("core/account", account.uuid()));
    let viewers = authz
        .list_subjects(tx, &ObjectRef::new("photos/asset", id), "view")
        .await?;
    Ok(viewers.iter().any(|viewer| Some(viewer) != own.as_ref()))
}

/// Whether `/motion` would serve `still` (read as `row`) to the caller: one clip query and
/// one view check on the clip it finds.
async fn can_play_motion(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    still: Uuid,
    row: &AssetRow,
) -> Result<bool, Problem> {
    if row.kind != "photo" {
        return Ok(false);
    }
    let account = principal.account_id().map(|account| account.uuid());
    let Some((_, clip)) = motion::playable_clips(tx, account, &[still])
        .await?
        .into_iter()
        .next()
    else {
        return Ok(false);
    };
    Ok(ctx
        .authz()?
        .check(tx, principal, "view", &ObjectRef::new("photos/asset", clip))
        .await?)
}

/// The file behind an asset the caller may see, as the stored version it was extracted from.
pub(crate) struct OriginalSource {
    pub(crate) file: Uuid,
    /// The strong entity tag of the extracted version; the bytes must still carry it.
    pub(crate) etag: Option<String>,
    /// The name to download it as: the file's own only for someone who holds it.
    pub(crate) name: String,
    /// When it was taken, for the time of its entry in an archive.
    pub(crate) taken_at: OffsetDateTime,
}

/// The file of asset `id` for a caller who may see it, under the rules of [`visible_asset`].
pub(crate) async fn original_source(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
    include_hidden: bool,
) -> Result<OriginalSource, Problem> {
    let (mut tx, row) = visible_asset(ctx, scope, principal, id, include_hidden).await?;
    let library = ctx
        .authz()?
        .check(
            &mut tx,
            principal,
            "library",
            &ObjectRef::new("photos/asset", id),
        )
        .await?;
    tx.rollback().await?;
    let name = if library {
        row.file_name
    } else {
        download_name(row.taken_local, &row.file_name)
    };
    Ok(OriginalSource {
        file: row.file_id,
        etag: row.file_etag,
        name,
        taken_at: row.taken_at,
    })
}

/// `YYYY-MM-DD_HHMMSS.ext`, the name of a photo for someone who may see it but not know what
/// its owner called it. The extension is kept only when it is plainly one.
fn download_name(taken: time::PrimitiveDateTime, file_name: &str) -> String {
    let stem = format!(
        "{:04}-{:02}-{:02}_{:02}{:02}{:02}",
        taken.year(),
        u8::from(taken.month()),
        taken.day(),
        taken.hour(),
        taken.minute(),
        taken.second()
    );
    match plain_extension(file_name) {
        Some(extension) => format!("{stem}.{}", extension.to_ascii_lowercase()),
        None => stem,
    }
}

/// The extension of `file_name` when it is plainly one: 1 to 8 ASCII letters or digits after the
/// last dot. Anything else may be a piece of the owner's file name.
pub(crate) fn plain_extension(file_name: &str) -> Option<&str> {
    let (_, extension) = file_name.rsplit_once('.')?;
    ((1..=8).contains(&extension.len())
        && extension.bytes().all(|byte| byte.is_ascii_alphanumeric()))
    .then_some(extension)
}

/// A stored place as the reader is told it; nothing when it has no part.
pub(crate) fn place_of(
    stored: crate::place::Stored,
    language: Language,
) -> Option<PhotosAssetPlace> {
    if stored.city.is_none() && stored.region.is_none() && stored.country.is_none() {
        return None;
    }
    let country = stored.country.clone();
    let (city, region, country_name) = crate::place::said_in(stored, language);
    Some(PhotosAssetPlace {
        city,
        region,
        country,
        country_name,
    })
}

fn view(
    id: Uuid,
    row: AssetRow,
    library: bool,
    has_motion: bool,
    language: Language,
) -> Result<PhotosAsset, Problem> {
    let global = |module, kind, id| {
        stube_sdk::GlobalId::from_parts(module, kind, id)
            .map(|global| global.to_string())
            .map_err(|error| Problem::internal(&error))
    };
    let location = match (row.latitude, row.longitude) {
        (Some(latitude), Some(longitude)) => Some(PhotosAssetLocation {
            latitude,
            longitude,
            altitude: row.altitude,
        }),
        _ => None,
    };
    let place = place_of(
        crate::place::Stored {
            city: row.place_city,
            region: row.place_region,
            country: row.place_country,
            geoname: row.place_geoname,
        },
        language,
    );
    let file_path = library.then(|| {
        if row.folder_path.is_empty() {
            row.file_name.clone()
        } else {
            format!("{}/{}", row.folder_path, row.file_name)
        }
    });
    let source = if library {
        Some(PhotosAssetSource {
            file: global("files", "file", row.file_id)?,
        })
    } else {
        None
    };
    // Whoever does not have the file, an album viewer for one, is not told its name.
    let file_name = if library {
        row.file_name
    } else {
        download_name(row.taken_local, &row.file_name)
    };
    Ok(PhotosAsset {
        id: global("photos", "asset", id)?,
        kind: row.kind,
        media_type: row.media_type,
        size: row.size,
        file_name,
        state: row.state,
        width: row.width,
        height: row.height,
        duration_ms: row.duration_ms,
        taken_local: crate::meta::wall_clock_text(row.taken_local),
        taken_at: row
            .taken_at
            .format(&Rfc3339)
            .map_err(|error| Problem::internal(&error))?,
        tz_offset_min: row.tz_offset_min,
        camera: PhotosAssetCamera {
            make: row.camera_make,
            model: row.camera_model,
            lens: row.lens,
            f_number: row.f_number,
            exposure_s: row.exposure_s,
            iso: row.iso,
            focal_mm: row.focal_mm,
        },
        description: row.description,
        rating: row.rating,
        revision: row.revision,
        thumbhash: row
            .thumbhash
            .map(|hash| base64::engine::general_purpose::STANDARD.encode(hash)),
        has_motion,
        sources: PhotosAssetSources {
            taken: row.taken_source,
            description: row.description_source,
            location: row.location_source,
        },
        account_state: PhotosAssetAccountState {
            favourite: row.favourite,
            archived: row.archived,
            hidden: row.hidden,
        },
        location,
        place,
        file_path,
        folder_path: library.then_some(row.folder_path),
        source,
        seen_by_others: None,
    })
}

#[cfg(test)]
mod tests {
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::principal::Jti;
    use stube_sdk::{HouseholdId, Principal};
    use uuid::Uuid;

    use crate::http::tests::{
        account, assert_problem, asset, gateway_app, get_with_auth, live_photo,
    };
    use crate::test_support::{begin, engine, household, member, migrated};

    type Response = (http::StatusCode, http::HeaderMap, serde_json::Value);

    async fn read(app: &axum::Router, id: impl std::fmt::Display, query: &str) -> Response {
        get_with_auth(
            app,
            &format!("/api/photos/v1/assets/{id}{query}"),
            None,
            Some("timeline-test"),
        )
        .await
    }

    fn assert_not_found(response: &Response, why: &str) {
        assert_eq!(
            response.0,
            http::StatusCode::NOT_FOUND,
            "{why}: {}",
            response.2
        );
        assert_eq!(response.2["type"], "urn:stube:problem:not-found", "{why}");
    }

    fn assert_absent(body: &serde_json::Value, fields: &[&str]) {
        for field in fields {
            assert!(body.get(field).is_none(), "{field} must be absent: {body}");
        }
    }

    const FILES_FIELDS: [&str; 3] = ["source", "file_path", "folder_path"];

    /// An asset of `owner`'s with a location, a camera and a place.
    async fn located_asset(db: &stube_db::Db, home: HouseholdId, owner: &Principal) -> Uuid {
        let mut tx = begin(db, home).await;
        let id = asset(&mut tx, owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        sqlx::query(
            "UPDATE m_photos.assets SET latitude = 48.1, longitude = 11.5, altitude = 520, \
             place_city = 'Munich', place_country = 'DE', camera_make = 'Pixel', \
             camera_model = '8', f_number = 1.8, iso = 100, tz_offset_min = 120, \
             description = 'Marienplatz', rating = 4, content_identifier = 'secret-id', \
             content_blake3 = decode(repeat('ab', 32), 'hex'), file_etag = '\"etag\"' \
             WHERE id = $1",
        )
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.asset_overrides (household_id, asset_id, description, \
             latitude, longitude, updated_by) \
             VALUES (core.current_household(), $1, 'Marienplatz', 48.1, 11.5, $1)",
        )
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// A viewer link for `asset`, and the principal redeeming it.
    async fn link_to(
        db: &stube_db::Db,
        home: HouseholdId,
        owner: &Principal,
        asset: Uuid,
    ) -> Principal {
        let link = Uuid::now_v7();
        let mut tx = db.instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
             token_hash, expires_at, created_by) VALUES ($1, $2, 'photos/asset', $3, 'viewer', \
             $4, now() + interval '1 day', $1)",
        )
        .bind(link)
        .bind(home)
        .bind(asset)
        .bind(vec![7_u8; 32])
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut tx = begin(db, home).await;
        let grant = TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("photos/asset", asset),
            "viewer",
            SubjectRef::new("core/link", link),
        ));
        engine().write(&mut tx, owner, &[grant], &[]).await.unwrap();
        tx.commit().await.unwrap();
        Principal::mint_link(
            stube_sdk::GlobalId::from_parts("core", "link", link).unwrap(),
            home,
            Jti::new("link"),
            ["core:read", "photos:read"].into_iter().collect(),
        )
    }

    async fn hide(db: &stube_db::Db, home: HouseholdId, owner: &Principal, id: Uuid) {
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
    async fn the_place_names_its_country_for_people_and_keeps_the_code() {
        let db = migrated().await;
        let home = household(db.db(), "Place read").await;
        let owner = member(db.db(), home, "owner").await;
        let id = located_asset(db.db(), home, &owner).await;
        let app = gateway_app(db.db(), owner);

        // Stored by an older server, without the id of its place: the code stands alone.
        let (_, _, body) = read(&app, id, "").await;
        assert_eq!(body["place"]["country"], "DE");
        assert!(body["place"].get("country_name").is_none(), "{body}");

        let mut tx = begin(db.db(), home).await;
        sqlx::query("UPDATE m_photos.assets SET place_geoname = 2867714 WHERE id = $1")
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let (_, _, body) = read(&app, id, "").await;
        assert_eq!(body["place"]["country"], "DE");
        assert_eq!(body["place"]["country_name"], "Germany");

        // The reader's language names it, the code stays, and a cache keeps the two apart.
        let request = http::Request::get(format!("/api/photos/v1/assets/{id}"))
            .header("authorization", "Bearer timeline-test")
            .header("accept-language", "de-AT,en;q=0.5")
            .body(axum::body::Body::empty())
            .unwrap();
        let response = tower::ServiceExt::oneshot(app.clone(), request)
            .await
            .unwrap();
        assert_eq!(response.headers()["vary"], "accept-language");
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["place"]["country"], "DE");
        assert_eq!(body["place"]["country_name"], "Deutschland");
        assert_eq!(body["place"]["city"], "München");

        // A photo beside a border has a city and no country, so no country name either.
        let mut tx = begin(db.db(), home).await;
        sqlx::query("UPDATE m_photos.assets SET place_country = NULL WHERE id = $1")
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let (_, _, body) = read(&app, id, "").await;
        assert!(body["place"].get("country_name").is_none(), "{body}");
    }

    #[tokio::test]
    async fn owner_reads_asset() {
        let db = migrated().await;
        let home = household(db.db(), "Asset read").await;
        let owner = member(db.db(), home, "owner").await;
        let other = member(db.db(), home, "member").await;
        let id = located_asset(db.db(), home, &owner).await;
        let mut tx = begin(db.db(), home).await;
        for (account, sql) in [
            (
                &owner,
                "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, \
                 favourite) VALUES (core.current_household(), $1, $2, true)",
            ),
            (
                &other,
                "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, \
                 archived) VALUES (core.current_household(), $1, $2, true)",
            ),
        ] {
            sqlx::query(sql)
                .bind(id)
                .bind(account.account_id().unwrap().uuid())
                .execute(tx.conn())
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
        let app = gateway_app(db.db(), owner);

        let (status, _, body) = read(&app, id, "").await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body["id"], format!("stube:photos:asset:{id}"));
        assert_eq!(body["kind"], "photo");
        assert_eq!(body["state"], "ready");
        assert_eq!(body["file_name"], "a.jpg");
        assert_eq!(body["taken_local"], "2026-07-12 10:00:00.0");
        assert_eq!(body["taken_at"], "2026-07-12T10:00:00Z");
        assert_eq!(body["tz_offset_min"], 120);
        assert_eq!(body["camera"]["make"], "Pixel");
        assert_eq!(body["camera"]["f_number"], 1.8);
        assert_eq!(body["camera"]["lens"], serde_json::Value::Null);
        assert_eq!(body["location"]["latitude"], 48.1);
        assert_eq!(body["location"]["altitude"], 520.0);
        assert_eq!(body["place"]["city"], "Munich");
        assert_eq!(body["description"], "Marienplatz");
        assert_eq!(body["thumbhash"], "AQID");
        assert_eq!(body["sources"]["taken"], "mtime");
        assert_eq!(body["sources"]["description"], "override");
        assert_eq!(body["sources"]["location"], "override");
        assert!(
            body["source"]["file"]
                .as_str()
                .unwrap()
                .starts_with("stube:files:file:")
        );
        assert_eq!(body["file_path"], "Photos/a.jpg");
        assert_eq!(body["folder_path"], "Photos");
        assert_eq!(body["account_state"]["favourite"], true);
        assert_eq!(
            body["account_state"]["archived"], false,
            "another account's flag"
        );
        assert_absent(
            &body,
            &[
                "content_identifier",
                "content_blake3",
                "file_etag",
                "content_version",
                "space_id",
                "motion_of",
                "error_code",
            ],
        );
    }

    #[tokio::test]
    async fn invisible_asset_is_404_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Asset invisible").await;
        let owner = member(db.db(), home, "owner").await;
        let stranger = member(db.db(), home, "member").await;
        let id = located_asset(db.db(), home, &owner).await;

        assert_not_found(
            &read(&gateway_app(db.db(), stranger), id, "").await,
            "member without access",
        );
    }

    #[tokio::test]
    async fn denied_reads_are_404_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Asset denied").await;
        let owner = member(db.db(), home, "owner").await;
        let id = located_asset(db.db(), home, &owner).await;
        let trashed = located_asset(db.db(), home, &owner).await;
        let mut tx = begin(db.db(), home).await;
        sqlx::query("UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1")
            .bind(trashed)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let (still, clip, _) = live_photo(db.db(), home, &owner).await;
        let elsewhere = household(db.db(), "Asset elsewhere").await;
        let outsider = member(db.db(), elsewhere, "owner").await;
        let own = gateway_app(db.db(), owner);

        assert_eq!(read(&own, id, "").await.0, http::StatusCode::OK);
        assert_eq!(read(&own, still, "").await.0, http::StatusCode::OK);
        assert_not_found(
            &read(&gateway_app(db.db(), outsider), id, "").await,
            "other household",
        );
        assert_not_found(&read(&own, Uuid::now_v7(), "").await, "unknown asset");
        assert_not_found(&read(&own, trashed, "").await, "trashed asset");
        assert_not_found(&read(&own, clip, "").await, "paired Live Photo clip");
    }

    #[tokio::test]
    async fn hidden_asset_is_404_without_flag() {
        let db = migrated().await;
        let home = household(db.db(), "Asset hidden").await;
        let owner = member(db.db(), home, "owner").await;
        let id = located_asset(db.db(), home, &owner).await;
        hide(db.db(), home, &owner, id).await;

        assert_not_found(
            &read(&gateway_app(db.db(), owner), id, "").await,
            "hidden without the flag",
        );
    }

    #[tokio::test]
    async fn hidden_asset_with_flag_needs_step_up() {
        let db = migrated().await;
        let home = household(db.db(), "Asset step-up").await;
        let owner = member(db.db(), home, "owner").await;
        let id = located_asset(db.db(), home, &owner).await;
        hide(db.db(), home, &owner, id).await;
        let stale = owner.with_auth_time(time::OffsetDateTime::now_utc() - time::Duration::days(1));

        let response = read(&gateway_app(db.db(), stale), id, "?include_hidden=true").await;

        assert_problem(
            &response,
            http::StatusCode::UNAUTHORIZED,
            "urn:stube:problem:step-up-required",
        );
        assert!(response.1.contains_key(http::header::WWW_AUTHENTICATE));
    }

    #[tokio::test]
    async fn hidden_asset_with_flag_and_recent_auth_reads() {
        let db = migrated().await;
        let home = household(db.db(), "Asset recent").await;
        let owner = member(db.db(), home, "owner").await;
        let id = located_asset(db.db(), home, &owner).await;
        hide(db.db(), home, &owner, id).await;
        let fresh = owner.with_auth_time(time::OffsetDateTime::now_utc());

        let (status, _, body) =
            read(&gateway_app(db.db(), fresh), id, "?include_hidden=true").await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_eq!(body["account_state"]["hidden"], true);
    }

    #[tokio::test]
    async fn link_principal_gets_only_what_the_picture_needs() {
        let db = migrated().await;
        let home = household(db.db(), "Asset link").await;
        let owner = member(db.db(), home, "owner").await;
        let id = located_asset(db.db(), home, &owner).await;
        let link = link_to(db.db(), home, &owner, id).await;

        let (status, _, body) = read(&gateway_app(db.db(), link), id, "").await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        let fields: Vec<&String> = body.as_object().unwrap().keys().collect();
        assert_eq!(fields, ["height", "id", "kind", "state", "width"], "{body}");
    }

    #[tokio::test]
    async fn has_motion_is_false_for_a_link_principal() {
        let db = migrated().await;
        let home = household(db.db(), "Asset link motion").await;
        let owner = member(db.db(), home, "owner").await;
        let (still, clip, _) = live_photo(db.db(), home, &owner).await;
        let link = link_to(db.db(), home, &owner, still).await;
        let mut tx = begin(db.db(), home).await;
        let grant = TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("photos/asset", clip),
            "viewer",
            SubjectRef::new("core/link", link.link_id().unwrap().uuid()),
        ));
        engine()
            .write(&mut tx, &owner, &[grant], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let (_, _, as_link) = read(&gateway_app(db.db(), link), still, "").await;
        let (_, _, as_owner) = read(&gateway_app(db.db(), owner), still, "").await;

        assert!(as_link.get("has_motion").is_none(), "{as_link}");
        assert_eq!(as_owner["has_motion"], true, "{as_owner}");
    }

    #[tokio::test]
    async fn link_principal_other_asset_is_404_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Asset link other").await;
        let owner = member(db.db(), home, "owner").await;
        let shared = located_asset(db.db(), home, &owner).await;
        let other = located_asset(db.db(), home, &owner).await;
        let link = link_to(db.db(), home, &owner, shared).await;

        assert_not_found(
            &read(&gateway_app(db.db(), link), other, "").await,
            "another asset through a single-asset link",
        );
    }

    #[tokio::test]
    async fn album_viewer_gets_no_source_file_or_path() {
        let db = migrated().await;
        let home = household(db.db(), "Asset share").await;
        let owner = member(db.db(), home, "owner").await;
        let sharee = member(db.db(), home, "member").await;
        let id = located_asset(db.db(), home, &owner).await;
        let mut tx = begin(db.db(), home).await;
        let view = crate::test_support::through_album(id, &sharee);
        engine().write(&mut tx, &owner, &view, &[]).await.unwrap();
        tx.commit().await.unwrap();

        let (status, _, body) = read(&gateway_app(db.db(), sharee), id, "").await;

        assert_eq!(status, http::StatusCode::OK, "{body}");
        assert_absent(&body, &FILES_FIELDS);
        // Seeing a photo without holding it does not tell the viewer its file's name.
        assert_ne!(body["file_name"], "a.jpg");
        assert_eq!(
            body["location"]["latitude"], 48.1,
            "a member keeps the location"
        );
    }

    /// A located asset in the home space of `owner`, and its file.
    async fn asset_at_home(
        db: &stube_db::Db,
        home: HouseholdId,
        owner: &Principal,
    ) -> (Uuid, Uuid) {
        let id = located_asset(db, home, owner).await;
        let mut tx = begin(db, home).await;
        let file = sqlx::query_scalar(
            "UPDATE m_photos.assets SET space_id = id WHERE id = $1 RETURNING file_id",
        )
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.home_spaces (household_id, space_id, account_id) \
             VALUES (core.current_household(), $1, $2)",
        )
        .bind(id)
        .bind(owner.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (id, file)
    }

    async fn write(
        db: &stube_db::Db,
        home: HouseholdId,
        actor: &Principal,
        tuples: Vec<(ObjectRef, &str, SubjectRef)>,
    ) {
        let add: Vec<_> = tuples
            .into_iter()
            .map(|(object, relation, subject)| {
                TupleWrite::permanent(TupleKey::new(object, relation, subject))
            })
            .collect();
        let mut tx = begin(db, home).await;
        engine().write(&mut tx, actor, &add, &[]).await.unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn seen_by_others_tells_the_owner_of_every_kind_of_share() {
        let db = migrated().await;
        let home = household(db.db(), "Asset seen").await;
        let owner = member(db.db(), home, "member").await;
        let friend = member(db.db(), home, "member").await;
        let app = gateway_app(db.db(), owner.clone());
        for share in ["nobody", "file", "own album", "their album", "link"] {
            let (id, file) = asset_at_home(db.db(), home, &owner).await;
            let (_, _, before) = read(&app, id, "").await;
            assert_eq!(before["seen_by_others"], false, "{share}: {before}");
            let object = ObjectRef::new("photos/asset", id);
            let album = Uuid::now_v7();
            let in_album = |of: &Principal| {
                vec![
                    (ObjectRef::new("photos/album", album), "owner", account(of)),
                    (
                        object.clone(),
                        "in_album",
                        SubjectRef::new("photos/album", album),
                    ),
                ]
            };
            let tuples = match share {
                "nobody" => in_album(&owner),
                "file" => vec![(
                    ObjectRef::new("files/file", file),
                    "viewer",
                    account(&friend),
                )],
                "own album" => {
                    let mut tuples = in_album(&owner);
                    tuples.push((
                        ObjectRef::new("photos/album", album),
                        "viewer",
                        SubjectRef::new("core/household", home.uuid()).with_relation("edit"),
                    ));
                    tuples
                }
                "their album" => in_album(&friend),
                _ => Vec::new(),
            };
            let sharee = if share == "link" {
                link_to(db.db(), home, &owner, id).await
            } else {
                write(db.db(), home, &owner, tuples).await;
                friend.clone()
            };

            let (_, _, body) = read(&app, id, "").await;

            assert_eq!(body["seen_by_others"], share != "nobody", "{share}");
            // Denied: only the owner is told, and nobody whom it is shared with.
            let (status, _, body) = read(&gateway_app(db.db(), sharee), id, "").await;
            if share == "nobody" {
                assert_eq!(status, http::StatusCode::NOT_FOUND, "{share}: {body}");
            } else {
                assert_eq!(status, http::StatusCode::OK, "{share}: {body}");
            }
            assert_absent(&body, &["seen_by_others"]);
        }
    }

    #[tokio::test]
    async fn seen_by_others_is_only_told_of_what_stube_stores_at_home() {
        let db = migrated().await;
        let home = household(db.db(), "Asset elsewhere").await;
        let owner = member(db.db(), home, "member").await;
        let app = gateway_app(db.db(), owner.clone());
        let elsewhere = located_asset(db.db(), home, &owner).await;
        let (mounted, _) = asset_at_home(db.db(), home, &owner).await;
        let mut tx = begin(db.db(), home).await;
        sqlx::query("UPDATE m_photos.assets SET origin = 'external' WHERE id = $1")
            .bind(mounted)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        for id in [elsewhere, mounted] {
            let (status, _, body) = read(&app, id, "").await;
            assert_eq!(status, http::StatusCode::OK, "{body}");
            assert_absent(&body, &["seen_by_others"]);
        }
    }

    #[tokio::test]
    async fn bad_id_is_validation_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Asset bad id").await;
        let owner = member(db.db(), home, "owner").await;

        let response = read(&gateway_app(db.db(), owner), "not-a-uuid", "").await;

        assert_problem(
            &response,
            http::StatusCode::BAD_REQUEST,
            "urn:stube:problem:validation",
        );
    }
}

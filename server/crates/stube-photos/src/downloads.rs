//! Asking for a download (photo-downloads, design D1, D6, D7): `POST /downloads` takes up to
//! 500 photos or an album, says what is coming and hands out an address, kept in
//! [`crate::download_address`], that the browser opens for the ZIP.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde::{Deserialize, Serialize};
use stube_sdk::authz::{MAX_BATCH, ObjectRef};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::{
    Components, Content, Ref, RefOr, Required, Response as ApiResponse,
};
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use stube_sdk::route::{RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{IdempotencyMode, ModuleCtx, Principal};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::download_address::{Addresses, Grant, Holder, Selection};
use crate::http::{config, json_response};
use crate::{album_items, album_listing, assets, motion, state};

/// The most photos one request names.
const MAX_ASSETS: usize = 500;
/// The longest album title that goes into the name of a ZIP, in characters.
const MAX_NAME: usize = 100;

/// What to download: photos or an album, not both.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PhotosDownloadRequest {
    /// 1 to 500 global asset ids (`stube:photos:asset:<uuid>`); repeats count once.
    assets: Option<Vec<String>>,
    /// A global album id (`stube:photos:album:<uuid>`): the photos it shows the caller.
    album: Option<String>,
}

/// What is coming, and where to get it.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosDownload {
    /// The path to open with a plain `GET`, within a minute, in the same session.
    download: String,
    /// The name of the ZIP, with `.zip`.
    name: String,
    /// The photos and videos in it, as an album counts them: a Live Photo is one.
    items: i64,
    /// Their stored sizes in bytes, the clips of Live Photos included.
    bytes: i64,
}

pub(crate) fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in [
        ("PhotosDownloadRequest", PhotosDownloadRequest::schema()),
        ("PhotosDownload", PhotosDownload::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

pub(crate) fn routes() -> Vec<RouteSpec> {
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            "/downloads",
            post(ask_route),
            ask_operation(),
        )
        .with_components(components())
        .with_meta(
            RouteMeta::rest(&Method::POST)
                .with_scope(ScopeLevel::Read)
                .with_idempotency(IdempotencyMode::None),
        ),
    ]
}

fn ask_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(RefOr::Ref(Ref::from_schema_name(
            "PhotosDownloadRequest",
        ))))
        .into(),
    );
    OperationBuilder::new()
        .operation_id(Some("createDownload"))
        .tag("photos")
        .request_body(Some(body))
        .response(
            "201",
            json_response(
                "What is coming and the address that streams it for a minute",
                "PhotosDownload",
            ),
        )
        .response(
            "400",
            ApiResponse::new("Neither or both of `assets` and `album`, or not 1 to 500 photos"),
        )
        .response("403", ApiResponse::new("Share links cannot download"))
        .response(
            "404",
            ApiResponse::new("The album is not one the caller may see"),
        )
        .build()
}

/// One photo of a download and the clip that comes with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Item {
    pub(crate) asset: Uuid,
    pub(crate) clip: Option<Uuid>,
}

/// What a download holds for one person at one moment.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    pub(crate) items: Vec<Item>,
    /// The stored sizes of the photos and their clips.
    pub(crate) bytes: i64,
}

#[derive(sqlx::FromRow)]
struct Stored {
    id: Uuid,
    kind: String,
    size: i64,
    motion_of: Option<Uuid>,
    hidden: bool,
}

/// The ready, untrashed assets among `ids` that have a file version to read, with the
/// caller's own hidden flag.
async fn stored(
    tx: &mut HouseholdTx,
    account: Option<Uuid>,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Stored>, Problem> {
    let rows = sqlx::query_as::<_, Stored>(
        "SELECT a.id, a.kind, a.size, a.motion_of, COALESCE(s.hidden, false) AS hidden \
         FROM m_photos.assets a \
         LEFT JOIN m_photos.asset_account_state s \
           ON s.household_id = a.household_id AND s.asset_id = a.id AND s.account_id = $3 \
         WHERE a.household_id = $1 AND a.id = ANY($2) AND a.trashed_at IS NULL \
           AND a.state = 'ready' AND a.file_etag IS NOT NULL",
    )
    .bind(tx.household())
    .bind(ids)
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(rows.into_iter().map(|row| (row.id, row)).collect())
}

/// Whether the caller holds `view` on each of `ids`, in order, in batches.
async fn viewable(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    ids: &[Uuid],
) -> Result<Vec<bool>, Problem> {
    let authz = ctx.authz()?;
    let mut allowed = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(MAX_BATCH) {
        let objects: Vec<ObjectRef> = chunk
            .iter()
            .map(|id| ObjectRef::new("photos/asset", *id))
            .collect();
        allowed.extend(authz.check_batch(tx, principal, "view", &objects).await?);
    }
    Ok(allowed)
}

/// The photos of `ids` the caller may read, in order: `view`, not in the trash, not hidden
/// by the caller, and not a clip that its still withholds (as for `original_source`).
async fn readable(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, Problem> {
    let account = principal.account_id().map(|account| account.uuid());
    let rows = stored(tx, account, ids).await?;
    let candidates: Vec<&Stored> = ids
        .iter()
        .filter_map(|id| rows.get(id))
        .filter(|row| !row.hidden)
        .collect();
    let asked: Vec<Uuid> = candidates.iter().map(|row| row.id).collect();
    let allowed = viewable(ctx, tx, principal, &asked).await?;
    let authz = ctx.authz()?;
    let mut readable = Vec::new();
    for (row, allowed) in candidates.into_iter().zip(allowed) {
        if !allowed {
            continue;
        }
        if let Some(still) = row.motion_of
            && assets::still_withholds(tx, authz, principal, still, row.id).await?
        {
            continue;
        }
        readable.push(row.id);
    }
    Ok(readable)
}

/// The plan for `ids`, which the caller already may read: each still with the clip
/// `GET /assets/{id}/motion` would serve it, and the sizes.
async fn plan_of(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    ids: &[Uuid],
) -> Result<Plan, Problem> {
    let account = principal.account_id().map(|account| account.uuid());
    let rows = stored(tx, account, ids).await?;
    let stills: Vec<Uuid> = ids
        .iter()
        .filter(|id| rows.get(id).is_some_and(|row| row.kind == "photo"))
        .copied()
        .collect();
    let pairs = motion::playable_clips(tx, account, &stills).await?;
    let clip_ids: Vec<Uuid> = pairs.iter().map(|(_, clip)| *clip).collect();
    let allowed = viewable(ctx, tx, principal, &clip_ids).await?;
    let clips: HashMap<Uuid, Uuid> = pairs
        .into_iter()
        .zip(allowed)
        .filter_map(|(pair, allowed)| allowed.then_some(pair))
        .collect();
    let clip_ids: Vec<Uuid> = clips.values().copied().collect();
    let clip_rows = stored(tx, account, &clip_ids).await?;
    let mut plan = Plan::default();
    for id in ids {
        let Some(row) = rows.get(id) else { continue };
        let clip = clips.get(id).filter(|clip| clip_rows.contains_key(*clip));
        plan.bytes += row.size + clip.map_or(0, |clip| clip_rows[clip].size);
        plan.items.push(Item {
            asset: *id,
            clip: clip.copied(),
        });
    }
    Ok(plan)
}

/// The photos of a selection, in the order asked.
pub(crate) async fn plan_assets(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    assets: &[Uuid],
) -> Result<Plan, Problem> {
    let ids = readable(ctx, tx, principal, assets).await?;
    plan_of(ctx, tx, principal, &ids).await
}

/// The photos an album shows the caller, in the album's order. `404` for an album the caller
/// may not see, `403` for a link.
pub(crate) async fn plan_album(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
) -> Result<Plan, Problem> {
    let max_set = config(ctx)?.max_library_set;
    let ids = album_listing::list_ids(ctx, tx, principal, album, max_set).await?;
    plan_of(ctx, tx, principal, &ids).await
}

/// The ZIP's name for an album: the title without separators, control characters or leading
/// dots, at most [`MAX_NAME`] characters, `Album` when nothing is left.
pub(crate) fn album_zip_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\'))
        .collect();
    let cut: String = cleaned
        .trim()
        .trim_start_matches('.')
        .trim_start()
        .chars()
        .take(MAX_NAME)
        .collect();
    let stem = cut.trim_end();
    format!("{}.zip", if stem.is_empty() { "Album" } else { stem })
}

/// The ZIP's name for a selection: `Photos YYYY-MM-DD.zip`, the day of the request in UTC.
fn selection_zip_name(now: OffsetDateTime) -> String {
    let day = now.date();
    format!(
        "Photos {:04}-{:02}-{:02}.zip",
        day.year(),
        u8::from(day.month()),
        day.day()
    )
}

/// The photos a request names, distinct and in the order first named.
fn asked_assets(ids: &[String]) -> Result<Vec<Uuid>, Problem> {
    if ids.is_empty() || ids.len() > MAX_ASSETS {
        return Err(Problem::validation([FieldError::new(
            "/assets",
            format!("name 1 to {MAX_ASSETS} photos"),
        )]));
    }
    let mut seen = HashSet::new();
    let mut distinct = Vec::new();
    let mut faults = Vec::new();
    for (at, id) in ids.iter().enumerate() {
        match album_items::asset_uuid(id) {
            Some(uuid) => {
                if seen.insert(uuid) {
                    distinct.push(uuid);
                }
            }
            None => faults.push(FieldError::new(
                format!("/assets/{at}"),
                "not a photos asset id",
            )),
        }
    }
    if faults.is_empty() {
        Ok(distinct)
    } else {
        Err(Problem::validation(faults))
    }
}

/// The album a global id `stube:photos:album:<uuid>` names.
pub(crate) fn asked_album(id: &str) -> Result<Uuid, Problem> {
    id.parse::<stube_sdk::GlobalId>()
        .ok()
        .filter(|id| id.module() == "photos" && id.type_name() == "album")
        .map(|id| id.uuid())
        .ok_or_else(|| Problem::validation([FieldError::new("/album", "not a photos album id")]))
}

/// Who an address belongs to: the account and login session of `principal`, which has an
/// account or is refused.
pub(crate) fn holder_of(principal: &Principal) -> Result<Holder, Problem> {
    let account = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    Ok(Holder {
        account: account.uuid(),
        session: principal.session_id().map(|session| session.uuid()),
    })
}

/// `POST /downloads`.
async fn ask_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    body: Bytes,
) -> Result<Response, Problem> {
    state::ensure_member(&principal)?;
    let request: PhotosDownloadRequest = serde_json::from_slice(&body)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    let scope = TxScope::from_principal(&principal)?;
    let now = OffsetDateTime::now_utc();
    let (selection, name, plan, household) = {
        let mut tx = ctx.begin(&scope).await?;
        let household = tx.household();
        let answered = match (request.assets, request.album) {
            (Some(assets), None) => {
                let ids = asked_assets(&assets)?;
                let plan = plan_assets(&ctx, &mut tx, &principal, &ids).await?;
                (
                    Selection::Assets(ids),
                    selection_zip_name(now),
                    plan,
                    household,
                )
            }
            (None, Some(album)) => {
                let album = asked_album(&album)?;
                let plan = plan_album(&ctx, &mut tx, &principal, album).await?;
                let title: String = sqlx::query_scalar(
                    "SELECT title FROM m_photos.albums WHERE household_id = $1 AND id = $2",
                )
                .bind(household)
                .bind(album)
                .fetch_one(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))?;
                (
                    Selection::Album(album),
                    album_zip_name(&title),
                    plan,
                    household,
                )
            }
            _ => {
                return Err(Problem::validation([FieldError::new(
                    "",
                    "name either `assets` or `album`",
                )]));
            }
        };
        tx.rollback().await?;
        answered
    };
    let holder = holder_of(&principal)?;
    let grant = Grant {
        household,
        selection,
        planned: plan.items.iter().map(|item| item.asset).collect(),
        name: name.clone(),
    };
    let token = Addresses::shared()
        .make(holder, grant, Instant::now())
        .map_err(|error| Problem::internal(&error))?;
    let answer = PhotosDownload {
        download: format!("/api/photos/v1/downloads/{token}"),
        name,
        items: i64::try_from(plan.items.len()).unwrap_or(i64::MAX),
        bytes: plan.bytes,
    };
    Ok((StatusCode::CREATED, Json(answer)).into_response())
}

#[cfg(test)]
mod tests {
    use stube_sdk::GlobalId;
    use stube_sdk::principal::Jti;

    use super::*;
    use crate::albums::tests::{album_of, harness, held, hide, item, share_album};
    use crate::http::tests::{asset, gateway_app_in, live_photo};
    use crate::test_support::{begin, household, member, migrated};

    type Reply = (StatusCode, serde_json::Value);

    fn global(id: Uuid) -> String {
        format!("stube:photos:asset:{id}")
    }

    fn album_global(id: Uuid) -> String {
        format!("stube:photos:album:{id}")
    }

    /// Gives every asset without one the file version a read needs.
    async fn versioned(tx: &mut HouseholdTx) {
        sqlx::query("UPDATE m_photos.assets SET file_etag = '\"v1\"' WHERE file_etag IS NULL")
            .execute(tx.conn())
            .await
            .unwrap();
    }

    async fn ask(db: &stube_db::Db, who: &Principal, body: serde_json::Value) -> Reply {
        let request = http::Request::builder()
            .method(Method::POST)
            .uri("/api/photos/v1/downloads")
            .header(http::header::AUTHORIZATION, "Bearer timeline-test")
            .header(http::header::CONTENT_TYPE, "application/json")
            .body(axum::body::Body::from(body.to_string()))
            .unwrap();
        let ctx = harness(db).ctx;
        let sealer = std::sync::Arc::new(stube_testkit::fakes::NoSealer);
        let idempotency: std::sync::Arc<dyn stube_sdk::Idempotency> =
            std::sync::Arc::new(stube_gateway::PgIdempotency::new(db.clone(), sealer).unwrap());
        let app = gateway_app_in(db, who.clone(), &idempotency, &|_| ctx.clone());
        let response = tower::ServiceExt::oneshot(app, request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    #[tokio::test]
    async fn a_selection_answers_items_and_bytes() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Download selection").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let mut tx = begin(db, home).await;
        let first = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        let second = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 11:00:00").await;
        let theirs = asset(&mut tx, &other, Uuid::now_v7(), "2026-07-12 12:00:00").await;
        versioned(&mut tx).await;
        tx.commit().await.unwrap();

        let (status, answer) = ask(
            db,
            &owner,
            serde_json::json!({"assets": [
                global(second), global(first), global(second), global(theirs),
                global(Uuid::now_v7()),
            ]}),
        )
        .await;

        assert_eq!(status, StatusCode::CREATED, "{answer}");
        assert_eq!(
            (answer["items"].as_i64(), answer["bytes"].as_i64()),
            (Some(2), Some(8))
        );
        let name = answer["name"].as_str().unwrap();
        assert!(
            name.starts_with("Photos 20") && name.rsplit('.').next() == Some("zip"),
            "{name}"
        );
        let address = answer["download"].as_str().unwrap();
        assert!(
            address.starts_with("/api/photos/v1/downloads/"),
            "{address}"
        );
    }

    #[tokio::test]
    async fn an_album_counts_a_live_photo_once_and_sizes_its_clip() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Download live").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let (still, ..) = live_photo(db, home, &owner).await;
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Lake").await;
        held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        held(&mut tx, album, &owner, "2026-07-12 11:00:00").await;
        item(&mut tx, album, still, &owner).await;
        versioned(&mut tx).await;
        tx.commit().await.unwrap();

        let (status, answer) = ask(
            db,
            &owner,
            serde_json::json!({"album": album_global(album)}),
        )
        .await;

        assert_eq!(status, StatusCode::CREATED, "{answer}");
        // Three photos of 4 bytes; the Live Photo's clip adds 17.
        assert_eq!(
            (answer["items"].as_i64(), answer["bytes"].as_i64()),
            (Some(3), Some(29))
        );
        assert_eq!(answer["name"], "Lake.zip");
    }

    #[tokio::test]
    async fn an_album_answers_what_the_viewer_sees() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Download viewer").await;
        let owner = member(db, home, "member").await;
        let friend = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Shared").await;
        let passed = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        held(&mut tx, album, &owner, "2026-07-12 11:00:00").await;
        share_album(&mut tx, &owner, album, &friend, &[passed]).await;
        versioned(&mut tx).await;
        tx.commit().await.unwrap();

        let body = serde_json::json!({"album": album_global(album)});
        let (_, theirs) = ask(db, &friend, body.clone()).await;
        let (_, mine) = ask(db, &owner, body).await;

        assert_eq!(theirs["items"], 1, "{theirs}");
        assert_eq!(mine["items"], 2, "{mine}");
    }

    #[tokio::test]
    async fn more_than_500_is_refused() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Download many").await;
        let owner = member(db, home, "member").await;
        let ids: Vec<String> = (0..=MAX_ASSETS).map(|_| global(Uuid::now_v7())).collect();

        let (status, answer) = ask(db, &owner, serde_json::json!({"assets": ids})).await;

        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert_eq!(answer["type"], "urn:stube:problem:validation");
        assert_eq!(answer["errors"][0]["pointer"], "/assets");
        let both = serde_json::json!({"assets": [global(Uuid::now_v7())], "album": album_global(Uuid::now_v7())});
        assert_eq!(ask(db, &owner, both).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(
            ask(db, &owner, serde_json::json!({})).await.0,
            StatusCode::BAD_REQUEST
        );
    }

    #[tokio::test]
    async fn a_link_is_refused() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Download link").await;
        let owner = member(db, home, "member").await;
        let mut tx = begin(db, home).await;
        let photo = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        tx.commit().await.unwrap();
        let link = Principal::mint_link(
            GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap(),
            home,
            Jti::new("link"),
            ["core:read", "photos:read"].into_iter().collect(),
        );

        let (status, answer) = ask(db, &link, serde_json::json!({"assets": [global(photo)]})).await;

        assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
        assert_eq!(answer["type"], "urn:stube:problem:forbidden");
    }

    #[tokio::test]
    async fn an_unseen_album_is_404() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Download unseen").await;
        let owner = member(db, home, "member").await;
        let stranger = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Private").await;
        held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        tx.commit().await.unwrap();

        let (status, answer) = ask(
            db,
            &stranger,
            serde_json::json!({"album": album_global(album)}),
        )
        .await;
        let (missing, _) = ask(
            db,
            &stranger,
            serde_json::json!({"album": album_global(Uuid::now_v7())}),
        )
        .await;

        assert_eq!(status, StatusCode::NOT_FOUND, "{answer}");
        assert_eq!(
            missing,
            StatusCode::NOT_FOUND,
            "an album that is not there answers alike"
        );
    }

    async fn trash(tx: &mut HouseholdTx, photo: Uuid) {
        sqlx::query("UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1")
            .bind(photo)
            .execute(tx.conn())
            .await
            .unwrap();
    }

    /// `(items, bytes)` of an answer.
    fn counts(answer: &serde_json::Value) -> (Option<i64>, Option<i64>) {
        (answer["items"].as_i64(), answer["bytes"].as_i64())
    }

    #[tokio::test]
    async fn what_the_caller_may_not_read_is_in_neither_count() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Download unreadable").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let (still, clip, _) = live_photo(db, home, &owner).await;
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Mixed").await;
        let mut photos = Vec::new();
        for hour in 10..14 {
            photos.push(held(&mut tx, album, &owner, &format!("2026-07-12 {hour}:00:00")).await);
        }
        let [kept, hidden, trashed, also_kept] = photos[..] else {
            unreachable!()
        };
        versioned(&mut tx).await;
        hide(&mut tx, hidden, &owner).await;
        trash(&mut tx, trashed).await;
        tx.commit().await.unwrap();
        let both = [kept, hidden, trashed, also_kept].map(global);

        let (_, selection) = ask(db, &owner, serde_json::json!({"assets": both})).await;
        let (_, whole) = ask(
            db,
            &owner,
            serde_json::json!({"album": album_global(album)}),
        )
        .await;
        // A clip named on its own is the Live Photo's, so it is not a photo of its own.
        let (_, clip_alone) = ask(db, &owner, serde_json::json!({"assets": [global(clip)]})).await;
        let (_, with_clip) = ask(
            db,
            &owner,
            serde_json::json!({"assets": [global(still), global(clip)]}),
        )
        .await;

        assert_eq!(
            counts(&selection),
            (Some(2), Some(8)),
            "selection {selection}"
        );
        assert_eq!(counts(&whole), (Some(2), Some(8)), "album {whole}");
        assert_eq!(counts(&clip_alone), (Some(0), Some(0)), "{clip_alone}");
        assert_eq!(counts(&with_clip), (Some(1), Some(21)), "{with_clip}");
    }

    #[tokio::test]
    async fn a_clip_the_caller_may_not_view_is_in_neither_count() {
        use stube_sdk::authz::{TupleKey, TupleWrite};
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Download private clip").await;
        let owner = member(db, home, "member").await;
        let friend = member(db, home, "member").await;
        let h = harness(db);
        let (still, _clip, still_file) = live_photo(db, home, &owner).await;
        let mut tx = begin(db, home).await;
        // The friend may view the still's file and not the clip's.
        let view = TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/file", still_file),
            "viewer",
            crate::http::tests::account(&friend),
        ));
        crate::test_support::engine()
            .write(&mut tx, &owner, &[view], &[])
            .await
            .unwrap();
        let album = album_of(&h, &mut tx, &owner, "Live").await;
        item(&mut tx, album, still, &owner).await;
        share_album(&mut tx, &owner, album, &friend, &[still]).await;
        versioned(&mut tx).await;
        tx.commit().await.unwrap();

        let selection = serde_json::json!({"assets": [global(still)]});
        let whole = serde_json::json!({"album": album_global(album)});
        let (_, friends_selection) = ask(db, &friend, selection.clone()).await;
        let (_, friends_album) = ask(db, &friend, whole.clone()).await;
        let (_, owners_selection) = ask(db, &owner, selection).await;
        let (_, owners_album) = ask(db, &owner, whole).await;

        // The still is a photo of 4 bytes; the clip of 17 is the owner's alone.
        assert_eq!(
            counts(&friends_selection),
            (Some(1), Some(4)),
            "{friends_selection}"
        );
        assert_eq!(
            counts(&friends_album),
            (Some(1), Some(4)),
            "{friends_album}"
        );
        assert_eq!(
            counts(&owners_selection),
            (Some(1), Some(21)),
            "{owners_selection}"
        );
        assert_eq!(counts(&owners_album), (Some(1), Some(21)), "{owners_album}");
    }

    #[test]
    fn names_of_albums_are_cleaned() {
        assert_eq!(album_zip_name("Summer 2026"), "Summer 2026.zip");
        assert_eq!(
            album_zip_name("Trip/2026: \"Lake\""),
            "Trip2026: \"Lake\".zip"
        );
        assert_eq!(album_zip_name("..\\..\\etc"), "etc.zip");
        assert_eq!(album_zip_name(".hidden"), "hidden.zip");
        assert_eq!(album_zip_name("a\u{0}b\nc"), "abc.zip");
        assert_eq!(album_zip_name(" /\\.. "), "Album.zip");
        assert_eq!(album_zip_name(""), "Album.zip");
        let long = "é".repeat(150);
        assert_eq!(
            album_zip_name(&long),
            format!("{}.zip", "é".repeat(MAX_NAME))
        );
        assert_eq!(
            selection_zip_name(time::macros::datetime!(2026-12-26 23:59:59 UTC)),
            "Photos 2026-12-26.zip"
        );
    }
}

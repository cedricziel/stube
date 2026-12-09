//! Household-scoped album browsing (Music design D10).

use std::collections::{BTreeMap, HashMap};

use axum::Json;
use axum::extract::{Query, State};
use axum::routing::get;
use http::Method;
use serde::{Deserialize, Serialize};
use stube_sdk::authz::MAX_BATCH;
use stube_sdk::db::sqlx;
use stube_sdk::http::{HouseholdPrincipal, IdPath};
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, Required, Response as ApiResponse};
use stube_sdk::{
    CoreProblem, GlobalId, ModuleCtx, PageRequest, Principal, Problem, RouteSpec, TxScope,
    query_fingerprint,
};
use uuid::Uuid;

use crate::visibility;

const ALBUMS_OP: &str = "albums";

stube_sdk::id_kind!(Album, "music", "album");

/// Pagination parameters for `GET /albums`.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct AlbumsQuery {
    #[serde(flatten, default)]
    page: PageRequest,
}

#[derive(Debug, Deserialize, Serialize)]
struct AlbumCursor {
    title_key: String,
    id: Uuid,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// One album in a paginated album response.
pub struct AlbumSummary {
    /// The stable global album ID.
    pub id: String,
    /// Album title.
    pub title: String,
    /// Release year when known.
    pub year: Option<i16>,
    /// Whether tracks were assembled as a compilation.
    pub compilation: bool,
    /// Number of this caller's visible tracks.
    pub track_count: usize,
    /// Total duration of this caller's visible tracks.
    pub duration_ms: i64,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// A page of caller-visible album summaries.
pub struct AlbumPage {
    /// This page's albums.
    pub items: Vec<AlbumSummary>,
    /// Sealed cursor for the next page, when more visible albums remain.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// A caller-visible album with tracks grouped by disc.
pub struct AlbumDetail {
    /// The stable global album ID.
    pub id: String,
    /// Album title.
    pub title: String,
    /// Release year when known.
    pub year: Option<i16>,
    /// Whether tracks were assembled as a compilation.
    pub compilation: bool,
    /// Number of this caller's visible tracks.
    pub track_count: usize,
    /// Total duration of this caller's visible tracks.
    pub duration_ms: i64,
    /// Visible tracks grouped by disc number.
    pub discs: Vec<Disc>,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// One disc in an album.
pub struct Disc {
    /// Disc number, defaulting to one when tags omit it.
    pub number: i16,
    /// Optional disc subtitle.
    pub subtitle: Option<String>,
    /// The caller-visible tracks on this disc.
    pub tracks: Vec<AlbumTrack>,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// A track in an album detail response.
pub struct AlbumTrack {
    /// The stable global track ID.
    pub id: String,
    /// Track title.
    pub title: String,
    /// Track number when known.
    pub track_number: Option<i16>,
    /// Track duration when known.
    pub duration_ms: Option<i32>,
    /// Ordered artist credits.
    pub artists: Vec<ArtistCredit>,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// An artist credit attached to an album track.
pub struct ArtistCredit {
    /// The stable global artist ID.
    pub id: String,
    /// The credited name.
    pub name: String,
}

#[derive(Debug)]
struct AlbumRow {
    id: Uuid,
    title: String,
    title_key: String,
    year: Option<i16>,
    compilation: bool,
}

/// Returns the album routes. GET defaults to the gateway's `music:read` scope.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/albums",
            get(list_route),
            OperationBuilder::new()
                .operation_id(Some("listAlbums"))
                .tag("music")
                .parameter(query_parameter("cursor", Type::String))
                .parameter(query_parameter("limit", Type::Integer))
                .response("200", json_response("AlbumPage"))
                .build(),
        )
        .with_components(album_components()),
        RouteSpec::new(
            1,
            Method::GET,
            "/albums/{id}",
            get(detail_route),
            OperationBuilder::new()
                .operation_id(Some("getAlbum"))
                .tag("music")
                .parameter(path_parameter("id"))
                .response("200", json_response("AlbumDetail"))
                .response(
                    "404",
                    problem_response("The album is missing or not visible"),
                )
                .build(),
        )
        .with_components(album_components()),
    ]
}

async fn list_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Query(query): Query<AlbumsQuery>,
) -> Result<Json<AlbumPage>, Problem> {
    Ok(Json(list(&ctx, &principal, &query).await?))
}

async fn detail_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    IdPath(id): IdPath<Album>,
) -> Result<Json<AlbumDetail>, Problem> {
    Ok(Json(detail(&ctx, &principal, id.uuid()).await?))
}

/// Lists albums with at least one currently visible, indexed track.
///
/// # Errors
///
/// Returns a household, authorization, cursor, or database problem.
pub async fn list(
    ctx: &ModuleCtx,
    principal: &Principal,
    query: &AlbumsQuery,
) -> Result<AlbumPage, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let page = list_in(ctx, &mut tx, principal, query).await?;
    tx.commit().await?;
    Ok(page)
}

/// [`list`] inside the caller's transaction.
///
/// # Errors
///
/// Returns authorization, cursor, or database problems.
pub async fn list_in(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    query: &AlbumsQuery,
) -> Result<AlbumPage, Problem> {
    let fingerprint = query_fingerprint(query)?;
    let after = query
        .page
        .cursor
        .as_deref()
        .map(|cursor| {
            ctx.cursors()
                .open(principal, ALBUMS_OP, fingerprint, cursor)
                .and_then(|value| {
                    serde_json::from_value::<AlbumCursor>(value).map_err(|error| {
                        Problem::validation([stube_sdk::FieldError::new(
                            "/cursor",
                            error.to_string(),
                        )])
                    })
                })
        })
        .transpose()?;
    let limit = usize::try_from(query.page.limit()).unwrap_or(usize::MAX);
    let mut visible = Vec::with_capacity(limit.saturating_add(1));
    let mut scan_after = after;
    while visible.len() <= limit {
        let rows = sqlx::query_as::<_, (Uuid, String, String, Option<i16>, bool)>(
            "SELECT a.id, a.title, a.title_key, a.year, a.compilation \
             FROM m_music.albums a \
             WHERE a.household_id=core.current_household() \
               AND ($1::text IS NULL OR (a.title_key,a.id) > ($1,$2)) \
               AND EXISTS (SELECT 1 FROM m_music.tracks t WHERE t.household_id=a.household_id \
                 AND t.album_id=a.id AND t.state='indexed' AND t.trashed_at IS NULL) \
             ORDER BY a.title_key, a.id LIMIT $3",
        )
        .bind(scan_after.as_ref().map(|key| key.title_key.as_str()))
        .bind(scan_after.as_ref().map_or(Uuid::nil(), |key| key.id))
        .bind(i64::try_from(MAX_BATCH).unwrap_or(i64::MAX))
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        if rows.is_empty() {
            break;
        }
        let albums: Vec<AlbumRow> = rows
            .into_iter()
            .map(|(id, title, title_key, year, compilation)| AlbumRow {
                id,
                title,
                title_key,
                year,
                compilation,
            })
            .collect();
        scan_after = albums.last().map(|album| AlbumCursor {
            title_key: album.title_key.clone(),
            id: album.id,
        });
        let summaries = visible_summaries(ctx, tx, principal, &albums).await?;
        visible.extend(summaries);
        if albums.len() < MAX_BATCH {
            break;
        }
    }
    let next_cursor = if visible.len() > limit {
        visible.truncate(limit);
        let last = visible
            .last()
            .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
        let id = Uuid::parse_str(last.id.rsplit(':').next().unwrap_or_default())
            .map_err(|error| Problem::internal(&error))?;
        let key = sqlx::query_scalar::<_, String>("SELECT title_key FROM m_music.albums WHERE household_id=core.current_household() AND id=$1")
            .bind(id).fetch_one(tx.conn()).await.map_err(|error| Problem::internal(&error))?;
        Some(
            ctx.cursors().seal(
                principal,
                ALBUMS_OP,
                fingerprint,
                &serde_json::to_value(AlbumCursor { title_key: key, id })
                    .map_err(|error| Problem::internal(&error))?,
            )?,
        )
    } else {
        None
    };
    Ok(AlbumPage {
        items: visible,
        next_cursor,
    })
}

fn json_response(name: &str) -> ApiResponse {
    let mut response = ApiResponse::new("The caller-visible album data");
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(Ref::from_schema_name(name))).into(),
    );
    response
}

fn problem_response(description: &str) -> ApiResponse {
    let mut response = ApiResponse::new(description);
    response.content.insert(
        "application/problem+json".to_owned(),
        Content::new(Some(Ref::from_schema_name("Problem"))).into(),
    );
    response
}

fn query_parameter(name: &str, kind: Type) -> Parameter {
    Parameter::builder()
        .name(name)
        .parameter_in(ParameterIn::Query)
        .required(Required::False)
        .schema(Some(Schema::Object(
            ObjectBuilder::new().schema_type(kind).build(),
        )))
        .build()
}

fn path_parameter(name: &str) -> Parameter {
    Parameter::builder()
        .name(name)
        .parameter_in(ParameterIn::Path)
        .required(Required::True)
        .schema(Some(Schema::Object(
            ObjectBuilder::new().schema_type(Type::String).build(),
        )))
        .build()
}

fn album_components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;
    let mut components = Components::new();
    components
        .schemas
        .insert("AlbumSummary".to_owned(), AlbumSummary::schema());
    components
        .schemas
        .insert("AlbumPage".to_owned(), AlbumPage::schema());
    components
        .schemas
        .insert("AlbumDetail".to_owned(), AlbumDetail::schema());
    components.schemas.insert("Disc".to_owned(), Disc::schema());
    components
        .schemas
        .insert("AlbumTrack".to_owned(), AlbumTrack::schema());
    components
        .schemas
        .insert("ArtistCredit".to_owned(), ArtistCredit::schema());
    components
}

async fn visible_summaries(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    albums: &[AlbumRow],
) -> Result<Vec<AlbumSummary>, Problem> {
    let ids: Vec<_> = albums.iter().map(|album| album.id).collect();
    let tracks = sqlx::query_as::<_, (Uuid, Uuid, Option<i32>)>(
        "SELECT album_id,id,duration_ms FROM m_music.tracks \
         WHERE household_id=core.current_household() AND album_id=ANY($1) AND state='indexed' AND trashed_at IS NULL ORDER BY id",
    ).bind(&ids).fetch_all(tx.conn()).await.map_err(|error| Problem::internal(&error))?;
    let track_ids: Vec<_> = tracks.iter().map(|(_, id, _)| *id).collect();
    let visible_tracks = visibility::candidates(ctx.authz()?, tx, principal, &track_ids).await?;
    let mut counts: HashMap<Uuid, (usize, i64)> = HashMap::new();
    for (album_id, track_id, duration) in tracks {
        if visible_tracks.contains(&track_id) {
            let entry = counts.entry(album_id).or_default();
            entry.0 += 1;
            entry.1 += i64::from(duration.unwrap_or_default());
        }
    }
    Ok(albums
        .iter()
        .filter_map(|album| {
            counts.get(&album.id).map(|(count, duration)| AlbumSummary {
                id: global_id("album", album.id),
                title: album.title.clone(),
                year: album.year,
                compilation: album.compilation,
                track_count: *count,
                duration_ms: *duration,
            })
        })
        .collect())
}

/// Returns a caller-visible album and its visible tracks grouped by disc.
///
/// # Errors
///
/// Returns `not-found` for missing, empty, or invisible albums.
pub async fn detail(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
) -> Result<AlbumDetail, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let result = detail_in(ctx, &mut tx, principal, id).await?;
    tx.commit().await?;
    Ok(result)
}

/// [`detail`] inside the caller's transaction.
///
/// # Errors
///
/// Returns `not-found` for missing, empty, or invisible albums.
pub async fn detail_in(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<AlbumDetail, Problem> {
    let row = sqlx::query_as::<_, (String,Option<i16>,bool)>("SELECT title,year,compilation FROM m_music.albums WHERE household_id=core.current_household() AND id=$1")
        .bind(id).fetch_optional(tx.conn()).await.map_err(|error| Problem::internal(&error))?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let tracks = sqlx::query_as::<_, (Uuid,String,Option<i16>,Option<String>,Option<i16>,Option<i32>)>(
        "SELECT id,title,disc_no,disc_subtitle,track_no,duration_ms FROM m_music.tracks \
         WHERE household_id=core.current_household() AND album_id=$1 AND state='indexed' AND trashed_at IS NULL \
         ORDER BY COALESCE(disc_no,1),COALESCE(track_no,32767),title_key,id",
    ).bind(id).fetch_all(tx.conn()).await.map_err(|error| Problem::internal(&error))?;
    let candidates: Vec<_> = tracks.iter().map(|(id, _, _, _, _, _)| *id).collect();
    let allowed = visibility::candidates(ctx.authz()?, tx, principal, &candidates).await?;
    if allowed.is_empty() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let mut visible_tracks: Vec<_> = tracks
        .into_iter()
        .filter(|(track_id, _, _, _, _, _)| allowed.contains(track_id))
        .collect();
    let ids: Vec<_> = visible_tracks
        .iter()
        .map(|(id, _, _, _, _, _)| *id)
        .collect();
    let credits = sqlx::query_as::<_, (Uuid,Uuid,String)>(
        "SELECT ta.track_id,a.id,ta.credited_name FROM m_music.track_artists ta \
         JOIN m_music.artists a ON a.household_id=ta.household_id AND a.id=ta.artist_id \
         WHERE ta.household_id=core.current_household() AND ta.track_id=ANY($1) AND ta.role='artist' ORDER BY ta.position",
    ).bind(&ids).fetch_all(tx.conn()).await.map_err(|error| Problem::internal(&error))?;
    let mut by_track: HashMap<Uuid, Vec<ArtistCredit>> = HashMap::new();
    for (track_id, artist_id, name) in credits {
        by_track.entry(track_id).or_default().push(ArtistCredit {
            id: global_id("artist", artist_id),
            name,
        });
    }
    let mut discs: BTreeMap<i16, Disc> = BTreeMap::new();
    let mut duration_ms = 0_i64;
    for (track_id, title, disc_no, subtitle, track_no, duration) in visible_tracks.drain(..) {
        duration_ms += i64::from(duration.unwrap_or_default());
        let number = disc_no.unwrap_or(1);
        let disc = discs.entry(number).or_insert_with(|| Disc {
            number,
            subtitle: subtitle.clone(),
            tracks: Vec::new(),
        });
        disc.tracks.push(AlbumTrack {
            id: global_id("track", track_id),
            title,
            track_number: track_no,
            duration_ms: duration,
            artists: by_track.remove(&track_id).unwrap_or_default(),
        });
    }
    let track_count = allowed.len();
    Ok(AlbumDetail {
        id: global_id("album", id),
        title: row.0,
        year: row.1,
        compilation: row.2,
        track_count,
        duration_ms,
        discs: discs.into_values().collect(),
    })
}

fn global_id(kind: &str, id: Uuid) -> String {
    GlobalId::from_parts(crate::MODULE_ID, kind, id)
        .map_or_else(|_| format!("stube:music:{kind}:{id}"), |id| id.to_string())
}

#[cfg(test)]
mod tests {
    use stube_db::testing::TestDb;
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::db::sqlx;
    use stube_sdk::{HouseholdId, Principal};
    use uuid::Uuid;

    use super::{AlbumsQuery, detail_in, list_in};
    use crate::music_test_common as common;

    #[test]
    fn track_list_and_detail_routes_are_registered() {
        let routes = super::routes();
        assert!(routes.iter().any(|route| route.path == "/tracks"));
        assert!(routes.iter().any(|route| route.path == "/tracks/{id}"));
    }

    struct Fixture {
        db: TestDb,
        household: HouseholdId,
        owner: Principal,
        caller: Principal,
        world: common::World,
    }

    async fn fixture() -> Fixture {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Album browsing").await;
        let owner = common::member(db.db(), household, "owner").await;
        let caller = common::member(db.db(), household, "member").await;
        let world = common::world(db.db(), &common::Files::default());
        Fixture {
            db,
            household,
            owner,
            caller,
            world,
        }
    }

    async fn seed_album(
        fixture: &Fixture,
        title: &str,
        tracks: &[(&str, i16, i16, i32, bool)],
    ) -> Uuid {
        let album_id = Uuid::now_v7();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.albums (household_id,id,album_key,title,sort_title,title_key,folder_path) \
             VALUES (core.current_household(),$1,$2,$3,$3,$3,'Music')",
        )
        .bind(album_id).bind(format!("key-{album_id}")).bind(title)
        .execute(tx.conn()).await.unwrap();
        let mut tuples = Vec::new();
        for (track_title, disc, number, duration, visible) in tracks {
            let track_id = Uuid::now_v7();
            let file_id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO m_music.tracks (household_id,id,file_id,file_version,space_id,folder_id,size,mime,folder_path,file_name,state,title,sort_title,title_key,album_id,disc_no,track_no,duration_ms) \
                 VALUES (core.current_household(),$1,$2,1,$3,$4,100,'audio/flac','Music','track.flac','indexed',$5,$5,$5,$6,$7,$8,$9)",
            ).bind(track_id).bind(file_id).bind(Uuid::now_v7()).bind(Uuid::now_v7()).bind(track_title).bind(album_id).bind(disc).bind(number).bind(duration)
            .execute(tx.conn()).await.unwrap();
            tuples.push(TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("music/album", album_id),
                "track",
                SubjectRef::new("music/track", track_id),
            )));
            tuples.push(TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("music/track", track_id),
                "source",
                SubjectRef::new("files/file", file_id),
            )));
            if *visible {
                tuples.push(TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/file", file_id),
                    "viewer",
                    SubjectRef::new("core/account", fixture.caller.account_id().unwrap().uuid()),
                )));
            }
        }
        common::engine()
            .write(&mut tx, &fixture.owner, &tuples, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        album_id
    }

    #[tokio::test]
    async fn album_list_pages_visible_albums_with_caller_scoped_counts() {
        let fixture = fixture().await;
        let first = seed_album(
            &fixture,
            "A Visible",
            &[("A1", 1, 1, 1000, true), ("A2", 1, 2, 9000, false)],
        )
        .await;
        seed_album(&fixture, "B Visible", &[("B1", 1, 1, 2000, true)]).await;
        seed_album(&fixture, "C Hidden", &[("C1", 1, 1, 5000, false)]).await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let page = list_in(
            &fixture.world.music,
            &mut tx,
            &fixture.caller,
            &AlbumsQuery {
                page: stube_sdk::PageRequest {
                    cursor: None,
                    limit: Some(1),
                },
            },
        )
        .await
        .unwrap();
        assert_eq!(page.items.len(), 1);
        assert!(page.items[0].id.ends_with(&first.to_string()));
        assert_eq!(page.items[0].track_count, 1);
        assert_eq!(page.items[0].duration_ms, 1000);
        assert!(page.next_cursor.is_some());
        tx.commit().await.unwrap();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let second = list_in(
            &fixture.world.music,
            &mut tx,
            &fixture.caller,
            &AlbumsQuery {
                page: stube_sdk::PageRequest {
                    cursor: page.next_cursor,
                    limit: Some(1),
                },
            },
        )
        .await
        .unwrap();
        assert_eq!(second.items.len(), 1);
        assert_eq!(second.items[0].title, "B Visible");
        assert!(second.next_cursor.is_none());
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn album_detail_lists_discs_and_only_visible_tracks() {
        let fixture = fixture().await;
        let album = seed_album(
            &fixture,
            "Two Discs",
            &[
                ("First Disc", 1, 1, 1200, true),
                ("Hidden Disc", 2, 1, 4000, false),
            ],
        )
        .await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let detail = detail_in(&fixture.world.music, &mut tx, &fixture.caller, album)
            .await
            .unwrap();
        assert_eq!(detail.track_count, 1);
        assert_eq!(detail.duration_ms, 1200);
        assert_eq!(detail.discs.len(), 1);
        assert_eq!(detail.discs[0].number, 1);
        assert_eq!(detail.discs[0].tracks[0].title, "First Disc");
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn invisible_album_is_not_found() {
        let fixture = fixture().await;
        let album = seed_album(&fixture, "Private", &[("Hidden", 1, 1, 1000, false)]).await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let error = detail_in(&fixture.world.music, &mut tx, &fixture.caller, album)
            .await
            .unwrap_err();
        assert_eq!(error.status(), http::StatusCode::NOT_FOUND);
    }
}

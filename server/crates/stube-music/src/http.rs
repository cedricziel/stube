//! Household-scoped library browsing (Music design D10).

use std::collections::{BTreeMap, HashMap, HashSet};

use axum::Json;
use axum::body::Body;
use axum::extract::{Extension, Query, State};
use axum::http::{HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use http::Method;
use serde::{Deserialize, Serialize};
use stube_sdk::authz::{MAX_BATCH, ObjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::http::{HouseholdPrincipal, IdPath};
use stube_sdk::jobs::JobError;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, Required, Response as ApiResponse};
use stube_sdk::route::RouteMeta;
use stube_sdk::{
    CoreProblem, GlobalId, IdempotencyCompletion, ModuleCtx, PageRequest, Principal, Problem,
    RouteSpec, StoredResponse, TxScope, query_fingerprint,
};
use uuid::Uuid;

use crate::{artwork_http, visibility};

const ALBUMS_OP: &str = "albums";
const TRACKS_OP: &str = "tracks";
const ARTISTS_OP: &str = "artists";
const GENRES_OP: &str = "genres";
const MAX_PARSED_SYNCED_LYRICS_BYTES: usize = 65_536;

stube_sdk::id_kind!(Album, "music", "album");
stube_sdk::id_kind!(Artist, "music", "artist");
stube_sdk::id_kind!(Track, "music", "track");

/// Pagination and optional title and Files source filters for `GET /tracks`.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct TracksQuery {
    #[serde(flatten, default)]
    page: PageRequest,
    /// Literal substring of the normalized title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    /// Full Files file id, for example `stube:files:file:<uuidv7>`.
    pub file: Option<String>,
    /// Sort order; only `title` (the default) is implemented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct TrackCursor {
    title_key: String,
    id: Uuid,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// One caller-visible track in a paginated response.
pub struct TrackSummary {
    /// The stable global track ID.
    pub id: String,
    /// Track title.
    pub title: String,
    /// Stable global ID of the Files source.
    pub file: String,
    /// Source file name.
    pub file_name: String,
    /// Source media type.
    pub mime: String,
    /// Source size in bytes.
    pub size: i64,
    /// Duration when known.
    pub duration_ms: Option<i32>,
    /// Album, when this track has been assembled into one.
    pub album: Option<AlbumCredit>,
    /// Ordered artist credits.
    pub artists: Vec<ArtistCredit>,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// A page of caller-visible track summaries.
pub struct TrackPage {
    /// This page's tracks.
    pub items: Vec<TrackSummary>,
    /// Sealed cursor for the next page, when more tracks remain.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// Caller-visible track metadata and its Files source.
pub struct TrackDetail {
    /// The stable global track ID.
    pub id: String,
    /// Track title.
    pub title: String,
    /// Stable global ID of the Files source.
    pub file: String,
    /// Source file name.
    pub file_name: String,
    /// Source media type.
    pub mime: String,
    /// Source size in bytes.
    pub size: i64,
    /// Duration when known.
    pub duration_ms: Option<i32>,
    /// Release year when known.
    pub year: Option<i16>,
    /// Genres from the source tags.
    pub genres: Vec<String>,
    /// Codec when known.
    pub codec: Option<String>,
    /// Bitrate in kilobits per second when known.
    pub bitrate_kbps: Option<i32>,
    /// Disc number when known.
    pub disc: Option<i16>,
    /// Track number when known.
    pub track: Option<i16>,
    /// Current track revision.
    pub revision: i64,
    /// Album, when this track has been assembled into one.
    pub album: Option<AlbumCredit>,
    /// Ordered artist credits.
    pub artists: Vec<ArtistCredit>,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// Embedded lyrics for a caller-visible track.
pub struct LyricsResponse {
    /// Timestamped lines, when the source contains synchronized lyrics.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synced: Option<Vec<SyncedLyric>>,
    /// Plain lyric text, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsynced: Option<String>,
    /// Language tag, when present in the source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// One synchronized lyric line.
pub struct SyncedLyric {
    /// Offset from the start of the track in milliseconds.
    pub start_ms: u64,
    /// Lyric text at this offset.
    pub text: String,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// An album reference embedded in track responses.
pub struct AlbumCredit {
    /// Stable global album ID.
    pub id: String,
    /// Album title.
    pub title: String,
    /// The cover for `GET /artwork/{id}`, when there is one this caller may see.
    pub artwork: Option<String>,
}

#[derive(Debug)]
struct TrackRow {
    id: Uuid,
    title_key: String,
    title: String,
    file_id: Uuid,
    file_name: String,
    mime: String,
    size: i64,
    duration_ms: Option<i32>,
    album: Option<(Uuid, String)>,
}

/// Pagination parameters for `GET /albums`.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct AlbumsQuery {
    #[serde(flatten, default)]
    page: PageRequest,
    /// Sort order: `title` (the default) or `year`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct AlbumCursor {
    title_key: String,
    id: Uuid,
    /// The year sort key, [`UNKNOWN_YEAR_KEY`] when the album has no year.
    #[serde(default)]
    year_key: i16,
}

impl AlbumCursor {
    /// The keyset of `album`, read from the same scanned row as its summary.
    fn of(album: &AlbumRow) -> Self {
        Self {
            title_key: album.title_key.clone(),
            id: album.id,
            year_key: album.year.unwrap_or(UNKNOWN_YEAR_KEY),
        }
    }
}

/// Sorts albums without a year after every dated album; the album query's
/// `COALESCE(a.year,32767::smallint)` must use the same value.
const UNKNOWN_YEAR_KEY: i16 = i16::MAX;

/// Album page ordered by title; `$1`/`$2` are the cursor's title key and id,
/// `$3` the batch size.
const ALBUMS_BY_TITLE_SQL: &str = "SELECT a.id, a.title, a.title_key, a.year, a.compilation \
     FROM m_music.albums a \
     WHERE a.household_id=core.current_household() \
       AND ($1::text IS NULL OR (a.title_key, a.id) > ($1,$2)) \
       AND EXISTS (SELECT 1 FROM m_music.tracks t WHERE t.household_id=a.household_id \
         AND t.album_id=a.id AND t.state='indexed' AND t.trashed_at IS NULL) \
     ORDER BY a.title_key, a.id LIMIT $3";

/// Album page ordered by year (undated last), then title; `$4` is the
/// cursor's year key, the rest as in [`ALBUMS_BY_TITLE_SQL`].
const ALBUMS_BY_YEAR_SQL: &str = "SELECT a.id, a.title, a.title_key, a.year, a.compilation \
     FROM m_music.albums a \
     WHERE a.household_id=core.current_household() \
       AND ($1::text IS NULL OR (COALESCE(a.year,32767::smallint), a.title_key, a.id) \
         > ($4::smallint,$1,$2)) \
       AND EXISTS (SELECT 1 FROM m_music.tracks t WHERE t.household_id=a.household_id \
         AND t.album_id=a.id AND t.state='indexed' AND t.trashed_at IS NULL) \
     ORDER BY COALESCE(a.year,32767::smallint), a.title_key, a.id LIMIT $3";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AlbumSort {
    Title,
    Year,
}

fn album_sort(value: Option<&str>) -> Result<AlbumSort, Problem> {
    match value {
        None | Some("title") => Ok(AlbumSort::Title),
        Some("year") => Ok(AlbumSort::Year),
        Some(_) => Err(invalid_sort("title, year")),
    }
}

/// The cursor fingerprint of an album listing in `sort` order. Omitted and
/// explicit `sort=title` are one order, so both hash as an omitted sort.
fn albums_fingerprint(sort: AlbumSort) -> Result<[u8; 32], Problem> {
    query_fingerprint(&AlbumsQuery {
        page: PageRequest::default(),
        sort: (sort == AlbumSort::Year).then(|| "year".to_owned()),
    })
}

fn require_track_sort(value: Option<&str>) -> Result<(), Problem> {
    match value {
        None | Some("title") => Ok(()),
        Some(_) => Err(invalid_sort("title")),
    }
}

fn invalid_sort(allowed: &str) -> Problem {
    Problem::validation([stube_sdk::FieldError::new(
        "/sort",
        format!("must be one of: {allowed}"),
    )])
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
    /// The cover for `GET /artwork/{id}`, when there is one this caller may see.
    pub artwork: Option<String>,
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
    /// The cover for `GET /artwork/{id}`, when there is one this caller may see.
    pub artwork: Option<String>,
}

/// Pagination parameters for `GET /artists`.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct ArtistsQuery {
    #[serde(flatten, default)]
    page: PageRequest,
}

/// Pagination parameters for `GET /genres`.
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct GenresQuery {
    #[serde(flatten, default)]
    page: PageRequest,
}

#[derive(Debug, Deserialize, Serialize)]
struct ArtistCursor {
    name_key: String,
    id: Uuid,
}

#[derive(Debug, Deserialize, Serialize)]
struct GenreCursor {
    name_key: String,
    name: String,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// One caller-visible artist in a paginated response.
pub struct ArtistSummary {
    /// Stable global artist ID.
    pub id: String,
    /// Artist display name.
    pub name: String,
    /// Number of this caller's visible tracks credited to the artist.
    pub track_count: usize,
    /// Number of this caller's visible albums credited to the artist as album artist.
    pub album_count: usize,
    /// The picture for `GET /artwork/{id}`: the artist's own or the cover of their newest album,
    /// of those this caller may see.
    pub artwork: Option<String>,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// A page of caller-visible artist summaries.
pub struct ArtistPage {
    /// This page's artists.
    pub items: Vec<ArtistSummary>,
    /// Sealed cursor for the next page, when more visible artists remain.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// An album associated with a caller-visible artist.
pub struct ArtistAlbum {
    /// Stable global album ID.
    pub id: String,
    /// Album title.
    pub title: String,
    /// Release year when known.
    pub year: Option<i16>,
    /// Number of this artist's visible tracks on the album.
    pub track_count: usize,
    /// The cover for `GET /artwork/{id}`, when there is one this caller may see.
    pub artwork: Option<String>,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// Caller-visible artist details, albums and appearances.
pub struct ArtistDetail {
    /// Stable global artist ID.
    pub id: String,
    /// Artist display name.
    pub name: String,
    /// Number of this caller's visible tracks credited to the artist.
    pub track_count: usize,
    /// Number of this caller's visible albums credited to the artist as album artist.
    pub album_count: usize,
    /// Albums where the artist is an album artist.
    pub albums: Vec<ArtistAlbum>,
    /// Albums where the artist is credited on a track but is not an album artist.
    pub appears_on: Vec<ArtistAlbum>,
    /// The picture for `GET /artwork/{id}`: the artist's own or the cover of their newest album,
    /// of those this caller may see.
    pub artwork: Option<String>,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// One genre from this caller's visible tracks.
pub struct GenreSummary {
    /// Genre name.
    pub name: String,
    /// Number of this caller's visible tracks with this genre.
    pub track_count: usize,
    /// Number of albums with this genre among this caller's visible tracks.
    pub album_count: usize,
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
/// A page of genres from this caller's visible tracks.
pub struct GenrePage {
    /// Caller-visible genres.
    pub items: Vec<GenreSummary>,
    /// Sealed cursor for the next page, when more genres remain.
    pub next_cursor: Option<String>,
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

#[derive(Clone, Debug, Serialize, stube_sdk::openapi::ToSchema)]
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

#[derive(Debug)]
struct ArtistRow {
    id: Uuid,
    name: String,
    name_key: String,
}

#[derive(Debug)]
struct ArtistTrackCredit {
    artist_id: Uuid,
    track_id: Uuid,
    album_id: Option<Uuid>,
    album_artist: bool,
}

#[derive(Default)]
struct ArtistCounts {
    tracks: HashSet<Uuid>,
    albums: HashSet<Uuid>,
}

#[derive(Default)]
struct GenreCounts {
    tracks: HashSet<Uuid>,
    albums: HashSet<Uuid>,
}

/// Returns Music browse routes; GET defaults to the gateway's `music:read` scope.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let mut routes = vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/library",
            get(library_status_route),
            OperationBuilder::new()
                .operation_id(Some("getLibraryStatus"))
                .tag("music")
                .response(
                    "200",
                    json_response_with_description(
                        "LibraryStatus",
                        "The caller's visible library counts and latest successful index time, plus the household's index progress",
                    ),
                )
                .build(),
        )
        .with_components(library_components()),
        RouteSpec::new(
            1,
            Method::POST,
            "/library/rescan",
            post(library_rescan_route),
            OperationBuilder::new()
                .operation_id(Some("rescanLibrary"))
                .tag("music")
                .response(
                    "202",
                    json_response_with_description("RescanJob", "The accepted rescan job"),
                )
                .response(
                    "400",
                    problem_response("The Idempotency-Key header is invalid"),
                )
                .response(
                    "403",
                    problem_response("Household manage permission is required"),
                )
                .build(),
        )
        .with_components(rescan_components())
        .with_meta(
            RouteMeta::rest(&Method::POST)
                .with_idempotency(stube_sdk::route::IdempotencyMode::ReplayAuthorized),
        ),
        RouteSpec::new(
            1,
            Method::GET,
            "/artists",
            get(list_artists_route),
            OperationBuilder::new()
                .operation_id(Some("listArtists"))
                .tag("music")
                .parameter(query_parameter("cursor", Type::String))
                .parameter(query_parameter("limit", Type::Integer))
                .response("200", json_response("ArtistPage"))
                .response("400", problem_response("The artist cursor is invalid"))
                .build(),
        )
        .with_components(artist_components()),
        RouteSpec::new(
            1,
            Method::GET,
            "/genres",
            get(list_genres_route),
            OperationBuilder::new()
                .operation_id(Some("listGenres"))
                .tag("music")
                .parameter(query_parameter("cursor", Type::String))
                .parameter(query_parameter("limit", Type::Integer))
                .response("200", json_response("GenrePage"))
                .response("400", problem_response("The genre cursor is invalid"))
                .build(),
        )
        .with_components(genre_components()),
        RouteSpec::new(
            1,
            Method::GET,
            "/artists/{id}",
            get(detail_artist_route),
            OperationBuilder::new()
                .operation_id(Some("getArtist"))
                .tag("music")
                .parameter(id_parameter("artist"))
                .response("200", json_response("ArtistDetail"))
                .response(
                    "404",
                    problem_response("The artist is missing or not visible"),
                )
                .build(),
        )
        .with_components(artist_components()),
    ];
    routes.extend(track_routes());
    routes.extend(album_routes());
    routes
}

fn track_routes() -> [RouteSpec; 3] {
    [
        RouteSpec::new(
            1,
            Method::GET,
            "/tracks",
            get(list_tracks_route),
            OperationBuilder::new()
                .operation_id(Some("listTracks"))
                .tag("music")
                .parameter(query_parameter("cursor", Type::String))
                .parameter(query_parameter("limit", Type::Integer))
                .parameter(query_parameter("q", Type::String))
                .parameter(query_parameter("file", Type::String))
                .parameter(sort_parameter(&["title"]))
                .response("200", json_response("TrackPage"))
                .response(
                    "400",
                    problem_response("The file filter or sort is invalid"),
                )
                .build(),
        )
        .with_components(track_components()),
        RouteSpec::new(
            1,
            Method::GET,
            "/tracks/{id}",
            get(detail_track_route),
            OperationBuilder::new()
                .operation_id(Some("getTrack"))
                .tag("music")
                .parameter(id_parameter("track"))
                .response("200", json_response("TrackDetail"))
                .response(
                    "404",
                    problem_response("The track is missing or not visible"),
                )
                .build(),
        )
        .with_components(track_components()),
        RouteSpec::new(
            1,
            Method::GET,
            "/tracks/{id}/lyrics",
            get(track_lyrics_route),
            OperationBuilder::new()
                .operation_id(Some("getTrackLyrics"))
                .tag("music")
                .parameter(id_parameter("track"))
                .response(
                    "200",
                    json_response_with_description(
                        "LyricsResponse",
                        "Embedded lyrics for the track",
                    ),
                )
                .response(
                    "404",
                    problem_response("The track is missing or not visible"),
                )
                .build(),
        )
        .with_components(lyrics_components()),
    ]
}

fn album_routes() -> [RouteSpec; 2] {
    [
        RouteSpec::new(
            1,
            Method::GET,
            "/albums",
            get(list_route),
            OperationBuilder::new()
                .operation_id(Some("listMusicAlbums"))
                .tag("music")
                .parameter(query_parameter("cursor", Type::String))
                .parameter(query_parameter("limit", Type::Integer))
                .parameter(sort_parameter(&["title", "year"]))
                .response("200", json_response("AlbumPage"))
                .response("400", problem_response("The sort is invalid"))
                .build(),
        )
        .with_components(album_components()),
        RouteSpec::new(
            1,
            Method::GET,
            "/albums/{id}",
            get(detail_route),
            OperationBuilder::new()
                .operation_id(Some("getMusicAlbum"))
                .tag("music")
                .parameter(id_parameter("album"))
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

fn library_components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;
    let mut components = Components::new();
    components.schemas.insert(
        "LibraryStatus".to_owned(),
        crate::library::LibraryStatus::schema(),
    );
    components.schemas.insert(
        "FailedIndex".to_owned(),
        crate::library::FailedIndex::schema(),
    );
    components.schemas.insert(
        "MountedSongs".to_owned(),
        crate::library::MountedSongs::schema(),
    );
    components
}

#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
struct RescanJob {
    job: String,
}

fn rescan_components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;
    let mut components = Components::new();
    components
        .schemas
        .insert("RescanJob".to_owned(), RescanJob::schema());
    components
}

async fn library_rescan_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let household = principal.household_id();
    let scope = TxScope::from_principal(&principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let household_object = ObjectRef::new("core/household", household.uuid());
    require_household_manage(&ctx, &mut tx, &principal, &household_object).await?;
    if let Some(Extension(stored)) = replay {
        tx.commit().await?;
        let status =
            StatusCode::from_u16(stored.status).map_err(|error| Problem::internal(&error))?;
        let mut response = Response::builder()
            .status(status)
            .body(Body::from(stored.body.clone()))
            .map_err(|error| Problem::internal(&error))?;
        for (name, value) in &stored.headers {
            if let (Ok(name), Ok(value)) = (
                HeaderName::try_from(name.as_str()),
                HeaderValue::try_from(value.as_str()),
            ) {
                response.headers_mut().insert(name, value);
            }
        }
        response.extensions_mut().insert(stored);
        return Ok(response);
    }
    let job = crate::library::enqueue(&ctx, &mut tx)
        .await
        .map_err(|code| {
            if code.as_str() == crate::library::MODULE_DISABLED {
                JobError::ModuleDisabled.into_problem()
            } else {
                Problem::core(CoreProblem::Internal)
            }
        })?;
    let response = RescanJob {
        job: job.to_string(),
    };
    if let Some(Extension(completion)) = completion {
        let body = serde_json::to_vec(&response).map_err(|error| Problem::internal(&error))?;
        completion
            .complete(
                tx.conn(),
                &StoredResponse {
                    status: StatusCode::ACCEPTED.as_u16(),
                    headers: vec![("content-type".to_owned(), "application/json".to_owned())],
                    body: bytes::Bytes::from(body),
                },
            )
            .await?;
    }
    tx.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(response)).into_response())
}

async fn require_household_manage(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    household: &ObjectRef,
) -> Result<(), Problem> {
    if ctx
        .authz()?
        .check(tx, principal, "manage", household)
        .await?
    {
        Ok(())
    } else {
        Err(Problem::core(CoreProblem::Forbidden))
    }
}

async fn library_status_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
) -> Result<Json<crate::library::LibraryStatus>, Problem> {
    let scope = TxScope::from_principal(&principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let status = crate::library::status(&ctx, &mut tx, &principal).await?;
    tx.commit().await?;
    Ok(Json(status))
}

async fn list_tracks_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Query(query): Query<TracksQuery>,
) -> Result<Json<TrackPage>, Problem> {
    Ok(Json(list_tracks(&ctx, &principal, &query).await?))
}

async fn detail_track_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    IdPath(id): IdPath<Track>,
) -> Result<Json<TrackDetail>, Problem> {
    Ok(Json(detail_track(&ctx, &principal, id.uuid()).await?))
}

async fn track_lyrics_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    IdPath(id): IdPath<Track>,
) -> Result<Json<LyricsResponse>, Problem> {
    Ok(Json(get_lyrics(&ctx, &principal, id.uuid()).await?))
}

async fn list_artists_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Query(query): Query<ArtistsQuery>,
) -> Result<Json<ArtistPage>, Problem> {
    Ok(Json(list_artists(&ctx, &principal, &query).await?))
}

async fn list_genres_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Query(query): Query<GenresQuery>,
) -> Result<Json<GenrePage>, Problem> {
    Ok(Json(list_genres(&ctx, &principal, &query).await?))
}

async fn detail_artist_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    IdPath(id): IdPath<Artist>,
) -> Result<Json<ArtistDetail>, Problem> {
    Ok(Json(detail_artist(&ctx, &principal, id.uuid()).await?))
}

/// Lists caller-visible, indexed tracks in stable title order.
///
/// # Errors
///
/// Returns a household, authorization, file-filter, cursor, or database problem.
pub async fn list_tracks(
    ctx: &ModuleCtx,
    principal: &Principal,
    query: &TracksQuery,
) -> Result<TrackPage, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let page = list_tracks_in(ctx, &mut tx, principal, query).await?;
    tx.commit().await?;
    Ok(page)
}

/// [`list_tracks`] inside the caller's transaction.
///
/// # Errors
///
/// Returns authorization, file-filter, cursor, or database problems.
pub async fn list_tracks_in(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    query: &TracksQuery,
) -> Result<TrackPage, Problem> {
    if principal.household_id() != Some(tx.household()) {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    require_track_sort(query.sort.as_deref())?;
    let file_id = query.file.as_deref().map(parse_file_filter).transpose()?;
    let title = query.q.as_deref().map(crate::normalise::key);
    if title.as_deref().is_some_and(|q| q.contains('\0')) {
        return Err(Problem::validation([stube_sdk::FieldError::new(
            "/q",
            "Invalid title",
        )]));
    }
    let fingerprint = query_fingerprint(query)?;
    let after = query
        .page
        .cursor
        .as_deref()
        .map(|cursor| {
            ctx.cursors()
                .open(principal, TRACKS_OP, fingerprint, cursor)
                .and_then(|value| {
                    serde_json::from_value::<TrackCursor>(value).map_err(|error| {
                        Problem::validation([stube_sdk::FieldError::new(
                            "/cursor",
                            error.to_string(),
                        )])
                    })
                })
        })
        .transpose()?;
    let limit = usize::try_from(query.page.limit()).unwrap_or(usize::MAX);
    let (mut visible, has_more) =
        collect_visible_tracks(ctx, tx, principal, file_id, title.as_deref(), after, limit).await?;
    if has_more {
        visible.truncate(limit);
    }
    let next_cursor = if has_more {
        let last = visible
            .last()
            .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
        Some(
            ctx.cursors().seal(
                principal,
                TRACKS_OP,
                fingerprint,
                &serde_json::to_value(TrackCursor {
                    title_key: last.title_key.clone(),
                    id: last.id,
                })
                .map_err(|error| Problem::internal(&error))?,
            )?,
        )
    } else {
        None
    };
    let visible_ids: Vec<_> = visible.iter().map(|track| track.id).collect();
    let artists = track_artists(tx, &visible_ids).await?;
    let seen: Vec<_> = visible
        .iter()
        .filter_map(|track| Some(track.album.as_ref()?.0))
        .collect();
    let covers = artwork_http::of_albums(ctx, tx, principal, &seen).await?;
    let items = visible
        .into_iter()
        .map(|track| TrackSummary {
            id: global_id("track", track.id),
            title: track.title,
            file: files_file_id(track.file_id),
            file_name: track.file_name,
            mime: track.mime,
            size: track.size,
            duration_ms: track.duration_ms,
            album: track.album.map(|album| album_credit(album, &covers)),
            artists: artists.get(&track.id).cloned().unwrap_or_default(),
        })
        .collect();
    Ok(TrackPage { items, next_cursor })
}

/// Lists artists with at least one currently visible, indexed track.
///
/// # Errors
///
/// Returns a household, authorization, cursor, or database problem.
pub async fn list_artists(
    ctx: &ModuleCtx,
    principal: &Principal,
    query: &ArtistsQuery,
) -> Result<ArtistPage, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let page = list_artists_in(ctx, &mut tx, principal, query).await?;
    tx.commit().await?;
    Ok(page)
}

/// [`list_artists`] inside the caller's transaction.
///
/// # Errors
///
/// Returns authorization, cursor, or database problems.
pub async fn list_artists_in(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    query: &ArtistsQuery,
) -> Result<ArtistPage, Problem> {
    if principal.household_id() != Some(tx.household()) {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let fingerprint = query_fingerprint(query)?;
    let after = query
        .page
        .cursor
        .as_deref()
        .map(|cursor| {
            ctx.cursors()
                .open(principal, ARTISTS_OP, fingerprint, cursor)
                .and_then(|value| {
                    serde_json::from_value::<ArtistCursor>(value).map_err(|error| {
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
        let rows = sqlx::query_as::<_, (Uuid, String, String)>(
            "SELECT ar.id,ar.name,ar.name_key FROM m_music.artists ar \
             WHERE ar.household_id=core.current_household() \
               AND ($1::text IS NULL OR (ar.name_key,ar.id)>($1,$2)) \
               AND (EXISTS (SELECT 1 FROM m_music.album_artists aa \
                     JOIN m_music.tracks t ON t.household_id=aa.household_id AND t.album_id=aa.album_id \
                     WHERE aa.household_id=ar.household_id AND aa.artist_id=ar.id \
                       AND t.state='indexed' AND t.trashed_at IS NULL) \
                 OR EXISTS (SELECT 1 FROM m_music.track_artists ta \
                     JOIN m_music.tracks t ON t.household_id=ta.household_id AND t.id=ta.track_id \
                     WHERE ta.household_id=ar.household_id AND ta.artist_id=ar.id AND ta.role='artist' \
                       AND t.state='indexed' AND t.trashed_at IS NULL)) \
             ORDER BY ar.name_key,ar.id LIMIT $3",
        )
        .bind(scan_after.as_ref().map(|key| key.name_key.as_str()))
        .bind(scan_after.as_ref().map_or(Uuid::nil(), |key| key.id))
        .bind(i64::try_from(MAX_BATCH).unwrap_or(i64::MAX))
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?
        .into_iter()
        .map(|(id, name, name_key)| ArtistRow { id, name, name_key })
        .collect::<Vec<_>>();
        if rows.is_empty() {
            break;
        }
        let batch_len = rows.len();
        scan_after = rows.last().map(|artist| ArtistCursor {
            name_key: artist.name_key.clone(),
            id: artist.id,
        });
        visible.extend(seen_artists(ctx, tx, principal, &rows).await?);
        if batch_len < MAX_BATCH {
            break;
        }
    }
    let next_cursor = if visible.len() > limit {
        visible.truncate(limit);
        let (cursor, ..) = visible
            .last()
            .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
        Some(ctx.cursors().seal(
            principal,
            ARTISTS_OP,
            fingerprint,
            &serde_json::to_value(cursor).map_err(|error| Problem::internal(&error))?,
        )?)
    } else {
        None
    };
    let seen = visible
        .iter()
        .flat_map(|(artist, _, count)| count.tracks.iter().map(|track| (artist.id, *track)))
        .collect();
    let pictures = artwork_http::of_artists(tx, seen).await?;
    let items = visible
        .into_iter()
        .map(|(artist, name, count)| ArtistSummary {
            id: global_id("artist", artist.id),
            name,
            track_count: count.tracks.len(),
            album_count: count.albums.len(),
            artwork: artwork(pictures.get(&artist.id)),
        })
        .collect();
    Ok(ArtistPage { items, next_cursor })
}

/// Lists genres and counts from the caller's visible, indexed tracks.
///
/// # Errors
///
/// Returns a household, authorization, cursor, or database problem.
pub async fn list_genres(
    ctx: &ModuleCtx,
    principal: &Principal,
    query: &GenresQuery,
) -> Result<GenrePage, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let page = list_genres_in(ctx, &mut tx, principal, query).await?;
    tx.commit().await?;
    Ok(page)
}

/// [`list_genres`] inside the caller's transaction.
///
/// # Errors
///
/// Returns authorization, cursor, or database problems.
pub async fn list_genres_in(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    query: &GenresQuery,
) -> Result<GenrePage, Problem> {
    if principal.household_id() != Some(tx.household()) {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let fingerprint = query_fingerprint(query)?;
    let after = open_genre_cursor(ctx, principal, query, fingerprint)?;
    let counts = visible_genre_counts(ctx, tx, principal).await?;
    genre_page(
        ctx,
        principal,
        fingerprint,
        after.as_ref(),
        counts,
        usize::try_from(query.page.limit()).unwrap_or(usize::MAX),
    )
}

fn open_genre_cursor(
    ctx: &ModuleCtx,
    principal: &Principal,
    query: &GenresQuery,
    fingerprint: [u8; 32],
) -> Result<Option<GenreCursor>, Problem> {
    query
        .page
        .cursor
        .as_deref()
        .map(|cursor| {
            ctx.cursors()
                .open(principal, GENRES_OP, fingerprint, cursor)
                .and_then(|value| {
                    serde_json::from_value::<GenreCursor>(value).map_err(|error| {
                        Problem::validation([stube_sdk::FieldError::new(
                            "/cursor",
                            error.to_string(),
                        )])
                    })
                })
        })
        .transpose()
}

async fn visible_genre_counts(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
) -> Result<BTreeMap<(String, String), GenreCounts>, Problem> {
    let mut counts = BTreeMap::<(String, String), GenreCounts>::new();
    let mut scan_after = None;
    loop {
        let tracks = sqlx::query_as::<_, (Uuid, Option<Uuid>, Vec<String>, Vec<String>)>(
            "SELECT t.id,t.album_id,t.genres,COALESCE(a.genres,'{}') FROM m_music.tracks t \
             LEFT JOIN m_music.albums a ON a.household_id=t.household_id AND a.id=t.album_id \
             WHERE t.household_id=core.current_household() AND t.state='indexed' \
               AND t.trashed_at IS NULL AND cardinality(t.genres)>0 \
               AND ($1::uuid IS NULL OR t.id>$1) \
             ORDER BY t.id LIMIT $2",
        )
        .bind(scan_after)
        .bind(i64::try_from(MAX_BATCH).unwrap_or(i64::MAX))
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        if tracks.is_empty() {
            break;
        }
        let batch_len = tracks.len();
        scan_after = tracks.last().map(|(id, ..)| *id);
        let track_ids: Vec<_> = tracks.iter().map(|(id, ..)| *id).collect();
        let visible = visibility::candidates(ctx.authz()?, tx, principal, &track_ids).await?;
        for (track_id, album_id, genres, album_genres) in tracks {
            if !visible.contains(&track_id) {
                continue;
            }
            for name in genres {
                // An album does not show the genres of a track that does not decide it.
                let album_id = album_id.filter(|_| album_genres.contains(&name));
                let name_key = name.to_lowercase();
                let count = counts.entry((name_key, name)).or_default();
                count.tracks.insert(track_id);
                if let Some(album_id) = album_id {
                    count.albums.insert(album_id);
                }
            }
        }
        if batch_len < MAX_BATCH {
            break;
        }
    }
    Ok(counts)
}

fn genre_page(
    ctx: &ModuleCtx,
    principal: &Principal,
    fingerprint: [u8; 32],
    after: Option<&GenreCursor>,
    counts: BTreeMap<(String, String), GenreCounts>,
    limit: usize,
) -> Result<GenrePage, Problem> {
    let mut items: Vec<_> = counts
        .into_iter()
        .filter(|((name_key, name), _)| {
            after.is_none_or(|cursor| {
                (name_key.as_str(), name.as_str())
                    > (cursor.name_key.as_str(), cursor.name.as_str())
            })
        })
        .map(|((name_key, name), count)| {
            (
                GenreSummary {
                    name: name.clone(),
                    track_count: count.tracks.len(),
                    album_count: count.albums.len(),
                },
                GenreCursor { name_key, name },
            )
        })
        .take(limit.saturating_add(1))
        .collect();
    let next_cursor = if items.len() > limit {
        items.truncate(limit);
        let (_, cursor) = items
            .last()
            .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
        Some(ctx.cursors().seal(
            principal,
            GENRES_OP,
            fingerprint,
            &serde_json::to_value(cursor).map_err(|error| Problem::internal(&error))?,
        )?)
    } else {
        None
    };
    Ok(GenrePage {
        items: items.into_iter().map(|(genre, _)| genre).collect(),
        next_cursor,
    })
}

/// Those of `artists` this caller sees, with their name and what the caller sees of them.
async fn seen_artists(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    artists: &[ArtistRow],
) -> Result<Vec<(ArtistCursor, String, ArtistCounts)>, Problem> {
    let ids: Vec<_> = artists.iter().map(|artist| artist.id).collect();
    let credits = artist_track_credits(tx, &ids).await?;
    let track_ids: Vec<_> = credits.iter().map(|credit| credit.track_id).collect();
    let allowed = visibility::candidates(ctx.authz()?, tx, principal, &track_ids).await?;
    let mut counts = HashMap::<Uuid, ArtistCounts>::new();
    for credit in credits {
        if !allowed.contains(&credit.track_id) {
            continue;
        }
        let count = counts.entry(credit.artist_id).or_default();
        count.tracks.insert(credit.track_id);
        if credit.album_artist
            && let Some(album_id) = credit.album_id
        {
            count.albums.insert(album_id);
        }
    }
    Ok(artists
        .iter()
        .filter_map(|artist| {
            let count = counts.remove(&artist.id)?;
            let cursor = ArtistCursor {
                name_key: artist.name_key.clone(),
                id: artist.id,
            };
            Some((cursor, artist.name.clone(), count))
        })
        .collect())
}

async fn collect_visible_tracks(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    file_id: Option<Uuid>,
    title: Option<&str>,
    after: Option<TrackCursor>,
    limit: usize,
) -> Result<(Vec<TrackRow>, bool), Problem> {
    let mut visible = Vec::with_capacity(limit.saturating_add(1));
    let mut scan_after = after;
    while visible.len() <= limit {
        let rows = sqlx::query_as::<_, (Uuid, String, String, Uuid, String, String, i64, Option<i32>, Option<Uuid>, Option<String>)>(
            "SELECT t.id,t.title_key,t.title,t.file_id,t.file_name,t.mime,t.size,t.duration_ms,a.id,a.title \
             FROM m_music.tracks t \
             LEFT JOIN m_music.albums a ON a.household_id=t.household_id AND a.id=t.album_id \
             WHERE t.household_id=core.current_household() AND t.state='indexed' AND t.trashed_at IS NULL \
               AND ($1::uuid IS NULL OR t.file_id=$1) \
               AND ($5::text IS NULL OR strpos(t.title_key,$5)>0) \
               AND ($2::text IS NULL OR (t.title_key,t.id) > ($2,$3)) \
             ORDER BY t.title_key,t.id LIMIT $4",
        )
        .bind(file_id)
        .bind(scan_after.as_ref().map(|key| key.title_key.as_str()))
        .bind(scan_after.as_ref().map_or(Uuid::nil(), |key| key.id))
        .bind(i64::try_from(MAX_BATCH).unwrap_or(i64::MAX))
        .bind(title)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        if rows.is_empty() {
            break;
        }
        let batch_len = rows.len();
        let batch: Vec<TrackRow> = rows
            .into_iter()
            .map(
                |(
                    id,
                    title_key,
                    title,
                    file_id,
                    file_name,
                    mime,
                    size,
                    duration_ms,
                    album_id,
                    album_title,
                )| TrackRow {
                    id,
                    title_key,
                    title,
                    file_id,
                    file_name,
                    mime,
                    size,
                    duration_ms,
                    album: album_id.zip(album_title),
                },
            )
            .collect();
        scan_after = batch.last().map(|track| TrackCursor {
            title_key: track.title_key.clone(),
            id: track.id,
        });
        let ids: Vec<_> = batch.iter().map(|track| track.id).collect();
        let allowed = visibility::candidates(ctx.authz()?, tx, principal, &ids).await?;
        visible.extend(
            batch
                .into_iter()
                .filter(|track| allowed.contains(&track.id)),
        );
        if batch_len < MAX_BATCH {
            break;
        }
    }

    let has_more = visible.len() > limit;
    Ok((visible, has_more))
}

/// Returns one track only when the caller can view its Files source.
///
/// # Errors
///
/// Returns `not-found` for a missing, pending, trashed, or invisible track.
pub async fn detail_track(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
) -> Result<TrackDetail, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let detail = detail_track_in(ctx, &mut tx, principal, id).await?;
    tx.commit().await?;
    Ok(detail)
}

/// [`detail_track`] inside the caller's transaction.
///
/// # Errors
///
/// Returns `not-found` for a missing, pending, trashed, or invisible track.
pub async fn detail_track_in(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<TrackDetail, Problem> {
    require_track_view(ctx, tx, principal, id).await?;
    let row = sqlx::query_as::<_, (String, Uuid, String, String, i64, Option<i32>, Option<i16>, Vec<String>, Option<String>, Option<i32>, Option<i16>, Option<i16>, i64, Option<Uuid>, Option<String>)>(
        "SELECT t.title,t.file_id,t.file_name,t.mime,t.size,t.duration_ms,t.year,t.genres,t.codec,t.bitrate_kbps,t.disc_no,t.track_no,t.revision,a.id,a.title \
         FROM m_music.tracks t LEFT JOIN m_music.albums a ON a.household_id=t.household_id AND a.id=t.album_id \
         WHERE t.household_id=core.current_household() AND t.id=$1 AND t.state='indexed' AND t.trashed_at IS NULL",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let artists = track_artists(tx, &[id]).await?;
    let covers = artwork_http::of_albums(ctx, tx, principal, row.13.as_slice()).await?;
    let album = row.13.zip(row.14).map(|album| album_credit(album, &covers));
    Ok(TrackDetail {
        id: global_id("track", id),
        title: row.0,
        file: files_file_id(row.1),
        file_name: row.2,
        mime: row.3,
        size: row.4,
        duration_ms: row.5,
        year: row.6,
        genres: row.7,
        codec: row.8,
        bitrate_kbps: row.9,
        disc: row.10,
        track: row.11,
        revision: row.12,
        album,
        artists: artists.get(&id).cloned().unwrap_or_default(),
    })
}

/// Returns embedded lyrics only when the caller can view the track's Files source.
///
/// # Errors
///
/// Returns `not-found` for a missing, pending, trashed, or invisible track.
pub async fn get_lyrics(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
) -> Result<LyricsResponse, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let lyrics = get_lyrics_in(ctx, &mut tx, principal, id).await?;
    tx.commit().await?;
    Ok(lyrics)
}

/// [`get_lyrics`] inside the caller's transaction.
///
/// # Errors
///
/// Returns `not-found` for a missing, pending, trashed, or invisible track.
pub async fn get_lyrics_in(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<LyricsResponse, Problem> {
    require_track_view(ctx, tx, principal, id).await?;
    let stored = sqlx::query_scalar::<_, Option<serde_json::Value>>(
        "SELECT lyrics FROM m_music.tracks \
         WHERE household_id=core.current_household() AND id=$1 \
           AND state='indexed' AND trashed_at IS NULL",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let fields = stored.as_ref().and_then(serde_json::Value::as_object);
    let unsynced = fields
        .and_then(|fields| fields.get("lyrics"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let synced = fields
        .and_then(|fields| fields.get("synced"))
        .and_then(serde_json::Value::as_str)
        .map(parse_synced_lyrics)
        .transpose()
        .map_err(|error| Problem::internal(&error))?
        .filter(|lines| !lines.is_empty());
    let lang = fields
        .and_then(|fields| fields.get("lang"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    Ok(LyricsResponse {
        synced,
        unsynced,
        lang,
    })
}

pub(crate) async fn require_track_view(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<(), Problem> {
    if principal.household_id() != Some(tx.household()) {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    ctx.authz()?
        .access(tx, principal, "view", &ObjectRef::new("music/track", id))
        .await
        .map_err(Problem::from)?
        .require()?;
    Ok(())
}

fn parse_synced_lyrics(value: &str) -> Result<Vec<SyncedLyric>, std::io::Error> {
    let mut lines = Vec::new();
    let mut output_bytes = 0;
    let mut timestamps = Vec::new();
    let mut text = String::new();
    for line in value.split_terminator('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let mut remaining = line.trim();
        let mut line_timestamps = Vec::new();
        while let Some(timestamp) = remaining.strip_prefix('[') {
            let Some((timestamp, text)) = timestamp.split_once(']') else {
                break;
            };
            let Some(start_ms) = parse_lyric_timestamp(timestamp) else {
                break;
            };
            line_timestamps.push(start_ms);
            remaining = text;
        }
        if line_timestamps.is_empty() {
            if !timestamps.is_empty() {
                text.push('\n');
                text.push_str(line);
            }
            continue;
        }
        append_synced_lyrics(&mut lines, &mut output_bytes, &timestamps, &text)?;
        timestamps = line_timestamps;
        remaining.clone_into(&mut text);
    }
    append_synced_lyrics(&mut lines, &mut output_bytes, &timestamps, &text)?;
    lines.sort_by_key(|line| line.start_ms);
    Ok(lines)
}

fn append_synced_lyrics(
    lines: &mut Vec<SyncedLyric>,
    output_bytes: &mut usize,
    timestamps: &[u64],
    text: &str,
) -> Result<(), std::io::Error> {
    if timestamps.is_empty() || text.is_empty() {
        return Ok(());
    }
    let line_bytes = size_of::<SyncedLyric>()
        .checked_add(text.len())
        .ok_or_else(|| std::io::Error::other("synchronized lyrics exceed response limit"))?;
    let next_output_bytes = line_bytes
        .checked_mul(timestamps.len())
        .and_then(|bytes| output_bytes.checked_add(bytes))
        .ok_or_else(|| std::io::Error::other("synchronized lyrics exceed response limit"))?;
    if next_output_bytes > MAX_PARSED_SYNCED_LYRICS_BYTES {
        return Err(std::io::Error::other(
            "synchronized lyrics exceed response limit",
        ));
    }
    lines
        .try_reserve_exact(timestamps.len())
        .map_err(std::io::Error::other)?;
    lines.extend(timestamps.iter().copied().map(|start_ms| SyncedLyric {
        start_ms,
        text: text.to_owned(),
    }));
    *output_bytes = next_output_bytes;
    Ok(())
}

fn parse_lyric_timestamp(value: &str) -> Option<u64> {
    let (minutes, seconds) = value.split_once(':')?;
    let minutes = minutes.parse::<u64>().ok()?;
    let (seconds, fraction) = seconds
        .split_once('.')
        .map_or((seconds, None), |(seconds, fraction)| {
            (seconds, Some(fraction))
        });
    let seconds = seconds.parse::<u64>().ok()?;
    if seconds >= 60 {
        return None;
    }
    let millis = match fraction {
        Some(fraction) if !fraction.is_empty() && fraction.len() <= 3 => {
            let precision = fraction.len();
            let fraction = fraction.parse::<u64>().ok()?;
            match precision {
                1 => fraction * 100,
                2 => fraction * 10,
                _ => fraction,
            }
        }
        Some(_) => return None,
        None => 0,
    };
    minutes
        .checked_mul(60_000)?
        .checked_add(seconds.checked_mul(1_000)?)?
        .checked_add(millis)
}

/// Returns one caller-visible artist, albums and appearances.
///
/// # Errors
///
/// Returns `not-found` for a missing artist or one with no visible, indexed tracks.
pub async fn detail_artist(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
) -> Result<ArtistDetail, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let detail = detail_artist_in(ctx, &mut tx, principal, id).await?;
    tx.commit().await?;
    Ok(detail)
}

/// [`detail_artist`] inside the caller's transaction.
///
/// # Errors
///
/// Returns `not-found` for a missing artist or one with no visible, indexed tracks.
pub async fn detail_artist_in(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<ArtistDetail, Problem> {
    if principal.household_id() != Some(tx.household()) {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let credits = artist_track_credits(tx, &[id]).await?;
    let track_ids: Vec<_> = credits.iter().map(|credit| credit.track_id).collect();
    let allowed = visibility::candidates(ctx.authz()?, tx, principal, &track_ids).await?;
    let visible: Vec<_> = credits
        .into_iter()
        .filter(|credit| allowed.contains(&credit.track_id))
        .collect();
    if visible.is_empty() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let name = sqlx::query_scalar::<_, String>(
        "SELECT name FROM m_music.artists WHERE household_id=core.current_household() AND id=$1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let track_count = visible
        .iter()
        .map(|credit| credit.track_id)
        .collect::<HashSet<_>>()
        .len();
    let seen = visible.iter().map(|credit| (id, credit.track_id)).collect();
    let picture = artwork_http::of_artists(tx, seen).await?.remove(&id);
    let mut albums = HashMap::<Uuid, HashSet<Uuid>>::new();
    let mut appears_on = HashMap::<Uuid, HashSet<Uuid>>::new();
    for credit in visible {
        let Some(album_id) = credit.album_id else {
            continue;
        };
        let collection = if credit.album_artist {
            &mut albums
        } else {
            &mut appears_on
        };
        collection
            .entry(album_id)
            .or_default()
            .insert(credit.track_id);
    }
    let album_ids: Vec<_> = albums.keys().chain(appears_on.keys()).copied().collect();
    let album_rows = sqlx::query_as::<_, (Uuid, String, Option<i16>)>(
        "SELECT id,title,year FROM m_music.albums \
         WHERE household_id=core.current_household() AND id=ANY($1) \
         ORDER BY title_key,id",
    )
    .bind(&album_ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let covers = artwork_http::of_albums(ctx, tx, principal, &album_ids).await?;
    let mut artist_albums = Vec::new();
    let mut artist_appears_on = Vec::new();
    for (album_id, title, year) in album_rows {
        if let Some(tracks) = albums.get(&album_id) {
            artist_albums.push(ArtistAlbum {
                id: global_id("album", album_id),
                title: title.clone(),
                year,
                track_count: tracks.len(),
                artwork: artwork(covers.get(&album_id)),
            });
        }
        if let Some(tracks) = appears_on.get(&album_id) {
            artist_appears_on.push(ArtistAlbum {
                id: global_id("album", album_id),
                title,
                year,
                track_count: tracks.len(),
                artwork: artwork(covers.get(&album_id)),
            });
        }
    }
    let album_count = artist_albums.len();
    Ok(ArtistDetail {
        id: global_id("artist", id),
        name,
        track_count,
        album_count,
        albums: artist_albums,
        appears_on: artist_appears_on,
        artwork: artwork(picture.as_ref()),
    })
}

async fn artist_track_credits(
    tx: &mut stube_sdk::HouseholdTx,
    artist_ids: &[Uuid],
) -> Result<Vec<ArtistTrackCredit>, Problem> {
    if artist_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query_as::<_, (Uuid, Uuid, Option<Uuid>, bool)>(
        "SELECT credits.artist_id,credits.track_id,credits.album_id,credits.album_artist \
         FROM ( \
           SELECT aa.artist_id,t.id AS track_id,t.album_id,true AS album_artist \
           FROM m_music.album_artists aa \
           JOIN m_music.tracks t ON t.household_id=aa.household_id AND t.album_id=aa.album_id \
           WHERE aa.household_id=core.current_household() AND aa.artist_id=ANY($1) \
             AND t.state='indexed' AND t.trashed_at IS NULL \
           UNION \
           SELECT ta.artist_id,t.id AS track_id,t.album_id, \
             EXISTS (SELECT 1 FROM m_music.album_artists aa \
               WHERE aa.household_id=ta.household_id AND aa.album_id=t.album_id \
                 AND aa.artist_id=ta.artist_id) AS album_artist \
           FROM m_music.track_artists ta \
           JOIN m_music.tracks t ON t.household_id=ta.household_id AND t.id=ta.track_id \
           WHERE ta.household_id=core.current_household() AND ta.artist_id=ANY($1) \
             AND ta.role='artist' AND t.state='indexed' AND t.trashed_at IS NULL \
         ) AS credits ORDER BY credits.artist_id,credits.track_id",
    )
    .bind(artist_ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(rows
        .into_iter()
        .map(
            |(artist_id, track_id, album_id, album_artist)| ArtistTrackCredit {
                artist_id,
                track_id,
                album_id,
                album_artist,
            },
        )
        .collect())
}

fn parse_file_filter(value: &str) -> Result<Uuid, Problem> {
    let file: GlobalId = value.parse::<GlobalId>().map_err(|error| {
        Problem::validation([stube_sdk::FieldError::new("/file", error.to_string())])
    })?;
    if file.module() != "files" || file.type_name() != "file" {
        return Err(Problem::validation([stube_sdk::FieldError::new(
            "/file",
            "must identify a Files file",
        )]));
    }
    Ok(file.uuid())
}

async fn track_artists(
    tx: &mut stube_sdk::HouseholdTx,
    track_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<ArtistCredit>>, Problem> {
    if track_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let credits = sqlx::query_as::<_, (Uuid, Uuid, String)>(
        "SELECT ta.track_id,a.id,ta.credited_name FROM m_music.track_artists ta \
         JOIN m_music.artists a ON a.household_id=ta.household_id AND a.id=ta.artist_id \
         WHERE ta.household_id=core.current_household() AND ta.track_id=ANY($1) AND ta.role='artist' \
         ORDER BY ta.track_id,ta.position",
    )
    .bind(track_ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut by_track: HashMap<Uuid, Vec<ArtistCredit>> = HashMap::new();
    for (track_id, artist_id, name) in credits {
        by_track.entry(track_id).or_default().push(ArtistCredit {
            id: global_id("artist", artist_id),
            name,
        });
    }
    Ok(by_track)
}

pub(crate) fn track_components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;
    let mut components = album_components();
    components
        .schemas
        .insert("TrackSummary".to_owned(), TrackSummary::schema());
    components
        .schemas
        .insert("TrackPage".to_owned(), TrackPage::schema());
    components
        .schemas
        .insert("TrackDetail".to_owned(), TrackDetail::schema());
    components
        .schemas
        .insert("AlbumCredit".to_owned(), AlbumCredit::schema());
    components
}

fn lyrics_components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;
    let mut components = Components::new();
    components
        .schemas
        .insert("LyricsResponse".to_owned(), LyricsResponse::schema());
    components
        .schemas
        .insert("SyncedLyric".to_owned(), SyncedLyric::schema());
    components
}

pub(crate) fn artist_components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;
    let mut components = Components::new();
    components
        .schemas
        .insert("ArtistSummary".to_owned(), ArtistSummary::schema());
    components
        .schemas
        .insert("ArtistPage".to_owned(), ArtistPage::schema());
    components
        .schemas
        .insert("ArtistAlbum".to_owned(), ArtistAlbum::schema());
    components
        .schemas
        .insert("ArtistDetail".to_owned(), ArtistDetail::schema());
    components
}

fn genre_components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;
    let mut components = Components::new();
    components
        .schemas
        .insert("GenreSummary".to_owned(), GenreSummary::schema());
    components
        .schemas
        .insert("GenrePage".to_owned(), GenrePage::schema());
    components
}

fn files_file_id(id: Uuid) -> String {
    GlobalId::from_parts("files", "file", id)
        .map_or_else(|_| format!("stube:files:file:{id}"), |id| id.to_string())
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
    let sort = album_sort(query.sort.as_deref())?;
    let fingerprint = albums_fingerprint(sort)?;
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
    let albums_sql = match sort {
        AlbumSort::Title => ALBUMS_BY_TITLE_SQL,
        AlbumSort::Year => ALBUMS_BY_YEAR_SQL,
    };
    while visible.len() <= limit {
        let mut batch_query =
            sqlx::query_as::<_, (Uuid, String, String, Option<i16>, bool)>(albums_sql)
                .bind(scan_after.as_ref().map(|key| key.title_key.as_str()))
                .bind(scan_after.as_ref().map_or(Uuid::nil(), |key| key.id))
                .bind(i64::try_from(MAX_BATCH).unwrap_or(i64::MAX));
        if sort == AlbumSort::Year {
            batch_query = batch_query.bind(scan_after.as_ref().map_or(0, |key| key.year_key));
        }
        let rows = batch_query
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
        scan_after = albums.last().map(AlbumCursor::of);
        let summaries = visible_summaries(ctx, tx, principal, &albums).await?;
        visible.extend(summaries);
        if albums.len() < MAX_BATCH {
            break;
        }
    }
    let next_cursor = if visible.len() > limit {
        visible.truncate(limit);
        let (last, _) = visible
            .last()
            .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
        Some(ctx.cursors().seal(
            principal,
            ALBUMS_OP,
            fingerprint,
            &serde_json::to_value(last).map_err(|error| Problem::internal(&error))?,
        )?)
    } else {
        None
    };
    let seen: Vec<_> = visible.iter().map(|(album, _)| album.id).collect();
    let covers = artwork_http::of_albums(ctx, tx, principal, &seen).await?;
    let items = visible
        .into_iter()
        .map(|(album, summary)| AlbumSummary {
            artwork: artwork(covers.get(&album.id)),
            ..summary
        })
        .collect();
    Ok(AlbumPage { items, next_cursor })
}

fn json_response(name: &str) -> ApiResponse {
    json_response_with_description(name, "The caller-visible album data")
}

fn json_response_with_description(name: &str, description: &str) -> ApiResponse {
    let mut response = ApiResponse::new(description);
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

fn sort_parameter(values: &[&str]) -> Parameter {
    Parameter::builder()
        .name("sort")
        .parameter_in(ParameterIn::Query)
        .required(Required::False)
        .schema(Some(Schema::Object(
            ObjectBuilder::new()
                .schema_type(Type::String)
                .enum_values(Some(values.iter().copied()))
                .build(),
        )))
        .build()
}

/// The `{id}` of a path that names a Music `kind`.
pub(crate) fn id_parameter(kind: &str) -> Parameter {
    Parameter::builder()
        .name("id")
        .description(Some(format!(
            "The {kind}'s full ID, `stube:music:{kind}:<uuid>`; the UUID alone is not found"
        )))
        .parameter_in(ParameterIn::Path)
        .required(Required::True)
        .schema(Some(Schema::Object(
            ObjectBuilder::new().schema_type(Type::String).build(),
        )))
        .build()
}

pub(crate) fn album_components() -> Components {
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

/// Those of `albums` this caller sees; their `artwork` is still to be named.
async fn visible_summaries(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    principal: &Principal,
    albums: &[AlbumRow],
) -> Result<Vec<(AlbumCursor, AlbumSummary)>, Problem> {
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
            counts.get(&album.id).map(|(count, duration)| {
                let summary = AlbumSummary {
                    id: global_id("album", album.id),
                    title: album.title.clone(),
                    year: album.year,
                    compilation: album.compilation,
                    track_count: *count,
                    duration_ms: *duration,
                    artwork: None,
                };
                (AlbumCursor::of(album), summary)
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
    let tracks = sqlx::query_as::<_, (Uuid,String,Option<i16>,Option<String>,Option<i16>,Option<i32>,Option<Uuid>)>(
        "SELECT id,title,disc_no,disc_subtitle,track_no,duration_ms,link_id FROM m_music.tracks \
         WHERE household_id=core.current_household() AND album_id=$1 AND state='indexed' AND trashed_at IS NULL \
         ORDER BY COALESCE(disc_no,1),COALESCE(track_no,32767),title_key,id",
    ).bind(id).fetch_all(tx.conn()).await.map_err(|error| Problem::internal(&error))?;
    let candidates: Vec<_> = tracks.iter().map(|(id, ..)| *id).collect();
    let allowed = visibility::candidates(ctx.authz()?, tx, principal, &candidates).await?;
    if allowed.is_empty() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let mut visible_tracks: Vec<_> = tracks
        .into_iter()
        .filter(|(track_id, ..)| allowed.contains(track_id))
        .collect();
    let ids: Vec<_> = visible_tracks.iter().map(|(id, ..)| *id).collect();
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
    let links = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT link_id FROM m_music.tracks \
         WHERE household_id=core.current_household() AND album_id=$1 AND trashed_at IS NULL",
    )
    .bind(id)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let leading = crate::origin::leading(links);
    let mut discs: BTreeMap<i16, Disc> = BTreeMap::new();
    let mut named = HashSet::new();
    let mut duration_ms = 0_i64;
    for (track_id, title, disc_no, subtitle, track_no, duration, link) in visible_tracks.drain(..) {
        duration_ms += i64::from(duration.unwrap_or_default());
        let number = disc_no.unwrap_or(1);
        let disc = discs.entry(number).or_insert_with(|| Disc {
            number,
            subtitle: None,
            tracks: Vec::new(),
        });
        // The first track of the disc names it, of those that decide what the album shows.
        if link == leading && named.insert(number) {
            disc.subtitle = subtitle;
        }
        disc.tracks.push(AlbumTrack {
            id: global_id("track", track_id),
            title,
            track_number: track_no,
            duration_ms: duration,
            artists: by_track.remove(&track_id).unwrap_or_default(),
        });
    }
    let track_count = allowed.len();
    let covers = artwork_http::of_albums(ctx, tx, principal, &[id]).await?;
    Ok(AlbumDetail {
        id: global_id("album", id),
        title: row.0,
        year: row.1,
        compilation: row.2,
        track_count,
        duration_ms,
        discs: discs.into_values().collect(),
        artwork: artwork(covers.get(&id)),
    })
}

fn artwork(id: Option<&Uuid>) -> Option<String> {
    id.map(|id| global_id("artwork", *id))
}

fn album_credit((id, title): (Uuid, String), covers: &HashMap<Uuid, Uuid>) -> AlbumCredit {
    AlbumCredit {
        id: global_id("album", id),
        title,
        artwork: artwork(covers.get(&id)),
    }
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
    use stube_sdk::{HouseholdId, Principal, Problem};
    use uuid::Uuid;

    use super::{
        ALBUMS_OP, AlbumCursor, AlbumRow, AlbumSort, AlbumsQuery, ArtistsQuery, GenresQuery,
        TracksQuery, UNKNOWN_YEAR_KEY, album_sort, albums_fingerprint, detail_artist_in, detail_in,
        detail_track_in, get_lyrics_in, list_artists_in, list_genres_in, list_in, list_tracks_in,
        query_fingerprint,
    };
    use crate::music_test_common as common;

    #[test]
    fn track_list_and_detail_routes_are_registered() {
        let routes = super::routes();
        assert!(routes.iter().any(|route| route.path == "/tracks"));
        assert!(routes.iter().any(|route| route.path == "/tracks/{id}"));
        assert!(
            routes
                .iter()
                .any(|route| route.path == "/tracks/{id}/lyrics")
        );
    }

    #[test]
    fn artist_list_and_detail_routes_are_registered() {
        let routes = super::routes();
        assert!(routes.iter().any(|route| route.path == "/artists"));
        assert!(routes.iter().any(|route| route.path == "/artists/{id}"));
    }

    #[test]
    fn genre_list_route_is_registered() {
        assert!(super::routes().iter().any(|route| route.path == "/genres"));
    }

    #[test]
    fn album_list_and_detail_routes_are_registered() {
        let routes = super::routes();
        for (path, operation_id) in [
            ("/albums", "listMusicAlbums"),
            ("/albums/{id}", "getMusicAlbum"),
        ] {
            let route = routes
                .iter()
                .find(|route| route.method == http::Method::GET && route.path == path)
                .unwrap_or_else(|| panic!("{path} route is registered"));
            assert_eq!(route.op.operation_id.as_deref(), Some(operation_id));
        }
    }

    fn response_description<'a>(route: &'a stube_sdk::RouteSpec, status: &str) -> &'a str {
        match &route.op.responses.responses[status] {
            stube_sdk::openapi::openapi::RefOr::T(response) => &response.description,
            stube_sdk::openapi::openapi::RefOr::Ref(_) => panic!("{status} is a reference"),
        }
    }

    #[test]
    fn library_status_route_is_registered() {
        let route = super::routes()
            .into_iter()
            .find(|route| route.method == http::Method::GET && route.path == "/library")
            .expect("library status route is registered");
        assert_eq!(route.op.operation_id.as_deref(), Some("getLibraryStatus"));
        assert!(response_description(&route, "200").contains("index progress"));
    }

    #[test]
    fn library_rescan_route_is_write_scoped_and_replayed() {
        let route = super::routes()
            .into_iter()
            .find(|route| route.method == http::Method::POST && route.path == "/library/rescan")
            .expect("library rescan route is registered");
        assert_eq!(route.op.operation_id.as_deref(), Some("rescanLibrary"));
        assert_eq!(route.meta.scope, stube_sdk::route::ScopeLevel::Write);
        assert_eq!(
            route.meta.idempotency,
            stube_sdk::route::IdempotencyMode::ReplayAuthorized
        );
        assert_eq!(
            response_description(&route, "202"),
            "The accepted rescan job"
        );
        assert_eq!(
            response_description(&route, "400"),
            "The Idempotency-Key header is invalid"
        );
    }

    #[tokio::test]
    async fn rescan_by_member_is_forbidden() {
        let fixture = fixture().await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let household = ObjectRef::new("core/household", fixture.household.uuid());
        let result = super::require_household_manage(
            &fixture.world.music,
            &mut tx,
            &fixture.caller,
            &household,
        )
        .await;
        assert!(result.is_err());
        assert_eq!(fixture.world.jobs.of_kind("music.rescan").len(), 0);
    }

    #[test]
    fn synced_lyrics_parse_multiple_lrc_timestamps() {
        let lines = super::parse_synced_lyrics("[00:00.05][01:02.345]Line").unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].start_ms, 50);
        assert_eq!(lines[1].start_ms, 62_345);
        assert_eq!(lines[0].text, "Line");
        assert_eq!(lines[1].text, "Line");
    }

    #[test]
    fn synced_lyrics_preserve_newlines_in_entry_text() {
        let lines =
            super::parse_synced_lyrics("[00:00.00]Hello\nworld\n[00:01.00]\nLofty").unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "Hello\nworld");
        assert_eq!(lines[1].text, "\nLofty");
    }

    #[test]
    fn synced_lyrics_bound_expanded_output_bytes() {
        let text = "x".repeat(super::MAX_PARSED_SYNCED_LYRICS_BYTES / 2 + 1);
        let value = format!("[00:00.00][00:01.00]{text}");
        assert!(super::parse_synced_lyrics(&value).is_err());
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

    async fn seed_track(fixture: &Fixture, title: &str, visible: bool) -> (Uuid, Uuid) {
        let track_id = Uuid::now_v7();
        let file_id = Uuid::now_v7();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id,id,file_id,file_version,space_id,folder_id,size,mime,folder_path,file_name,state,title,sort_title,title_key) \
             VALUES (core.current_household(),$1,$2,1,$3,$4,128,'audio/flac','Music',$5,'indexed',$6,$6,$6)",
        )
        .bind(track_id)
        .bind(file_id)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .bind(format!("{title}.flac"))
        .bind(title)
        .execute(tx.conn())
        .await
        .unwrap();
        let mut tuples = vec![TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("music/track", track_id),
            "source",
            SubjectRef::new("files/file", file_id),
        ))];
        if visible {
            tuples.push(TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/file", file_id),
                "viewer",
                SubjectRef::new("core/account", fixture.caller.account_id().unwrap().uuid()),
            )));
        }
        common::engine()
            .write(&mut tx, &fixture.owner, &tuples, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        (track_id, file_id)
    }

    async fn seed_genre_track(
        fixture: &Fixture,
        title: &str,
        genres: &[&str],
        album_id: Option<Uuid>,
        visible_to: &[&Principal],
    ) {
        let track_id = Uuid::now_v7();
        let file_id = Uuid::now_v7();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id,id,file_id,file_version,space_id,folder_id,size,mime,folder_path,\
              file_name,state,title,sort_title,title_key,album_id,genres) \
             VALUES (core.current_household(),$1,$2,1,$3,$4,128,'audio/flac','Music',$5,\
                     'indexed',$6,$6,$6,$7,$8)",
        )
        .bind(track_id)
        .bind(file_id)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .bind(format!("{title}.flac"))
        .bind(title)
        .bind(album_id)
        .bind(
            genres
                .iter()
                .map(|genre| (*genre).to_owned())
                .collect::<Vec<_>>(),
        )
        .execute(tx.conn())
        .await
        .unwrap();

        let mut tuples = vec![TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("music/track", track_id),
            "source",
            SubjectRef::new("files/file", file_id),
        ))];
        for principal in visible_to {
            tuples.push(TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/file", file_id),
                "viewer",
                SubjectRef::new("core/account", principal.account_id().unwrap().uuid()),
            )));
        }
        common::engine()
            .write(&mut tx, &fixture.owner, &tuples, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn seed_artist(fixture: &Fixture, name: &str) -> Uuid {
        let id = Uuid::now_v7();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.artists (household_id,id,name,sort_name,name_key) \
             VALUES (core.current_household(),$1,$2,$2,lower($2))",
        )
        .bind(id)
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn seed_artist_album(fixture: &Fixture, title: &str) -> Uuid {
        let id = Uuid::now_v7();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.albums \
             (household_id,id,album_key,title,sort_title,title_key,folder_path) \
             VALUES (core.current_household(),$1,$2,$3,$3,lower($3),'Music')",
        )
        .bind(id)
        .bind(format!("key-{id}"))
        .bind(title)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn seed_artist_track(
        fixture: &Fixture,
        artist_id: Uuid,
        title: &str,
        album_id: Option<Uuid>,
        visible: bool,
        album_artist: bool,
        track_artist: bool,
    ) {
        let track_id = Uuid::now_v7();
        let file_id = Uuid::now_v7();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id,id,file_id,file_version,space_id,folder_id,size,mime,folder_path,file_name,state,title,sort_title,title_key,album_id) \
             VALUES (core.current_household(),$1,$2,1,$3,$4,128,'audio/flac','Music',$5,'indexed',$6,$6,lower($6),$7)",
        )
        .bind(track_id)
        .bind(file_id)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .bind(format!("{title}.flac"))
        .bind(title)
        .bind(album_id)
        .execute(tx.conn())
        .await
        .unwrap();
        if album_artist {
            sqlx::query(
                "INSERT INTO m_music.album_artists (household_id,album_id,position,artist_id) \
                 VALUES (core.current_household(),$1,0,$2) ON CONFLICT DO NOTHING",
            )
            .bind(album_id.unwrap())
            .bind(artist_id)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        if track_artist {
            sqlx::query(
                "INSERT INTO m_music.track_artists \
                 (household_id,track_id,role,position,artist_id,credited_name) \
                 VALUES (core.current_household(),$1,'artist',0,$2,$3)",
            )
            .bind(track_id)
            .bind(artist_id)
            .bind(title)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        let mut tuples = vec![TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("music/track", track_id),
            "source",
            SubjectRef::new("files/file", file_id),
        ))];
        if album_artist || track_artist {
            tuples.push(TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("music/artist", artist_id),
                "track",
                SubjectRef::new("music/track", track_id),
            )));
        }
        if visible {
            tuples.push(TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/file", file_id),
                "viewer",
                SubjectRef::new("core/account", fixture.caller.account_id().unwrap().uuid()),
            )));
        }
        common::engine()
            .write(&mut tx, &fixture.owner, &tuples, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn seed_artist_tracks_past_authz_cutoff(
        fixture: &Fixture,
        artist_id: Uuid,
        album_id: Uuid,
        hidden_tracks: usize,
    ) {
        let mut tracks: Vec<_> = (0..=hidden_tracks)
            .map(|_| (Uuid::now_v7(), Uuid::now_v7()))
            .collect();
        tracks.sort_unstable_by_key(|(track_id, _)| *track_id);
        let track_ids: Vec<_> = tracks.iter().map(|(track_id, _)| *track_id).collect();
        let file_ids: Vec<_> = tracks.iter().map(|(_, file_id)| *file_id).collect();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.album_artists (household_id,album_id,position,artist_id) \
             VALUES (core.current_household(),$1,0,$2)",
        )
        .bind(album_id)
        .bind(artist_id)
        .execute(tx.conn())
        .await
        .unwrap();

        for start in (0..track_ids.len()).step_by(500) {
            let end = (start + 500).min(track_ids.len());
            let mut query = sqlx::QueryBuilder::<sqlx::Postgres>::new(
                "INSERT INTO m_music.tracks \
                 (household_id,id,file_id,file_version,space_id,folder_id,size,mime,folder_path,\
                  file_name,state,title,sort_title,title_key,album_id) ",
            );
            query.push_values(start..end, |mut values, index| {
                let title = format!("Cutoff Track {index:04}");
                values
                    .push("core.current_household()")
                    .push_bind(track_ids[index])
                    .push_bind(file_ids[index])
                    .push("1")
                    .push_bind(Uuid::now_v7())
                    .push_bind(Uuid::now_v7())
                    .push("128")
                    .push("'audio/flac'")
                    .push("'Music'")
                    .push_bind(format!("{title}.flac"))
                    .push("'indexed'")
                    .push_bind(title.clone())
                    .push_bind(title.clone())
                    .push("lower(")
                    .push_bind_unseparated(title)
                    .push_unseparated(")")
                    .push_bind(album_id);
            });
            query.build().execute(tx.conn()).await.unwrap();
        }

        let mut tuples: Vec<_> = track_ids
            .iter()
            .copied()
            .map(|track_id| {
                TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("music/artist", artist_id),
                    "track",
                    SubjectRef::new("music/track", track_id),
                ))
            })
            .collect();
        let visible_track = *track_ids.last().unwrap();
        let visible_file = *file_ids.last().unwrap();
        tuples.push(TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("music/track", visible_track),
            "source",
            SubjectRef::new("files/file", visible_file),
        )));
        tuples.push(TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/file", visible_file),
            "viewer",
            SubjectRef::new("core/account", fixture.caller.account_id().unwrap().uuid()),
        )));
        common::engine()
            .write(&mut tx, &fixture.owner, &tuples, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn artist_page(fixture: &Fixture, cursor: Option<String>) -> super::ArtistPage {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let page = list_artists_in(
            &fixture.world.music,
            &mut tx,
            &fixture.caller,
            &ArtistsQuery {
                page: stube_sdk::PageRequest {
                    cursor,
                    limit: Some(1),
                },
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        page
    }

    #[tokio::test]
    async fn artist_pages_skip_hidden_artists_and_use_visible_counts() {
        let fixture = fixture().await;
        let alpha = seed_artist(&fixture, "Alpha Artist").await;
        let alpha_album = seed_artist_album(&fixture, "Alpha Album").await;
        seed_artist_track(
            &fixture,
            alpha,
            "Alpha One",
            Some(alpha_album),
            true,
            true,
            true,
        )
        .await;
        seed_artist_track(
            &fixture,
            alpha,
            "Alpha Two",
            Some(alpha_album),
            true,
            true,
            true,
        )
        .await;
        seed_artist_track(
            &fixture,
            alpha,
            "Alpha Hidden",
            Some(alpha_album),
            false,
            true,
            true,
        )
        .await;

        let hidden = seed_artist(&fixture, "Bravo Hidden").await;
        let hidden_album = seed_artist_album(&fixture, "Hidden Album").await;
        seed_artist_track(
            &fixture,
            hidden,
            "Hidden Track",
            Some(hidden_album),
            false,
            true,
            true,
        )
        .await;

        let charlie = seed_artist(&fixture, "Charlie Artist").await;
        let charlie_album = seed_artist_album(&fixture, "Charlie Album").await;
        seed_artist_track(
            &fixture,
            charlie,
            "Charlie Track",
            Some(charlie_album),
            true,
            false,
            true,
        )
        .await;

        let first = artist_page(&fixture, None).await;
        assert_eq!(first.items.len(), 1);
        assert!(first.items[0].id.ends_with(&alpha.to_string()));
        assert_eq!(first.items[0].track_count, 2);
        assert_eq!(first.items[0].album_count, 1);
        assert!(first.next_cursor.is_some());

        let second = artist_page(&fixture, first.next_cursor).await;
        assert_eq!(second.items.len(), 1);
        assert!(second.items[0].id.ends_with(&charlie.to_string()));
        assert_eq!(second.items[0].track_count, 1);
        assert_eq!(second.items[0].album_count, 0);
        assert!(second.next_cursor.is_none());
    }

    #[tokio::test]
    async fn artist_detail_lists_visible_albums_and_appearances() {
        let fixture = fixture().await;
        let artist = seed_artist(&fixture, "Detail Artist").await;
        let album = seed_artist_album(&fixture, "Artist Album").await;
        seed_artist_track(
            &fixture,
            artist,
            "Visible Album Track",
            Some(album),
            true,
            true,
            true,
        )
        .await;
        seed_artist_track(
            &fixture,
            artist,
            "Hidden Album Track",
            Some(album),
            false,
            true,
            true,
        )
        .await;
        let appearance = seed_artist_album(&fixture, "Appearance Album").await;
        seed_artist_track(
            &fixture,
            artist,
            "Featured Track",
            Some(appearance),
            true,
            false,
            true,
        )
        .await;
        let hidden_album = seed_artist_album(&fixture, "Hidden Album").await;
        seed_artist_track(
            &fixture,
            artist,
            "Hidden Album Artist Track",
            Some(hidden_album),
            false,
            true,
            false,
        )
        .await;

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let detail = detail_artist_in(&fixture.world.music, &mut tx, &fixture.caller, artist)
            .await
            .unwrap();
        assert_eq!(detail.track_count, 2);
        assert_eq!(detail.album_count, 1);
        assert_eq!(detail.albums.len(), 1);
        assert_eq!(detail.albums[0].title, "Artist Album");
        assert_eq!(detail.albums[0].track_count, 1);
        assert_eq!(detail.appears_on.len(), 1);
        assert_eq!(detail.appears_on[0].title, "Appearance Album");
        assert_eq!(detail.appears_on[0].track_count, 1);
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn invisible_artist_is_404() {
        let fixture = fixture().await;
        let artist = seed_artist(&fixture, "Private Artist").await;
        let album = seed_artist_album(&fixture, "Private Album").await;
        seed_artist_track(
            &fixture,
            artist,
            "Private Track",
            Some(album),
            false,
            true,
            true,
        )
        .await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let problem = detail_artist_in(&fixture.world.music, &mut tx, &fixture.caller, artist)
            .await
            .unwrap_err();
        assert_eq!(problem.status(), http::StatusCode::NOT_FOUND);
        assert_eq!(problem.type_uri(), "urn:stube:problem:not-found");
    }

    #[tokio::test]
    async fn genre_counts_use_only_the_callers_visible_tracks() {
        let fixture = fixture().await;
        let other = common::member(fixture.db.db(), fixture.household, "member").await;
        let caller_album = seed_artist_album(&fixture, "Caller Genres").await;
        let owner_album = seed_artist_album(&fixture, "Owner Genres").await;
        set_album_genres(&fixture, caller_album, &["Rock", "Jazz"]).await;
        set_album_genres(&fixture, owner_album, &["Rock", "Metal"]).await;
        seed_genre_track(
            &fixture,
            "Caller track",
            &["Rock", "Jazz"],
            Some(caller_album),
            &[&fixture.caller],
        )
        .await;
        seed_genre_track(
            &fixture,
            "Owner track",
            &["Rock", "Metal"],
            Some(owner_album),
            &[&other],
        )
        .await;

        let caller_page = {
            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            let page = list_genres_in(
                &fixture.world.music,
                &mut tx,
                &fixture.caller,
                &GenresQuery::default(),
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
            page
        };
        assert_eq!(
            caller_page
                .items
                .iter()
                .map(|genre| (genre.name.as_str(), genre.track_count, genre.album_count))
                .collect::<Vec<_>>(),
            [("Jazz", 1, 1), ("Rock", 1, 1)]
        );

        let other_page = {
            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            let page = list_genres_in(
                &fixture.world.music,
                &mut tx,
                &other,
                &GenresQuery::default(),
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
            page
        };
        assert_eq!(
            other_page
                .items
                .iter()
                .map(|genre| (genre.name.as_str(), genre.track_count, genre.album_count))
                .collect::<Vec<_>>(),
            [("Metal", 1, 1), ("Rock", 1, 1)]
        );
    }

    /// The album shows the genres of the tracks that decide it, and so does the count.
    #[tokio::test]
    async fn a_genre_counts_the_albums_that_show_it() {
        let fixture = fixture().await;
        let album = seed_artist_album(&fixture, "Rock Album").await;
        set_album_genres(&fixture, album, &["Rock"]).await;
        for (title, genre) in [("Ours", "Rock"), ("Sent", "Pop")] {
            seed_genre_track(&fixture, title, &[genre], Some(album), &[&fixture.caller]).await;
        }

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let page = list_genres_in(
            &fixture.world.music,
            &mut tx,
            &fixture.caller,
            &GenresQuery::default(),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            page.items
                .iter()
                .map(|genre| (genre.name.as_str(), genre.track_count, genre.album_count))
                .collect::<Vec<_>>(),
            [("Pop", 1, 0), ("Rock", 1, 1)]
        );
    }

    async fn set_album_genres(fixture: &Fixture, album: Uuid, genres: &[&str]) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "UPDATE m_music.albums SET genres=$2 WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(album)
        .bind(genres)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn artist_detail_finds_visible_credit_after_authz_cutoff() {
        let fixture = fixture().await;
        let artist = seed_artist(&fixture, "Late Visible Artist").await;
        let album = seed_artist_album(&fixture, "Late Visible Album").await;
        seed_artist_tracks_past_authz_cutoff(&fixture, artist, album, 2_001).await;

        let page = artist_page(&fixture, None).await;
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].track_count, 1);

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let detail = detail_artist_in(&fixture.world.music, &mut tx, &fixture.caller, artist)
            .await
            .unwrap();
        assert_eq!(detail.track_count, 1);
        assert_eq!(detail.album_count, 1);
        assert_eq!(detail.albums.len(), 1);
        assert_eq!(detail.albums[0].track_count, 1);
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn track_title_search_pages_only_visible_matches() {
        let fixture = fixture().await;
        seed_track(&fixture, "a different title", true).await;
        seed_track(&fixture, "blue 50% north", true).await;
        seed_track(&fixture, "blue 500 north", true).await;
        seed_track(&fixture, "green 50% north", false).await;
        seed_track(&fixture, "red 50% north", true).await;
        seed_track(&fixture, "yellow 50% north", false).await;
        let mut query: TracksQuery = serde_json::from_value(serde_json::json!({
            "q": "  50%   NOrTH ", "limit": 1
        }))
        .unwrap();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let first = list_tracks_in(&fixture.world.music, &mut tx, &fixture.caller, &query)
            .await
            .unwrap();
        assert_eq!(first.items[0].title, "blue 50% north");
        query.page.cursor = Some(first.next_cursor.unwrap());
        let last = list_tracks_in(&fixture.world.music, &mut tx, &fixture.caller, &query)
            .await
            .unwrap();
        assert_eq!(last.items[0].title, "red 50% north");
        assert!(last.next_cursor.is_none());
        let changed = TracksQuery {
            page: query.page,
            ..TracksQuery::default()
        };
        assert!(
            list_tracks_in(&fixture.world.music, &mut tx, &fixture.caller, &changed)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn tracks_filter_by_file_global_id() {
        let fixture = fixture().await;
        let (wanted, wanted_file) = seed_track(&fixture, "Wanted", true).await;
        seed_track(&fixture, "Other", true).await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let page = list_tracks_in(
            &fixture.world.music,
            &mut tx,
            &fixture.caller,
            &TracksQuery {
                file: Some(
                    stube_sdk::GlobalId::from_parts("files", "file", wanted_file)
                        .unwrap()
                        .to_string(),
                ),
                ..TracksQuery::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(page.items.len(), 1);
        assert!(page.items[0].id.ends_with(&wanted.to_string()));
        assert_eq!(
            page.items[0].file,
            format!("stube:files:file:{wanted_file}")
        );
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn invisible_track_is_404() {
        let fixture = fixture().await;
        let (track, _) = seed_track(&fixture, "Private", false).await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let problem = detail_track_in(&fixture.world.music, &mut tx, &fixture.caller, track)
            .await
            .unwrap_err();
        assert_eq!(problem.status(), http::StatusCode::NOT_FOUND);
        assert_eq!(problem.type_uri(), "urn:stube:problem:not-found");
    }

    #[tokio::test]
    async fn invisible_track_lyrics_are_404() {
        let fixture = fixture().await;
        let (track, _) = seed_track(&fixture, "Private lyrics", false).await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let problem = get_lyrics_in(&fixture.world.music, &mut tx, &fixture.caller, track)
            .await
            .unwrap_err();
        assert_eq!(problem.status(), http::StatusCode::NOT_FOUND);
        assert_eq!(problem.type_uri(), "urn:stube:problem:not-found");
    }

    #[tokio::test]
    async fn visible_track_lyrics_return_embedded_synced_and_unsynced_text() {
        let fixture = fixture().await;
        let (track, _) = seed_track(&fixture, "Visible lyrics", true).await;
        let mut seed_tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "UPDATE m_music.tracks SET lyrics=$2 \
             WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(track)
        .bind(serde_json::json!({
            "lyrics": "Plain lyric",
            "synced": "[00:00.50]Timed line",
        }))
        .execute(seed_tx.conn())
        .await
        .unwrap();
        seed_tx.commit().await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let lyrics = get_lyrics_in(&fixture.world.music, &mut tx, &fixture.caller, track)
            .await
            .unwrap();
        assert_eq!(lyrics.unsynced.as_deref(), Some("Plain lyric"));
        let synced = lyrics.synced.unwrap();
        assert_eq!(synced.len(), 1);
        assert_eq!(synced[0].start_ms, 500);
        assert_eq!(synced[0].text, "Timed line");
        assert_eq!(lyrics.lang, None);
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn visible_track_detail_includes_its_files_id() {
        let fixture = fixture().await;
        let (track, file) = seed_track(&fixture, "Visible", true).await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let detail = detail_track_in(&fixture.world.music, &mut tx, &fixture.caller, track)
            .await
            .unwrap();
        assert_eq!(detail.title, "Visible");
        assert_eq!(detail.file, format!("stube:files:file:{file}"));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn track_pages_use_a_stable_visible_keyset() {
        let fixture = fixture().await;
        seed_track(&fixture, "First", true).await;
        seed_track(&fixture, "Second", true).await;
        seed_track(&fixture, "Hidden", false).await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let first = list_tracks_in(
            &fixture.world.music,
            &mut tx,
            &fixture.caller,
            &TracksQuery {
                page: stube_sdk::PageRequest {
                    cursor: None,
                    limit: Some(1),
                },
                ..TracksQuery::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(first.items[0].title, "First");
        assert!(first.next_cursor.is_some());
        tx.commit().await.unwrap();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let second = list_tracks_in(
            &fixture.world.music,
            &mut tx,
            &fixture.caller,
            &TracksQuery {
                page: stube_sdk::PageRequest {
                    cursor: first.next_cursor,
                    limit: Some(1),
                },
                ..TracksQuery::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(second.items[0].title, "Second");
        assert!(second.next_cursor.is_none());
        tx.commit().await.unwrap();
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
                sort: None,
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
                sort: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(second.items.len(), 1);
        assert_eq!(second.items[0].title, "B Visible");
        assert!(second.next_cursor.is_none());
        tx.commit().await.unwrap();
    }

    async fn set_album_year(fixture: &Fixture, album: Uuid, year: Option<i16>) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query("UPDATE m_music.albums SET year=$2 WHERE household_id=core.current_household() AND id=$1")
            .bind(album).bind(year)
            .execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// Seeds four visible albums and one the caller cannot see; the year order is
    /// Zeta (1999), Alpha (2001), Beta (2001), Gamma (no year).
    async fn seed_year_albums(fixture: &Fixture) {
        for (title, year, visible) in [
            ("Beta", Some(2001), true),
            ("Zeta", Some(1999), true),
            ("Alpha", Some(2001), true),
            ("Gamma", None, true),
            ("Hidden", Some(1990), false),
        ] {
            let album = seed_album(fixture, title, &[("Track", 1, 1, 1000, visible)]).await;
            set_album_year(fixture, album, year).await;
        }
    }

    async fn albums_page(
        fixture: &Fixture,
        sort: Option<&str>,
        cursor: Option<String>,
        limit: u32,
    ) -> Result<super::AlbumPage, Problem> {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let page = list_in(
            &fixture.world.music,
            &mut tx,
            &fixture.caller,
            &AlbumsQuery {
                page: stube_sdk::PageRequest {
                    cursor,
                    limit: Some(limit),
                },
                sort: sort.map(str::to_owned),
            },
        )
        .await;
        tx.commit().await.unwrap();
        page
    }

    fn titles(page: &super::AlbumPage) -> Vec<&str> {
        page.items
            .iter()
            .map(|album| album.title.as_str())
            .collect()
    }

    #[tokio::test]
    async fn album_list_sorted_by_year_oldest_first_ties_by_title() {
        let fixture = fixture().await;
        seed_year_albums(&fixture).await;
        let page = albums_page(&fixture, Some("year"), None, 10).await.unwrap();
        assert_eq!(titles(&page), ["Zeta", "Alpha", "Beta", "Gamma"]);
        assert!(page.next_cursor.is_none());
        let by_title = albums_page(&fixture, Some("title"), None, 10)
            .await
            .unwrap();
        assert_eq!(titles(&by_title), ["Alpha", "Beta", "Gamma", "Zeta"]);
    }

    #[tokio::test]
    async fn album_year_sort_cursor_continues_without_gaps_or_duplicates() {
        let fixture = fixture().await;
        seed_year_albums(&fixture).await;
        // Page size 2 splits the 2001 tie (Alpha, Beta) across the page boundary.
        let mut walked = Vec::new();
        let mut cursor = None;
        loop {
            let page = albums_page(&fixture, Some("year"), cursor, 2)
                .await
                .unwrap();
            walked.extend(page.items.iter().map(|album| album.title.clone()));
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
            assert!(walked.len() < 10, "the cursor never reached the last page");
        }
        assert_eq!(walked, ["Zeta", "Alpha", "Beta", "Gamma"]);
    }

    #[tokio::test]
    async fn album_cursor_from_title_sort_is_rejected_for_year_sort() {
        let fixture = fixture().await;
        seed_year_albums(&fixture).await;
        let by_title = albums_page(&fixture, None, None, 1).await.unwrap();
        let cursor = by_title.next_cursor.unwrap();
        let error = albums_page(&fixture, Some("year"), Some(cursor), 1)
            .await
            .unwrap_err();
        assert_eq!(error.status(), http::StatusCode::BAD_REQUEST);
        assert_eq!(error.extensions()["errors"][0]["pointer"], "/cursor");
        let by_year = albums_page(&fixture, Some("year"), None, 1).await.unwrap();
        let cursor = by_year.next_cursor.unwrap();
        let error = albums_page(&fixture, Some("title"), Some(cursor), 1)
            .await
            .unwrap_err();
        assert_eq!(error.extensions()["errors"][0]["pointer"], "/cursor");
    }

    #[tokio::test]
    async fn album_cursor_is_shared_by_omitted_and_explicit_title_sort() {
        let fixture = fixture().await;
        seed_year_albums(&fixture).await;
        let omitted = albums_page(&fixture, None, None, 1).await.unwrap();
        let continued = albums_page(&fixture, Some("title"), omitted.next_cursor, 1)
            .await
            .unwrap();
        assert_eq!(titles(&continued), ["Beta"]);
        let explicit = albums_page(&fixture, Some("title"), None, 1).await.unwrap();
        let continued = albums_page(&fixture, None, explicit.next_cursor, 1)
            .await
            .unwrap();
        assert_eq!(titles(&continued), ["Beta"]);
    }

    #[tokio::test]
    async fn album_cursor_from_explicit_title_sort_is_rejected_for_year_sort() {
        let fixture = fixture().await;
        seed_year_albums(&fixture).await;
        let by_title = albums_page(&fixture, Some("title"), None, 1).await.unwrap();
        let error = albums_page(&fixture, Some("year"), by_title.next_cursor, 1)
            .await
            .unwrap_err();
        assert_eq!(error.extensions()["errors"][0]["pointer"], "/cursor");
    }

    #[test]
    fn album_fingerprint_keeps_the_omitted_sort_bytes() {
        let omitted = query_fingerprint(&AlbumsQuery::default()).unwrap();
        assert_eq!(albums_fingerprint(AlbumSort::Title).unwrap(), omitted);
        assert_ne!(albums_fingerprint(AlbumSort::Year).unwrap(), omitted);
    }

    #[test]
    fn album_cursor_keys_come_from_the_scanned_row() {
        let row = |year| AlbumRow {
            id: Uuid::now_v7(),
            title: "Title".to_owned(),
            title_key: "scanned-key".to_owned(),
            year,
            compilation: false,
        };
        let dated = row(Some(1999));
        let cursor = AlbumCursor::of(&dated);
        assert_eq!(cursor.title_key, "scanned-key");
        assert_eq!(cursor.id, dated.id);
        assert_eq!(cursor.year_key, 1999);
        assert_eq!(AlbumCursor::of(&row(None)).year_key, UNKNOWN_YEAR_KEY);
    }

    #[tokio::test]
    async fn album_next_cursor_seals_the_last_returned_albums_keys() {
        let fixture = fixture().await;
        seed_year_albums(&fixture).await;
        for (sort, last, year_key) in [(None, "Alpha", 2001), (Some("year"), "Zeta", 1999)] {
            let page = albums_page(&fixture, sort, None, 1).await.unwrap();
            assert_eq!(titles(&page), [last]);
            let sealed = fixture
                .world
                .music
                .cursors()
                .open(
                    &fixture.caller,
                    ALBUMS_OP,
                    albums_fingerprint(album_sort(sort).unwrap()).unwrap(),
                    page.next_cursor.as_deref().unwrap(),
                )
                .unwrap();
            let cursor: AlbumCursor = serde_json::from_value(sealed).unwrap();
            assert_eq!(cursor.title_key, last);
            assert_eq!(cursor.year_key, year_key);
            assert!(page.items[0].id.ends_with(&cursor.id.to_string()));
        }
    }

    #[tokio::test]
    async fn invalid_sort_is_validation_with_pointer() {
        let fixture = fixture().await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let tracks = list_tracks_in(
            &fixture.world.music,
            &mut tx,
            &fixture.caller,
            &TracksQuery {
                sort: Some("loudness".to_owned()),
                ..TracksQuery::default()
            },
        )
        .await
        .unwrap_err();
        tx.commit().await.unwrap();
        let albums = albums_page(&fixture, Some("loudness"), None, 1)
            .await
            .unwrap_err();
        let unimplemented = albums_page(&fixture, Some("random"), None, 1)
            .await
            .unwrap_err();
        for error in [tracks, albums, unimplemented] {
            assert_eq!(error.status(), http::StatusCode::BAD_REQUEST);
            assert_eq!(error.type_uri(), "urn:stube:problem:validation");
            assert_eq!(error.extensions()["errors"][0]["pointer"], "/sort");
        }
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

    /// The guest's track comes first in the disc and has a name for it.
    #[tokio::test]
    async fn a_track_from_a_link_names_no_disc_of_the_households_album() {
        for (named, state, expected) in [
            (true, "indexed", Some("Ours")),
            (false, "indexed", None),
            (true, "pending", None),
        ] {
            let fixture = fixture().await;
            let tracks = [("Guest", 1, 1, 1000, true), ("Mine", 1, 2, 1000, true)];
            let album = seed_album(&fixture, "Mixed", &tracks).await;
            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            for (title, subtitle, link) in [
                ("Guest", Some("Theirs"), Some(Uuid::now_v7())),
                ("Mine", named.then_some("Ours"), None),
            ] {
                sqlx::query(
                    "UPDATE m_music.tracks SET disc_subtitle=$2, link_id=$3 \
                     WHERE household_id=core.current_household() AND title=$1",
                )
                .bind(title)
                .bind(subtitle)
                .bind(link)
                .execute(tx.conn())
                .await
                .unwrap();
            }
            sqlx::query(
                "UPDATE m_music.tracks SET state=$1 \
                 WHERE household_id=core.current_household() AND title='Mine'",
            )
            .bind(state)
            .execute(tx.conn())
            .await
            .unwrap();
            let detail = detail_in(&fixture.world.music, &mut tx, &fixture.caller, album)
                .await
                .unwrap();
            assert_eq!(detail.discs[0].subtitle.as_deref(), expected);
            let listed = if state == "indexed" { 2 } else { 1 };
            assert_eq!(detail.discs[0].tracks.len(), listed);
            tx.commit().await.unwrap();
        }
    }
}

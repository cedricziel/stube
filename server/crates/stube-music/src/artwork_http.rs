//! `GET /artwork/{id}` (music design D6 and D10): a cover as one of its derived JPEGs, for
//! a caller who sees music that uses it.
//!
//! The original is never served: it can carry metadata such as a location, and a folder
//! image has its own permissions in Files.
//!
//! MCP parity exemption: a picture for a screen says nothing to an agent. `ParityExemption`
//! names a tool without a route, so it cannot record this.

use std::collections::{BTreeMap, HashMap};

use axum::body::Body;
use axum::extract::{Query, State};
use axum::response::{IntoResponse as _, Response};
use axum::routing::get;
use http::header::{CONTENT_LENGTH, CONTENT_TYPE, ETAG};
use http::{HeaderValue, Method};
use serde::Deserialize;
use stube_sdk::authz::MAX_BATCH;
use stube_sdk::blobs::{BlobHash, ByteRange};
use stube_sdk::conditional::{ETag, IfNoneMatch, IfNoneMatchFailed};
use stube_sdk::db::sqlx;
use stube_sdk::http::{HouseholdPrincipal, IdPath};
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Type};
use stube_sdk::openapi::openapi::{Content, Required, Response as ApiResponse, ResponseBuilder};
use stube_sdk::route::RouteMeta;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{CoreProblem, GlobalId, ModuleCtx, Principal, Problem, RouteSpec, TxScope};
use uuid::Uuid;

stube_sdk::id_kind!(Artwork, "music", "artwork");

/// What `GET /artwork/{id}` accepts besides `If-None-Match`.
#[derive(Debug, Default, Deserialize)]
pub struct ArtworkQuery {
    /// The longer side wanted, in pixels; the largest size when absent.
    pub size: Option<u32>,
}

/// The covers `c` that a caller who sees track `t` of album `a` may see: the picture in a song,
/// or the images in the folder of `t`. `open` ones go to whoever sees any track of the album.
/// An album that the artwork job has not looked at, or left as it was, has only the picture of
/// the household.
macro_rules! covers {
    () => {
        " CROSS JOIN LATERAL ( \
           SELECT w.id AS artwork_id,COALESCE(a.cover_source='embedded' OR w.origin='embedded',false) AS open, \
                  true AS own,0::smallint AS priority,'' AS folder_path,w.origin_file_id AS file_id \
             FROM m_music.artwork w WHERE w.household_id=a.household_id AND w.id=a.artwork_id \
               AND a.cover_source IS DISTINCT FROM 'folder' \
               AND (a.cover_source='embedded' OR w.origin='embedded' OR EXISTS ( \
                 SELECT 1 FROM m_music.folder_images i WHERE i.household_id=w.household_id \
                   AND i.file_id=w.origin_file_id AND i.role='album' AND i.trashed_at IS NULL \
                   AND i.space_id=t.space_id AND i.folder_path=t.folder_path)) \
           UNION ALL \
           SELECT k.artwork_id,false,k.artwork_id IS NOT DISTINCT FROM a.artwork_id, \
                  i.priority,i.folder_path,i.file_id \
             FROM m_music.album_covers k JOIN m_music.folder_images i \
               ON i.household_id=k.household_id AND i.file_id=k.file_id \
            WHERE k.household_id=a.household_id AND k.album_id=a.id AND a.cover_source='folder' \
              AND i.role='album' AND i.trashed_at IS NULL \
              AND i.space_id=t.space_id AND i.folder_path=t.folder_path) c "
    };
}

/// Puts the cover that somebody gets first among those of an album they may see: the one of the
/// household, else the best by name. The rest only keeps the choice stable.
macro_rules! best_cover {
    () => {
        " own DESC,priority,folder_path,file_id "
    };
}

/// Joins the `artist.*` image `i` that artist `ar` shows.
macro_rules! artist_image {
    () => {
        " JOIN m_music.artwork w ON w.household_id=ar.household_id AND w.id=ar.artwork_id \
          JOIN m_music.folder_images i ON i.household_id=w.household_id \
            AND i.file_id=w.origin_file_id AND i.role='artist' AND i.trashed_at IS NULL "
    };
}

/// Whether the album folder of track `t` lies beside image `i`.
macro_rules! beside_image {
    () => {
        " t.space_id=i.space_id AND regexp_replace(t.folder_path,'/?[^/]*$','')=i.folder_path "
    };
}

/// The live tracks through which a caller sees artwork `$1`: those of an album that has it,
/// for a folder image only those in its folder, and for an `artist.*` image those of its artist
/// whose album folder lies beside the image. Seeing the album or the artist is not enough,
/// because both span the household and the image can lie in somebody's private folder.
const USERS_SQL: &str = concat!(
    "SELECT t.id FROM m_music.albums a \
       JOIN m_music.tracks t ON t.household_id=a.household_id AND t.album_id=a.id",
    covers!(),
    "WHERE a.household_id=core.current_household() AND c.artwork_id=$1 \
        AND a.id IN (SELECT id FROM m_music.albums \
                      WHERE household_id=core.current_household() AND artwork_id=$1 \
                     UNION SELECT album_id FROM m_music.album_covers \
                      WHERE household_id=core.current_household() AND artwork_id=$1) \
        AND t.state='indexed' AND t.trashed_at IS NULL \
     UNION \
     SELECT t.id FROM m_music.artists ar",
    artist_image!(),
    "CROSS JOIN LATERAL ( \
         SELECT ta.track_id FROM m_music.track_artists ta \
          WHERE ta.household_id=ar.household_id AND ta.artist_id=ar.id AND ta.role='artist' \
         UNION \
         SELECT at.id FROM m_music.album_artists aa \
           JOIN m_music.tracks at ON at.household_id=aa.household_id AND at.album_id=aa.album_id \
          WHERE aa.household_id=ar.household_id AND aa.artist_id=ar.id) credit \
       JOIN m_music.tracks t ON t.household_id=ar.household_id AND t.id=credit.track_id \
      WHERE ar.household_id=core.current_household() AND ar.artwork_id=$1 \
        AND t.state='indexed' AND t.trashed_at IS NULL AND",
    beside_image!(),
);

/// The covers of each album `$1`, best first, and for a folder image the tracks in its folder.
const OF_ALBUMS_SQL: &str = concat!(
    "SELECT id,artwork_id,track_id FROM ( \
       SELECT DISTINCT a.id,c.*,CASE WHEN NOT c.open THEN t.id END AS track_id \
         FROM m_music.albums a \
         JOIN m_music.tracks t ON t.household_id=a.household_id AND t.album_id=a.id",
    covers!(),
    "WHERE a.household_id=core.current_household() AND a.id=ANY($1) \
          AND t.state='indexed' AND t.trashed_at IS NULL) AS cover \
     ORDER BY id,",
    best_cover!(),
);

/// The picture of each artist `$1`, chosen from the tracks `$2` the caller sees of them: the
/// `artist.*` image one of them lies beside, else the cover they get of the newest album.
const OF_ARTISTS_SQL: &str = concat!(
    "WITH seen AS (SELECT * FROM unnest($1::uuid[],$2::uuid[]) AS s(artist_id,track_id)) \
     SELECT DISTINCT ON (artist_id) artist_id,artwork_id FROM ( \
       SELECT ar.id AS artist_id,ar.artwork_id,0 AS rank,NULL::smallint AS year, \
              NULL::text AS release_date,NULL::uuid AS album_id,true AS own, \
              0::smallint AS priority,'' AS folder_path,i.file_id \
         FROM seen JOIN m_music.artists ar \
           ON ar.household_id=core.current_household() AND ar.id=seen.artist_id",
    artist_image!(),
    "JOIN m_music.tracks t ON t.household_id=ar.household_id AND t.id=seen.track_id AND",
    beside_image!(),
    "UNION ALL \
       SELECT aa.artist_id,c.artwork_id,1,a.year,a.release_date,a.id, \
              c.own,c.priority,c.folder_path,c.file_id \
         FROM seen JOIN m_music.tracks t \
           ON t.household_id=core.current_household() AND t.id=seen.track_id \
         JOIN m_music.album_artists aa ON aa.household_id=t.household_id \
           AND aa.album_id=t.album_id AND aa.artist_id=seen.artist_id \
         JOIN m_music.albums a ON a.household_id=t.household_id AND a.id=t.album_id",
    covers!(),
    ") AS picture \
     ORDER BY artist_id,rank,year DESC NULLS LAST,release_date DESC NULLS LAST,album_id,",
    best_cover!(),
);

/// The best cover of each of `albums` that a caller who sees them may see, by album; [`respond`]
/// serves the same.
pub(crate) async fn of_albums(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    albums: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>, Problem> {
    let covers = sqlx::query_as::<_, (Uuid, Uuid, Option<Uuid>)>(OF_ALBUMS_SQL)
        .bind(albums)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let beside: Vec<_> = covers.iter().filter_map(|(_, _, track)| *track).collect();
    let seen = crate::visibility::candidates(ctx.authz()?, tx, principal, &beside).await?;
    let mut best = HashMap::new();
    for (album, artwork, track) in covers {
        if track.is_none_or(|track| seen.contains(&track)) {
            best.entry(album).or_insert(artwork);
        }
    }
    Ok(best)
}

/// The picture each artist shows somebody who sees the tracks in `seen`, by artist; every one
/// of them is also served to that caller by [`respond`].
pub(crate) async fn of_artists(
    tx: &mut HouseholdTx,
    seen: Vec<(Uuid, Uuid)>,
) -> Result<HashMap<Uuid, Uuid>, Problem> {
    let (artists, tracks): (Vec<_>, Vec<_>) = seen.into_iter().unzip();
    let pictures = sqlx::query_as::<_, (Uuid, Uuid)>(OF_ARTISTS_SQL)
        .bind(&artists)
        .bind(&tracks)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(pictures.into_iter().collect())
}

/// Answers with artwork `id` in the stored size closest to and not below `size`.
///
/// # Errors
///
/// `not-found` for artwork that does not exist, or that no music the caller sees uses.
pub async fn respond(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    size: Option<u32>,
    if_none_match: &IfNoneMatch,
) -> Result<Response, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    require_view(ctx, &mut tx, principal, id).await?;
    let sizes = sqlx::query_scalar::<_, serde_json::Value>(
        "SELECT sizes FROM m_music.artwork WHERE household_id=core.current_household() AND id=$1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    tx.commit().await?;
    let hash = pick(sizes, size)?;
    let tag = ETag::new(hash.to_string()).ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    let mut answer = match if_none_match.check(&tag) {
        Ok(()) => {
            let owner = GlobalId::from_parts(crate::MODULE_ID, "artwork", id)
                .map_err(|error| Problem::internal(&error))?;
            let blob = ctx
                .blobs()
                .map_err(|error| Problem::internal(&error))?
                .read(&scope, &owner, &hash, ByteRange::Full)
                .await?;
            let mut answer = Response::new(Body::from_stream(blob.body));
            let headers = answer.headers_mut();
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
            headers.insert(CONTENT_LENGTH, HeaderValue::from(blob.meta.size));
            headers.insert(ETAG, tag.header_value());
            answer
        }
        Err(IfNoneMatchFailed::NotModified(not_modified)) => not_modified.into_response(),
        Err(IfNoneMatchFailed::PreconditionFailed(problem)) => return Err(problem),
    };
    crate::stream::safety(answer.headers_mut());
    Ok(answer)
}

async fn require_view(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<(), Problem> {
    let users = sqlx::query_scalar::<_, Uuid>(USERS_SQL)
        .bind(id)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let authz = ctx.authz()?;
    for some in users.chunks(MAX_BATCH) {
        let seen = crate::visibility::candidates(authz, tx, principal, some).await?;
        if !seen.is_empty() {
            return Ok(());
        }
    }
    Err(Problem::core(CoreProblem::NotFound))
}

/// The hash of the smallest stored size that is at least `wanted`, else of the largest.
fn pick(sizes: serde_json::Value, wanted: Option<u32>) -> Result<BlobHash, Problem> {
    let sizes: BTreeMap<u32, String> =
        serde_json::from_value(sizes).map_err(|error| Problem::internal(&error))?;
    wanted
        .and_then(|wanted| sizes.range(wanted..).next())
        .or_else(|| sizes.last_key_value())
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?
        .1
        .parse()
        .map_err(|_| Problem::core(CoreProblem::Internal))
}

async fn artwork_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    IdPath(id): IdPath<Artwork>,
    Query(query): Query<ArtworkQuery>,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    respond(&ctx, &principal, id.uuid(), query.size, &if_none_match).await
}

/// The artwork route of `/api/music/v1`; the gateway's `music:read` scope applies.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/artwork/{id}",
            get(artwork_route),
            operation(),
        )
        .with_meta(RouteMeta::rest(&Method::GET)),
    ]
}

fn operation() -> Operation {
    let mut size = Parameter::new("size");
    size.parameter_in = ParameterIn::Query;
    size.required = Required::False;
    size.description = Some("The longer side wanted, in pixels; the largest when absent".into());
    size.schema = Some(
        ObjectBuilder::new()
            .schema_type(Type::Integer)
            .minimum(Some(0))
            .build()
            .into(),
    );
    OperationBuilder::new()
        .operation_id(Some("getMusicArtwork"))
        .tag("music")
        .description(Some(
            "A cover or artist picture as a JPEG without metadata, with a strong ETag. Stored \
             sizes are 128, 300, 600 and 1200 pixels on the longer side; the answer is the \
             smallest that is at least `size`, else the largest. A picture is never enlarged.",
        ))
        .parameter(crate::http::id_parameter("artwork"))
        .parameter(size)
        .response(
            "200",
            ResponseBuilder::new()
                .description("The picture")
                .content("image/jpeg", Content::new(Some(crate::stream::binary())))
                .build(),
        )
        .response("304", ApiResponse::new("The picture is unchanged"))
        .response(
            "404",
            ApiResponse::new("The artwork is missing or not visible"),
        )
        .build()
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::extract::FromRequestParts as _;
    use axum::response::Response;
    use http::StatusCode;
    use http::header::{
        CACHE_CONTROL, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE, ETAG, IF_NONE_MATCH,
    };
    use stube_sdk::Principal;
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::conditional::IfNoneMatch;
    use stube_sdk::db::sqlx;
    use uuid::Uuid;

    use super::respond;
    use crate::artwork::tests::{Library, Origin::Home};
    use crate::http::{AlbumsQuery, ArtistsQuery, TracksQuery};
    use crate::music_test_common as common;

    /// A library whose songs `caller` sees only where [`Fixture::show`] says so.
    struct Fixture {
        library: Library,
        owner: Principal,
        caller: Principal,
    }

    async fn fixture() -> Fixture {
        let library = Library::new().await;
        let db = library.db.db();
        let owner = common::member(db, library.household, "owner").await;
        let caller = common::member(db, library.household, "member").await;
        Fixture {
            library,
            owner,
            caller,
        }
    }

    impl Fixture {
        /// Lets `caller` view the songs in `folder`, once the albums and pictures are made.
        async fn show(&self, folder: &str) {
            self.access(folder, true).await;
        }

        async fn access(&self, folder: &str, given: bool) {
            let mut tx = common::begin(self.library.db.db(), self.library.household).await;
            let songs = sqlx::query_as::<_, (Uuid, Uuid)>(
                "SELECT id,file_id FROM m_music.tracks \
                 WHERE household_id=core.current_household() AND folder_path=$1",
            )
            .bind(folder)
            .fetch_all(tx.conn())
            .await
            .unwrap();
            let caller = self.caller.account_id().unwrap().uuid();
            let keys: Vec<_> = songs
                .into_iter()
                .flat_map(|(track, file)| {
                    [
                        TupleKey::new(
                            ObjectRef::new("music/track", track),
                            "source",
                            SubjectRef::new("files/file", file),
                        ),
                        TupleKey::new(
                            ObjectRef::new("files/file", file),
                            "viewer",
                            SubjectRef::new("core/account", caller),
                        ),
                    ]
                })
                .collect();
            assert!(!keys.is_empty(), "no song in {folder}");
            let (new, gone) = if given {
                (
                    keys.into_iter().map(TupleWrite::permanent).collect(),
                    vec![],
                )
            } else {
                (vec![], keys)
            };
            common::engine()
                .write(&mut tx, &self.owner, &new, &gone)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// The artwork whose original is `width` pixels wide.
        async fn picture(&self, width: i32) -> Uuid {
            let mut tx = common::begin(self.library.db.db(), self.library.household).await;
            sqlx::query_scalar(
                "SELECT id FROM m_music.artwork \
                 WHERE household_id=core.current_household() AND width=$1",
            )
            .bind(width)
            .fetch_one(tx.conn())
            .await
            .unwrap()
        }

        async fn execute(&self, sql: &'static str) {
            let mut tx = common::begin(self.library.db.db(), self.library.household).await;
            sqlx::query(sql).execute(tx.conn()).await.unwrap();
            tx.commit().await.unwrap();
        }

        async fn ask(&self, id: Uuid, size: Option<u32>, known: Option<&str>) -> Response {
            self.ask_as(&self.caller, id, size, known).await
        }

        async fn ask_as(
            &self,
            principal: &Principal,
            id: Uuid,
            size: Option<u32>,
            known: Option<&str>,
        ) -> Response {
            let mut request = http::Request::builder();
            if let Some(tag) = known {
                request = request.header(IF_NONE_MATCH, tag);
            }
            let (mut parts, ()) = request.body(()).unwrap().into_parts();
            let known = IfNoneMatch::from_request_parts(&mut parts, &())
                .await
                .unwrap();
            respond(&self.library.world.music, principal, id, size, &known)
                .await
                .unwrap_or_else(axum::response::IntoResponse::into_response)
        }

        /// The width of the picture `caller` gets, or the type of the problem.
        async fn width(&self, id: Uuid, size: Option<u32>) -> Result<u32, String> {
            let response = self.ask(id, size, None).await;
            let found = response.status() == StatusCode::OK;
            let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
            if found {
                return Ok(image::load_from_memory(&body).unwrap().width());
            }
            let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
            Err(problem["type"].as_str().unwrap().to_owned())
        }
    }

    fn not_found() -> Result<u32, String> {
        Err("urn:stube:problem:not-found".to_owned())
    }

    /// `Album` with a cover 1400 pixels wide, which `caller` sees.
    async fn album() -> (Fixture, Uuid) {
        let fixture = fixture().await;
        let library = &fixture.library;
        library
            .track("Band/Album", ("Album", "2001"), Home, Some(1400))
            .await;
        library.draw().await;
        fixture.show("Band/Album").await;
        let id = fixture.picture(1400).await;
        (fixture, id)
    }

    #[tokio::test]
    async fn size_250_returns_300() {
        let (fixture, id) = album().await;

        for (size, width) in [
            (Some(0), 128),
            (Some(128), 128),
            (Some(250), 300),
            (Some(301), 600),
            (Some(1200), 1200),
        ] {
            assert_eq!(fixture.width(id, size).await, Ok(width), "{size:?}");
        }
    }

    #[tokio::test]
    async fn no_size_and_a_larger_one_return_1200_and_never_the_original() {
        let (fixture, id) = album().await;

        for size in [None, Some(1201), Some(u32::MAX)] {
            assert_eq!(fixture.width(id, size).await, Ok(1200), "{size:?}");
        }
    }

    #[tokio::test]
    async fn an_unchanged_picture_is_304_and_not_read_again() {
        let (fixture, id) = album().await;

        let first = fixture.ask(id, Some(300), None).await;
        let headers = first.headers().clone();
        let body = to_bytes(first.into_body(), 1 << 20).await.unwrap();
        assert_eq!(headers[CONTENT_TYPE], "image/jpeg");
        assert_eq!(headers[CONTENT_LENGTH], body.len().to_string());
        assert_eq!(headers[CACHE_CONTROL], "private, no-cache");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert!(headers.contains_key(CONTENT_SECURITY_POLICY));
        let tag = headers[ETAG].to_str().unwrap();
        assert!(tag.starts_with('"'), "{tag} is weak");
        let reads = fixture.library.world.blobs.reads();

        let again = fixture.ask(id, Some(300), Some(tag)).await;
        assert_eq!(again.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(again.headers()[ETAG], tag);
        assert_eq!(again.headers()[CACHE_CONTROL], "private, no-cache");
        assert_eq!(fixture.library.world.blobs.reads(), reads);

        let other = fixture.ask(id, Some(600), Some(tag)).await;
        assert_eq!(other.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn artwork_of_invisible_album_is_404() {
        let (fixture, seen) = album().await;
        let library = &fixture.library;
        library
            .track("Private/Secret", ("Secret", "2002"), Home, Some(40))
            .await;
        library.draw().await;
        let secret = fixture.picture(40).await;

        assert_eq!(fixture.width(secret, None).await, not_found());
        assert_eq!(fixture.width(Uuid::now_v7(), None).await, not_found());

        let stranger = common::household(library.db.db(), "Elsewhere").await;
        let stranger = common::member(library.db.db(), stranger, "owner").await;
        let answer = fixture.ask_as(&stranger, seen, None, None).await;
        assert_eq!(answer.status(), StatusCode::NOT_FOUND);
        assert_eq!(library.world.blobs.reads(), 0);
    }

    #[tokio::test]
    async fn artwork_of_a_trashed_album_is_404() {
        let (fixture, id) = album().await;
        fixture
            .execute("UPDATE m_music.tracks SET trashed_at=now()")
            .await;

        assert_eq!(fixture.width(id, None).await, not_found());
    }

    #[tokio::test]
    async fn a_tag_the_caller_kept_does_not_answer_after_access_ended() {
        let (fixture, id) = album().await;
        let first = fixture.ask(id, None, None).await;
        let tag = first.headers()[ETAG].to_str().unwrap().to_owned();
        fixture
            .execute("UPDATE m_music.tracks SET trashed_at=now()")
            .await;

        let again = fixture.ask(id, None, Some(&tag)).await;
        assert_eq!(again.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn an_artist_picture_needs_a_song_of_the_artist_beside_it() {
        let fixture = fixture().await;
        let library = &fixture.library;
        library
            .track("Private/Band/One", ("One", "2001"), Home, None)
            .await;
        library
            .track("Shared/Band/Two", ("Two", "2002"), Home, None)
            .await;
        library.image("Private/Band", "artist.png", Home, 50).await;
        assert_eq!(library.draw().await, Some(50));
        let picture = fixture.picture(50).await;

        fixture.show("Shared/Band/Two").await;
        assert_eq!(fixture.width(picture, None).await, not_found());

        fixture.show("Private/Band/One").await;
        assert_eq!(fixture.width(picture, None).await, Ok(50));

        fixture
            .execute("UPDATE m_music.folder_images SET trashed_at=now()")
            .await;
        assert_eq!(fixture.width(picture, None).await, not_found());
    }

    #[tokio::test]
    async fn a_folder_cover_needs_a_song_of_the_album_in_its_folder() {
        for (other, beside) in [
            ("Shared/Album", "Private/Album"),
            ("Album/CD2", "Album/CD1"),
        ] {
            let fixture = fixture().await;
            let library = &fixture.library;
            for folder in [other, beside] {
                library.track(folder, ("Album", "2001"), Home, None).await;
            }
            library.image(beside, "cover.png", Home, 50).await;
            library.draw().await;
            let picture = fixture.picture(50).await;

            fixture.show(other).await;
            assert_eq!(fixture.width(picture, None).await, not_found(), "{other}");

            fixture.show(beside).await;
            assert_eq!(fixture.width(picture, None).await, Ok(50), "{beside}");
        }
    }

    #[tokio::test]
    async fn an_embedded_cover_goes_to_who_sees_another_copy_of_the_album() {
        let fixture = fixture().await;
        let library = &fixture.library;
        for (folder, cover) in [("Private/Album", Some(50)), ("Shared/Album", None)] {
            library.track(folder, ("Album", "2001"), Home, cover).await;
        }
        library.draw().await;
        fixture.show("Shared/Album").await;

        let picture = fixture.picture(50).await;
        assert_eq!(fixture.width(picture, None).await, Ok(50));
    }

    impl Fixture {
        /// The width of the picture `Band` shows `caller` in the list and on its page.
        async fn band(&self) -> Option<u32> {
            let ctx = &self.library.world.music;
            let list = crate::http::list_artists(ctx, &self.caller, &ArtistsQuery::default())
                .await
                .unwrap();
            let [band] = &list.items[..] else {
                panic!("one artist: {:?}", list.items);
            };
            let page = crate::http::detail_artist(ctx, &self.caller, uuid(&band.id))
                .await
                .unwrap();
            assert_eq!(page.artwork, band.artwork);
            match &band.artwork {
                Some(id) => Some(self.width(uuid(id), None).await.unwrap()),
                None => None,
            }
        }
    }

    fn uuid(id: &str) -> Uuid {
        id.parse::<stube_sdk::GlobalId>().unwrap().uuid()
    }

    #[tokio::test]
    async fn an_artist_shows_the_newest_cover_the_caller_may_see() {
        let fixture = fixture().await;
        let library = &fixture.library;
        for (folder, album, cover) in [
            ("Private/Newest", ("Newest", "2004"), Some(40)),
            ("Shared/Bare", ("Bare", "2003"), None),
            ("Shared/Newer", ("Newer", "2002"), Some(30)),
            ("Shared/Older", ("Older", "2001"), Some(20)),
        ] {
            library.track(folder, album, Home, cover).await;
        }
        assert_eq!(library.draw().await, Some(40));

        for (folder, picture) in [
            ("Shared/Bare", None),
            ("Shared/Older", Some(20)),
            ("Shared/Newer", Some(30)),
            ("Private/Newest", Some(40)),
        ] {
            fixture.show(folder).await;
            assert_eq!(fixture.band().await, picture, "{folder}");
        }
    }

    #[tokio::test]
    async fn an_artist_picture_out_of_reach_leaves_a_cover_the_caller_may_see() {
        let fixture = fixture().await;
        let library = &fixture.library;
        library
            .track("Private/Band/One", ("One", "2001"), Home, None)
            .await;
        library
            .track("Shared/Band/Two", ("Two", "2002"), Home, Some(30))
            .await;
        library.image("Private/Band", "artist.png", Home, 50).await;
        library.draw().await;

        fixture.show("Shared/Band/Two").await;
        assert_eq!(fixture.band().await, Some(30));
        fixture.show("Private/Band/One").await;
        assert_eq!(fixture.band().await, Some(50));
    }

    #[tokio::test]
    async fn albums_and_tracks_name_their_cover() {
        let (fixture, id) = album().await;
        fixture
            .library
            .track("Band/Bare", ("Bare", "2002"), Home, None)
            .await;
        fixture.library.draw().await;
        fixture.show("Band/Bare").await;
        let cover = Some(format!("stube:music:artwork:{id}"));
        let (ctx, caller) = (&fixture.library.world.music, &fixture.caller);

        let albums = crate::http::list(ctx, caller, &AlbumsQuery::default())
            .await
            .unwrap();
        let [with, without] = &albums.items[..] else {
            panic!("two albums: {:?}", albums.items);
        };
        assert_eq!((&with.artwork, &without.artwork), (&cover, &None));
        let page = crate::http::detail(ctx, caller, uuid(&with.id))
            .await
            .unwrap();
        assert_eq!(page.artwork, cover);
        let track = &page.discs[0].tracks[0].id;
        let track = crate::http::detail_track(ctx, caller, uuid(track))
            .await
            .unwrap();
        assert_eq!(track.album.unwrap().artwork, cover);
        let tracks = crate::http::list_tracks(ctx, caller, &TracksQuery::default())
            .await
            .unwrap();
        let covers: Vec<_> = tracks
            .items
            .into_iter()
            .map(|track| track.album.unwrap().artwork)
            .collect();
        assert_eq!(covers.iter().flatten().count(), 1);
        let artist = crate::http::list_artists(ctx, caller, &ArtistsQuery::default())
            .await
            .unwrap();
        let artist = crate::http::detail_artist(ctx, caller, uuid(&artist.items[0].id))
            .await
            .unwrap();
        let covers: Vec<_> = artist.albums.iter().map(|album| &album.artwork).collect();
        assert_eq!(covers, [&cover, &None]);
    }

    impl Fixture {
        /// The artwork every read names for the one album `caller` sees, which must agree.
        async fn named(&self) -> Option<String> {
            let (ctx, caller) = (&self.library.world.music, &self.caller);
            let list = crate::http::list(ctx, caller, &AlbumsQuery::default())
                .await
                .unwrap();
            let [album] = &list.items[..] else {
                panic!("one album: {:?}", list.items);
            };
            let page = crate::http::detail(ctx, caller, uuid(&album.id))
                .await
                .unwrap();
            let mut named = vec![page.artwork];
            let tracks = crate::http::list_tracks(ctx, caller, &TracksQuery::default())
                .await
                .unwrap();
            for track in tracks.items {
                let detail = crate::http::detail_track(ctx, caller, uuid(&track.id))
                    .await
                    .unwrap();
                named.extend([track.album.unwrap().artwork, detail.album.unwrap().artwork]);
            }
            let artists = crate::http::list_artists(ctx, caller, &ArtistsQuery::default())
                .await
                .unwrap();
            for artist in artists.items {
                let page = crate::http::detail_artist(ctx, caller, uuid(&artist.id))
                    .await
                    .unwrap();
                named.extend([artist.artwork, page.artwork]);
                named.extend(page.albums.into_iter().map(|album| album.artwork));
            }
            for other in &named {
                assert_eq!(other, &album.artwork, "{named:?}");
            }
            album.artwork.clone()
        }
    }

    #[tokio::test]
    async fn an_album_names_a_folder_cover_only_to_who_sees_a_song_beside_it() {
        for (other, beside) in [
            ("Shared/Album", "Private/Album"),
            ("Album/CD2", "Album/CD1"),
        ] {
            let fixture = fixture().await;
            let library = &fixture.library;
            for folder in [other, beside] {
                library.track(folder, ("Album", "2001"), Home, None).await;
            }
            library.image(beside, "cover.png", Home, 50).await;
            library.draw().await;

            fixture.show(other).await;
            assert_eq!(fixture.named().await, None, "{other}");

            fixture.show(beside).await;
            let picture = fixture.picture(50).await;
            let cover = Some(format!("stube:music:artwork:{picture}"));
            assert_eq!(fixture.named().await, cover, "{beside}");
        }
    }

    #[tokio::test]
    async fn an_artist_skips_a_folder_cover_the_caller_may_not_see() {
        let fixture = fixture().await;
        let library = &fixture.library;
        for folder in ["Private/Newer", "Shared/Newer"] {
            library.track(folder, ("Newer", "2002"), Home, None).await;
        }
        library.image("Private/Newer", "cover.png", Home, 50).await;
        library
            .track("Shared/Older", ("Older", "2001"), Home, Some(20))
            .await;
        assert_eq!(library.draw().await, Some(50));

        fixture.show("Shared/Newer").await;
        assert_eq!(fixture.band().await, None);
        fixture.show("Shared/Older").await;
        assert_eq!(fixture.band().await, Some(20));
        fixture.show("Private/Newer").await;
        assert_eq!(fixture.band().await, Some(50));
    }

    /// Copies of one album in `folders`, each beside its own `cover.png`.
    async fn copies(folders: &[(&str, u32)]) -> Fixture {
        let fixture = fixture().await;
        for (folder, width) in folders {
            let library = &fixture.library;
            library.track(folder, ("Album", "2001"), Home, None).await;
            library.image(folder, "cover.png", Home, *width).await;
        }
        fixture.library.draw().await;
        fixture
    }

    impl Fixture {
        /// The width of the cover every read names for the one album `caller` sees.
        async fn cover(&self) -> Option<u32> {
            match self.named().await {
                Some(id) => Some(self.width(uuid(&id), None).await.unwrap()),
                None => None,
            }
        }

        async fn another_member(&mut self) {
            let library = &self.library;
            self.caller = common::member(library.db.db(), library.household, "member").await;
        }
    }

    #[tokio::test]
    async fn each_person_gets_the_cover_beside_their_own_copy() {
        let mut fixture = copies(&[("Ada", 50), ("Ben", 60), ("Cleo", 70)]).await;
        let (ada, ben) = (fixture.picture(50).await, fixture.picture(60).await);
        assert_eq!(fixture.width(ada, None).await, not_found());

        fixture.show("Ada").await;
        assert_eq!(fixture.cover().await, Some(50));
        assert_eq!(fixture.width(ben, None).await, not_found());

        fixture.another_member().await;
        fixture.show("Ben").await;
        assert_eq!(fixture.cover().await, Some(60));
        assert_eq!(fixture.width(ada, None).await, not_found());

        // Who sees several gets the one of the household, which is the first of the best.
        fixture.show("Cleo").await;
        assert_eq!(fixture.cover().await, Some(60));
        fixture.show("Ada").await;
        assert_eq!(fixture.cover().await, Some(50));
    }

    #[tokio::test]
    async fn the_same_picture_beside_two_copies_goes_to_both_people() {
        for folder in ["Ada", "Ben"] {
            let fixture = copies(&[("Ada", 50), ("Ben", 50)]).await;
            fixture.show(folder).await;
            assert_eq!(fixture.cover().await, Some(50), "{folder}");
        }
    }

    #[tokio::test]
    async fn a_picture_in_a_song_goes_before_a_cover_beside_ones_own_copy() {
        let fixture = copies(&[("Ada", 50)]).await;
        let library = &fixture.library;
        library
            .track("Ben", ("Album", "2001"), Home, Some(60))
            .await;
        library.draw().await;
        fixture.show("Ada").await;
        assert_eq!(fixture.cover().await, Some(60));
    }

    #[tokio::test]
    async fn a_cover_goes_when_access_to_the_copy_beside_it_ends() {
        let fixture = copies(&[("Ada", 50), ("Ben", 60)]).await;
        let ben = fixture.picture(60).await;
        fixture.show("Ada").await;
        fixture.show("Ben").await;
        assert_eq!(fixture.width(ben, None).await, Ok(60));
        fixture.access("Ben", false).await;
        assert_eq!(fixture.width(ben, None).await, not_found());
        assert_eq!(fixture.cover().await, Some(50));
    }

    #[tokio::test]
    async fn a_cover_moves_with_its_folder_and_not_without_the_songs() {
        let fixture = copies(&[("Ada", 50), ("Ben", 60)]).await;
        let ben = fixture.picture(60).await;
        fixture.show("Ben").await;
        for table in [
            "UPDATE m_music.tracks SET folder_path='New' WHERE folder_path='Ben'",
            "UPDATE m_music.folder_images SET folder_path='New' WHERE folder_path='Ben'",
        ] {
            fixture.execute(table).await;
        }
        assert_eq!(fixture.cover().await, Some(60), "before the job");
        fixture.library.draw().await;
        assert_eq!(fixture.cover().await, Some(60), "after the job");

        // The files go to another space, the image first.
        let space = "space_id='0190aa00-0000-7000-8000-000000000001' WHERE folder_path='New'";
        let images = format!("UPDATE m_music.folder_images SET {space}");
        fixture.execute(images.leak()).await;
        assert_eq!(fixture.width(ben, None).await, not_found());
        assert_eq!(fixture.cover().await, None);
        let tracks = format!("UPDATE m_music.tracks SET {space}");
        fixture.execute(tracks.leak()).await;
        fixture.library.draw().await;
        assert_eq!(fixture.cover().await, Some(60));
    }

    #[tokio::test]
    async fn the_next_best_image_follows_one_that_goes() {
        let fixture = copies(&[("Ada", 50), ("Ben", 60)]).await;
        fixture.library.image("Ben", "front.png", Home, 70).await;
        fixture.library.draw().await;
        fixture.show("Ben").await;
        assert_eq!(fixture.cover().await, Some(60));
        fixture
            .execute(
                "UPDATE m_music.folder_images SET trashed_at=now() \
                 WHERE folder_path='Ben' AND priority=0",
            )
            .await;
        assert_eq!(fixture.cover().await, None, "before the job");
        fixture.library.draw().await;
        assert_eq!(fixture.cover().await, Some(70));
    }

    #[tokio::test]
    async fn an_album_the_job_has_not_seen_shows_what_it_showed_before() {
        for (folder, expected) in [("Ada", Some(50)), ("Ben", None)] {
            let fixture = copies(&[("Ada", 50), ("Ben", 60)]).await;
            fixture.show(folder).await;
            for sql in [
                "DELETE FROM m_music.album_covers",
                "UPDATE m_music.albums SET cover_source=NULL",
            ] {
                fixture.execute(sql).await;
            }
            assert_eq!(fixture.cover().await, expected, "{folder}");
        }
    }
}

//! Search sources for the Music library (music design D12): the four object types,
//! their documents and the paging a reindex walks them by.
//!
//! A document holds only what a caller with `view` on the object may read. Album and
//! artist `view` follows any one of their tracks, while their other children may be
//! hidden from that caller, so no child title — a track, a folder-name fallback — is
//! copied into a parent's document, and a search snippet cannot quote one.

use std::sync::Arc;

use stube_sdk::db::sqlx;
use stube_sdk::jobs::ErrorCode;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::search::{DocumentPage, DocumentSource, Facet, IndexDocument, SearchSource};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{BoxFuture, Contributions, CoreProblem, GlobalId, ModuleCtx, Problem, TxScope};
use uuid::Uuid;

/// The most objects one reindex page carries.
const PAGE: i64 = 200;

const TRACK_TYPE: &str = "music/track";
const ALBUM_TYPE: &str = "music/album";
const ARTIST_TYPE: &str = "music/artist";
const PLAYLIST_TYPE: &str = "music/playlist";

/// One indexed object type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Type {
    Track,
    Album,
    Artist,
    Playlist,
}

impl Type {
    const fn name(self) -> &'static str {
        match self {
            Self::Track => TRACK_TYPE,
            Self::Album => ALBUM_TYPE,
            Self::Artist => ARTIST_TYPE,
            Self::Playlist => PLAYLIST_TYPE,
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name.trim_start_matches("music/") {
            "track" => Some(Self::Track),
            "album" => Some(Self::Album),
            "artist" => Some(Self::Artist),
            "playlist" => Some(Self::Playlist),
            _ => None,
        }
    }
}

/// Adds the four sources, each paged for a reindex and visible with `view`.
pub fn contribute(contributions: &mut Contributions) {
    for source in sources() {
        contributions.add(source);
    }
}

/// The four sources Music contributes.
#[must_use]
pub fn sources() -> Vec<SearchSource> {
    vec![
        SearchSource::new(TRACK_TYPE, Arc::new(Source(Type::Track))),
        SearchSource::new(ALBUM_TYPE, Arc::new(Source(Type::Album))),
        SearchSource::new(ARTIST_TYPE, Arc::new(Source(Type::Artist))),
        SearchSource::new(PLAYLIST_TYPE, Arc::new(Source(Type::Playlist))),
    ]
}

#[derive(Debug)]
struct Source(Type);

impl DocumentSource for Source {
    fn page<'a>(
        &'a self,
        scope: &'a TxScope,
        cursor: Option<String>,
    ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
        Box::pin(async move {
            let ctx = crate::index::module_context()
                .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
            page(ctx, self.0, scope, cursor.as_deref()).await
        })
    }
}

async fn page(
    ctx: &ModuleCtx,
    type_: Type,
    scope: &TxScope,
    cursor: Option<&str>,
) -> Result<DocumentPage, Problem> {
    let after = cursor
        .map(|cursor| {
            Uuid::parse_str(cursor).map_err(|_| {
                Problem::validation([stube_sdk::FieldError::new(
                    "/cursor",
                    "must be a document cursor",
                )])
            })
        })
        .transpose()?;
    let mut tx = ctx.begin(scope).await?;
    let ids = sqlx::query_scalar::<_, Uuid>(page_query(type_))
        .bind(after)
        .bind(PAGE)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| {
            tracing::warn!(%error, ?type_, "Music search source page failed");
            Problem::core(CoreProblem::Internal)
        })?;
    let mut documents = Vec::with_capacity(ids.len());
    for id in &ids {
        if let Some(document) = document(&mut tx, type_, *id).await.map_err(|error| {
            tracing::warn!(?error, %id, ?type_, "Music search document build failed");
            Problem::core(CoreProblem::Internal)
        })? {
            documents.push(document);
        }
    }
    tx.commit().await?;
    let next_cursor = (i64::try_from(ids.len()).unwrap_or(PAGE) == PAGE)
        .then(|| ids.last().map(ToString::to_string))
        .flatten();
    Ok(DocumentPage::new(documents, next_cursor))
}

fn page_query(type_: Type) -> &'static str {
    match type_ {
        Type::Track => {
            "SELECT id FROM m_music.tracks \
             WHERE household_id=core.current_household() AND trashed_at IS NULL \
               AND ($1::uuid IS NULL OR id > $1) \
             ORDER BY id LIMIT $2"
        }
        Type::Album => {
            "SELECT id FROM m_music.albums \
             WHERE household_id=core.current_household() AND ($1::uuid IS NULL OR id > $1) \
             ORDER BY id LIMIT $2"
        }
        Type::Artist => {
            "SELECT id FROM m_music.artists \
             WHERE household_id=core.current_household() AND ($1::uuid IS NULL OR id > $1) \
             ORDER BY id LIMIT $2"
        }
        Type::Playlist => {
            "SELECT id FROM m_music.playlists \
             WHERE household_id=core.current_household() AND ($1::uuid IS NULL OR id > $1) \
             ORDER BY id LIMIT $2"
        }
    }
}

/// Submits the document of a changed object.
///
/// # Errors
///
/// The error code of a failed read, a missing Search service or a refused document.
pub(crate) async fn submit(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    type_name: &str,
    id: Uuid,
) -> Result<(), ErrorCode> {
    let Some(type_) = Type::from_name(type_name) else {
        return Ok(());
    };
    let Some(document) = document(tx, type_, id).await? else {
        return Ok(());
    };
    ctx.search()
        .map_err(|error| {
            tracing::warn!(?error, %type_name, "Music Search service unavailable");
            error_code("search-unavailable")
        })?
        .index(tx, document)
        .await
        .map_err(|error| {
            tracing::warn!(%error, %type_name, %id, "Music search document submission failed");
            error_code("search-index-failed")
        })
}

/// Removes the document of a deleted object at `revision`.
///
/// # Errors
///
/// The error code of a missing Search service or a refused tombstone.
pub(crate) async fn remove(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    type_name: &str,
    id: Uuid,
    revision: i64,
) -> Result<(), ErrorCode> {
    let Some(type_) = Type::from_name(type_name) else {
        return Ok(());
    };
    let subject = GlobalId::from_parts(
        crate::MODULE_ID,
        type_.name().trim_start_matches("music/"),
        id,
    )
    .map_err(|error| {
        tracing::warn!(%error, %id, "Music search removal id is invalid");
        error_code("search-id-invalid")
    })?;
    ctx.search()
        .map_err(|error| {
            tracing::warn!(?error, %type_name, "Music Search service unavailable");
            error_code("search-unavailable")
        })?
        .remove(tx, &subject, revision)
        .await
        .map_err(|error| {
            tracing::warn!(%error, %type_name, %id, "Music search removal failed");
            error_code("search-remove-failed")
        })
}

async fn document(
    tx: &mut HouseholdTx,
    type_: Type,
    id: Uuid,
) -> Result<Option<IndexDocument>, ErrorCode> {
    match type_ {
        Type::Track => track_document(tx, id).await,
        Type::Album => album_document(tx, id).await,
        Type::Artist => artist_document(tx, id).await,
        Type::Playlist => playlist_document(tx, id).await,
    }
}

type TrackRow = (
    String,
    i64,
    Option<String>,
    Option<i16>,
    Vec<String>,
    Option<String>,
    Vec<String>,
    Vec<String>,
    Vec<String>,
    OffsetDateTime,
    OffsetDateTime,
);

async fn track_document(
    tx: &mut HouseholdTx,
    id: Uuid,
) -> Result<Option<IndexDocument>, ErrorCode> {
    let row = sqlx::query_as::<_, TrackRow>(
        "SELECT t.title, t.revision, t.comment, t.year, t.genres, \
                coalesce(a.title, t.tag_metadata->>'album'), \
                (SELECT coalesce(array_agg(ar.name ORDER BY ta.position), '{}') \
                   FROM m_music.track_artists ta JOIN m_music.artists ar \
                     ON ar.household_id=ta.household_id AND ar.id=ta.artist_id \
                  WHERE ta.household_id=t.household_id AND ta.track_id=t.id AND ta.role='artist'), \
                (SELECT coalesce(array_agg(ar.name ORDER BY ta.position), '{}') \
                   FROM m_music.track_artists ta JOIN m_music.artists ar \
                     ON ar.household_id=ta.household_id AND ar.id=ta.artist_id \
                  WHERE ta.household_id=t.household_id AND ta.track_id=t.id AND ta.role='composer'), \
                (SELECT coalesce(array_agg(ar.name ORDER BY aa.position), '{}') \
                   FROM m_music.album_artists aa JOIN m_music.artists ar \
                     ON ar.household_id=aa.household_id AND ar.id=aa.artist_id \
                  WHERE aa.household_id=t.household_id AND aa.album_id=t.album_id), \
                t.created_at, t.updated_at \
         FROM m_music.tracks t LEFT JOIN m_music.albums a \
           ON a.household_id=t.household_id AND a.id=t.album_id \
         WHERE t.household_id=core.current_household() AND t.id=$1 AND t.trashed_at IS NULL",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, %id, "Music track document read failed");
        error_code("database-unavailable")
    })?;
    let Some((
        title,
        revision,
        comment,
        year,
        genres,
        album,
        artists,
        composers,
        album_artists,
        created_at,
        updated_at,
    )) = row
    else {
        return Ok(None);
    };
    let year = year.map(|year| year.to_string());
    let body = body_of([
        artists.join(", "),
        album.unwrap_or_default(),
        album_artists.join(", "),
        composers.join(", "),
        genres.join(", "),
        year.clone().unwrap_or_default(),
        comment.unwrap_or_default(),
    ]);
    let mut document = IndexDocument::new(
        GlobalId::from_parts(crate::MODULE_ID, "track", id)
            .map_err(|_| error_code("search-id-invalid"))?,
        revision,
        title,
        body,
        created_at,
        updated_at,
    )
    .facet(Facet::new("kind", ["track"]))
    .facet(Facet::new("genre", genres))
    .facet(Facet::new("artist", artists));
    if let Some(year) = year {
        document = document.facet(Facet::new("year", [year]));
    }
    Ok(Some(document))
}

type AlbumRow = (
    String,
    i64,
    Option<i16>,
    Vec<String>,
    Vec<String>,
    OffsetDateTime,
    OffsetDateTime,
);

async fn album_document(
    tx: &mut HouseholdTx,
    id: Uuid,
) -> Result<Option<IndexDocument>, ErrorCode> {
    let row = sqlx::query_as::<_, AlbumRow>(
        "SELECT a.title, a.revision, a.year, a.record_labels, \
                (SELECT coalesce(array_agg(ar.name ORDER BY aa.position), '{}') \
                   FROM m_music.album_artists aa JOIN m_music.artists ar \
                     ON ar.household_id=aa.household_id AND ar.id=aa.artist_id \
                  WHERE aa.household_id=a.household_id AND aa.album_id=a.id), \
                a.created_at, a.updated_at \
         FROM m_music.albums a \
         WHERE a.household_id=core.current_household() AND a.id=$1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, %id, "Music album document read failed");
        error_code("database-unavailable")
    })?;
    let Some((title, revision, year, labels, artists, created_at, updated_at)) = row else {
        return Ok(None);
    };
    let year = year.map(|year| year.to_string());
    let body = body_of([
        artists.join(", "),
        year.clone().unwrap_or_default(),
        labels.join(", "),
    ]);
    let mut document = IndexDocument::new(
        GlobalId::from_parts(crate::MODULE_ID, "album", id)
            .map_err(|_| error_code("search-id-invalid"))?,
        revision,
        title,
        body,
        created_at,
        updated_at,
    )
    .facet(Facet::new("kind", ["album"]))
    .facet(Facet::new("artist", artists));
    if let Some(year) = year {
        document = document.facet(Facet::new("year", [year]));
    }
    Ok(Some(document))
}

type ArtistRow = (String, String, i64, OffsetDateTime, OffsetDateTime);

async fn artist_document(
    tx: &mut HouseholdTx,
    id: Uuid,
) -> Result<Option<IndexDocument>, ErrorCode> {
    let row = sqlx::query_as::<_, ArtistRow>(
        "SELECT name, sort_name, revision, created_at, updated_at FROM m_music.artists \
         WHERE household_id=core.current_household() AND id=$1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, %id, "Music artist document read failed");
        error_code("database-unavailable")
    })?;
    let Some((name, sort_name, revision, created_at, updated_at)) = row else {
        return Ok(None);
    };
    Ok(Some(
        IndexDocument::new(
            GlobalId::from_parts(crate::MODULE_ID, "artist", id)
                .map_err(|_| error_code("search-id-invalid"))?,
            revision,
            name,
            sort_name,
            created_at,
            updated_at,
        )
        .facet(Facet::new("kind", ["artist"])),
    ))
}

type PlaylistRow = (String, Option<String>, i64, OffsetDateTime, OffsetDateTime);

async fn playlist_document(
    tx: &mut HouseholdTx,
    id: Uuid,
) -> Result<Option<IndexDocument>, ErrorCode> {
    let row = sqlx::query_as::<_, PlaylistRow>(
        "SELECT name, comment, revision, created_at, updated_at FROM m_music.playlists \
         WHERE household_id=core.current_household() AND id=$1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, %id, "Music playlist document read failed");
        error_code("database-unavailable")
    })?;
    let Some((name, comment, revision, created_at, updated_at)) = row else {
        return Ok(None);
    };
    Ok(Some(
        IndexDocument::new(
            GlobalId::from_parts(crate::MODULE_ID, "playlist", id)
                .map_err(|_| error_code("search-id-invalid"))?,
            revision,
            name,
            comment.unwrap_or_default(),
            created_at,
            updated_at,
        )
        .facet(Facet::new("kind", ["playlist"])),
    ))
}

fn body_of<const N: usize>(parts: [String; N]) -> String {
    parts
        .into_iter()
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn error_code(slug: &'static str) -> ErrorCode {
    ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use stube_db::ModuleTxSource;
    use stube_db::testing::TestDb;
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::db::sqlx;
    use stube_sdk::events::{DeliveryTx, EventEnvelope, EventId};
    use stube_sdk::scope::TxScope;
    use stube_sdk::time::OffsetDateTime;
    use stube_sdk::{GlobalId, HouseholdId, TxSource};
    use uuid::Uuid;

    use super::Type;
    use crate::assemble::{self, AlbumRefreshPayload};
    use crate::music_test_common as common;

    struct Fixture {
        db: TestDb,
        household: HouseholdId,
        world: common::World,
    }

    async fn fixture() -> Fixture {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Music search").await;
        let files = common::Files::default();
        let world = common::world(db.db(), &files);
        Fixture {
            db,
            household,
            world,
        }
    }

    struct Seeded {
        track: Uuid,
        file: Uuid,
        folder: Uuid,
    }

    async fn seed(
        fixture: &Fixture,
        title: &str,
        album: &str,
        artist: &str,
        genre: &str,
        year: &str,
    ) -> Seeded {
        let track = Uuid::now_v7();
        let file = Uuid::now_v7();
        let folder = Uuid::now_v7();
        let metadata = json!({
            "album": album,
            "album_sort": album,
            "album_artists": [artist],
            "album_artist_sorts": [artist],
            "artists": [artist],
            "artist_sorts": [artist],
            "artist_credit": artist,
            "composers": [],
            "compilation": false,
            "mbid_artists": [],
            "mbid_release": null,
            "mbid_release_group": null,
            "mbid_album_artists": [],
            "release_types": [],
            "labels": ["Parlophone"],
            "year": year,
            "release_date": year,
            "original_date": null,
            "genres": [genre]
        });
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id, id, file_id, file_version, space_id, folder_id, size, mime, \
              folder_path, file_name, state, title, sort_title, title_key, genres, year, \
              tag_metadata) \
             VALUES (core.current_household(), $1, $2, 1, $3, $4, 1024, 'audio/flac', \
                     $5, 'track.flac', 'indexed', $6, $6, $6, $7, $8::smallint, $9)",
        )
        .bind(track)
        .bind(file)
        .bind(Uuid::now_v7())
        .bind(folder)
        .bind(album)
        .bind(title)
        .bind([genre])
        .bind(year.parse::<i16>().ok())
        .bind(metadata)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        Seeded {
            track,
            file,
            folder,
        }
    }

    async fn set_label(fixture: &Fixture, track: Uuid, label: &str) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "UPDATE m_music.tracks SET tag_metadata=jsonb_set(tag_metadata, '{labels}', $2) \
             WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(track)
        .bind(json!([label]))
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn mark_trashed(fixture: &Fixture, track: Uuid) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "UPDATE m_music.tracks SET trashed_at=now() \
             WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(track)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn add_track_sources(
        fixture: &Fixture,
        caller: &stube_sdk::Principal,
        tracks: &[&Seeded],
    ) {
        let tuples = tracks
            .iter()
            .map(|seeded| {
                TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("music/track", seeded.track),
                    "source",
                    SubjectRef::new("files/file", seeded.file),
                ))
            })
            .collect::<Vec<_>>();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        common::engine()
            .write(&mut tx, caller, &tuples, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn refresh(fixture: &Fixture) {
        assemble::run(
            &fixture.world.music,
            &TxScope::for_job(fixture.household, "music.album-refresh"),
            AlbumRefreshPayload::default(),
        )
        .await;
    }

    async fn submit(fixture: &Fixture, type_name: &str, id: Uuid) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        super::submit(&fixture.world.music, &mut tx, type_name, id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    fn document(fixture: &Fixture, type_name: &str, id: Uuid) -> stube_sdk::search::IndexDocument {
        let id = GlobalId::from_parts(crate::MODULE_ID, type_name, id).unwrap();
        fixture
            .world
            .search
            .document(&id)
            .expect("document was submitted")
    }

    async fn album_id(fixture: &Fixture, title: &str) -> Uuid {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let id = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM m_music.albums \
             WHERE household_id=core.current_household() AND title=$1",
        )
        .bind(title)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn artist_id(fixture: &Fixture, name: &str) -> Uuid {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let id = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM m_music.artists \
             WHERE household_id=core.current_household() AND name=$1",
        )
        .bind(name)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    fn facet(document: &stube_sdk::search::IndexDocument, key: &str) -> Vec<String> {
        document
            .facets
            .iter()
            .find(|facet| facet.key == key)
            .map(|facet| facet.values.clone())
            .unwrap_or_default()
    }

    async fn page(
        fixture: &Fixture,
        type_: Type,
        cursor: Option<Uuid>,
    ) -> stube_sdk::search::DocumentPage {
        let scope = TxScope::for_job(fixture.household, "music.search-test");
        super::page(
            &fixture.world.music,
            type_,
            &scope,
            cursor.map(|id| id.to_string()).as_deref(),
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn track_document_body_has_artists_album_genres() {
        let fixture = fixture().await;
        let track = seed(
            &fixture,
            "Come Together",
            "Abbey Road",
            "The Beatles",
            "Rock",
            "1969",
        )
        .await;
        refresh(&fixture).await;
        submit(&fixture, "track", track.track).await;

        let document = document(&fixture, "track", track.track);
        assert_eq!(document.title, "Come Together");
        for expected in ["The Beatles", "Abbey Road", "Rock", "1969"] {
            assert!(
                document.body.contains(expected),
                "body lacks {expected}: {}",
                document.body
            );
        }
        assert_eq!(facet(&document, "kind"), ["track"]);
        assert_eq!(facet(&document, "genre"), ["Rock"]);
        assert_eq!(facet(&document, "artist"), ["The Beatles"]);
        assert_eq!(facet(&document, "year"), ["1969"]);
        assert!(document.revision >= 1);
    }

    #[tokio::test]
    async fn deleted_track_is_removed() {
        let fixture = fixture().await;
        let track = seed(
            &fixture,
            "Come Together",
            "Abbey Road",
            "The Beatles",
            "Rock",
            "1969",
        )
        .await;
        refresh(&fixture).await;
        submit(&fixture, "track", track.track).await;
        let id = GlobalId::from_parts(crate::MODULE_ID, "track", track.track).unwrap();
        assert!(fixture.world.search.document(&id).is_some());

        let file = GlobalId::from_parts("files", "file", track.file).unwrap();
        let parent = GlobalId::from_parts("files", "folder", track.folder).unwrap();
        let event = EventEnvelope::new(
            EventId::new(),
            fixture.household,
            "files",
            "dev.stube.files.file.trashed",
            file.clone(),
            json!({
                "id": file.to_string(),
                "space": Uuid::now_v7(),
                "parent": parent.to_string(),
                "path": "/Abbey Road/track.flac",
                "name": "track.flac",
                "media_type": "audio/flac",
                "size": 1024,
                "live": false,
            }),
            OffsetDateTime::now_utc(),
        )
        .with_subject_version(Some(2));

        let scope = TxScope::for_event(fixture.household, event.id.uuid().to_string());
        let tx = ModuleTxSource::new(fixture.db.db().clone(), crate::MODULE_ID)
            .unwrap()
            .begin(&scope)
            .await
            .unwrap();
        let mut delivery = DeliveryTx::household(tx, scope);
        crate::ingest::handle_delivery(&fixture.world.music, &mut delivery, &event)
            .await
            .unwrap();
        delivery.into_household().unwrap().commit().await.unwrap();

        assert!(
            fixture
                .world
                .search
                .removals()
                .iter()
                .any(|(removed, revision)| removed == &id && *revision >= 1),
            "the deleted track is removed at its new revision: {:?}",
            fixture.world.search.removals()
        );
    }

    #[tokio::test]
    async fn document_source_pages_all_albums() {
        let fixture = fixture().await;
        for (title, album) in [
            ("Come Together", "Abbey Road"),
            ("Riders on the Storm", "L.A. Woman"),
            ("Pyramid Song", "Amnesiac"),
        ] {
            seed(&fixture, title, album, "The Beatles", "Rock", "1969").await;
        }
        refresh(&fixture).await;

        let first = page(&fixture, Type::Album, None).await;
        assert_eq!(first.documents.len(), 3, "every album is paged");
        assert!(first.next_cursor.is_none(), "three albums fit one page");
        let titles = first
            .documents
            .iter()
            .map(|document| document.title.as_str())
            .collect::<Vec<_>>();
        for album in ["Abbey Road", "L.A. Woman", "Amnesiac"] {
            assert!(titles.contains(&album), "{album} is missing: {titles:?}");
        }

        let cursor = first.documents[0].id.uuid();
        let rest = page(&fixture, Type::Album, Some(cursor)).await;
        assert_eq!(
            rest.documents.len(),
            2,
            "the cursor skips the objects it names"
        );
        let after_last = rest.documents[1].id.uuid();
        assert!(
            page(&fixture, Type::Album, Some(after_last))
                .await
                .documents
                .is_empty(),
            "no album follows the last one"
        );
    }

    #[tokio::test]
    async fn album_body_has_no_track_titles() {
        let fixture = fixture().await;
        seed(
            &fixture,
            "Come Together",
            "Abbey Road",
            "The Beatles",
            "Rock",
            "1969",
        )
        .await;
        seed(
            &fixture,
            "Something",
            "Abbey Road",
            "The Beatles",
            "Rock",
            "1969",
        )
        .await;
        refresh(&fixture).await;

        let album = album_id(&fixture, "Abbey Road").await;
        submit(&fixture, "album", album).await;

        let document = document(&fixture, "album", album);
        assert_eq!(document.title, "Abbey Road");
        assert!(document.body.contains("The Beatles"), "{}", document.body);
        assert!(document.body.contains("1969"), "{}", document.body);
        for track in ["Come Together", "Something"] {
            assert!(
                !document.body.contains(track),
                "album body quotes a track title: {}",
                document.body
            );
        }
    }

    #[tokio::test]
    async fn hidden_track_title_not_in_any_parent_snippet() {
        let fixture = fixture().await;
        seed(
            &fixture,
            "Hidden Track",
            "Abbey Road",
            "The Beatles",
            "Rock",
            "1969",
        )
        .await;
        seed(
            &fixture,
            "Come Together",
            "Abbey Road",
            "The Beatles",
            "Rock",
            "1969",
        )
        .await;
        refresh(&fixture).await;

        let album = album_id(&fixture, "Abbey Road").await;
        let artist = artist_id(&fixture, "The Beatles").await;
        submit(&fixture, "album", album).await;
        submit(&fixture, "artist", artist).await;

        for (type_name, id) in [("album", album), ("artist", artist)] {
            let document = document(&fixture, type_name, id);
            assert!(
                !document.body.contains("Hidden Track"),
                "{type_name} body quotes a hidden track title: {}",
                document.body
            );
            assert!(
                !document.title.contains("Hidden Track"),
                "{type_name} title quotes a hidden track title: {}",
                document.title
            );
            assert!(
                !document.body.contains("Come Together"),
                "{type_name} body quotes a track title: {}",
                document.body
            );
        }
    }

    struct SiblingTracks {
        visible: Seeded,
        hidden: Seeded,
        trashed: Seeded,
    }

    async fn seed_sibling_tracks(fixture: &Fixture) -> SiblingTracks {
        let visible = seed(
            &fixture,
            "Visible Track",
            "Shared Album",
            "The Artist",
            "Rock",
            "2001",
        )
        .await;
        let hidden = seed(
            &fixture,
            "Hidden Track",
            "Shared Album",
            "The Artist",
            "Rock",
            "2001",
        )
        .await;
        let trashed = seed(
            &fixture,
            "Trashed Track",
            "Shared Album",
            "The Artist",
            "Rock",
            "2001",
        )
        .await;
        set_label(&fixture, visible.track, "Visible Label").await;
        set_label(&fixture, hidden.track, "Hidden Sibling Label").await;
        set_label(&fixture, trashed.track, "Trashed Sibling Label").await;
        mark_trashed(&fixture, trashed.track).await;
        SiblingTracks {
            visible,
            hidden,
            trashed,
        }
    }

    async fn authorize_sibling_tracks(
        fixture: &Fixture,
        tracks: &SiblingTracks,
    ) -> stube_sdk::Principal {
        let caller = common::member(fixture.db.db(), fixture.household, "member").await;
        for track in [&tracks.visible, &tracks.trashed] {
            let file = GlobalId::from_parts("files", "file", track.file).unwrap();
            common::grant(fixture.db.db(), fixture.household, &caller, &file).await;
        }
        add_track_sources(
            fixture,
            &caller,
            &[&tracks.visible, &tracks.hidden, &tracks.trashed],
        )
        .await;
        refresh(fixture).await;
        caller
    }

    async fn assert_partial_album_visibility(
        fixture: &Fixture,
        caller: &stube_sdk::Principal,
        album: Uuid,
        tracks: &SiblingTracks,
    ) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let authz = common::engine();
        assert!(
            authz
                .check(
                    &mut tx,
                    caller,
                    "view",
                    &ObjectRef::new("music/album", album),
                )
                .await
                .unwrap()
        );
        assert!(
            authz
                .check(
                    &mut tx,
                    caller,
                    "view",
                    &ObjectRef::new("music/track", tracks.visible.track),
                )
                .await
                .unwrap()
        );
        assert!(
            !authz
                .check(
                    &mut tx,
                    caller,
                    "view",
                    &ObjectRef::new("music/track", tracks.hidden.track),
                )
                .await
                .unwrap()
        );
        tx.commit().await.unwrap();
    }

    async fn stored_album_labels(fixture: &Fixture, album: Uuid) -> Vec<String> {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let labels = sqlx::query_scalar::<_, Vec<String>>(
            "SELECT record_labels FROM m_music.albums \
             WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(album)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        labels
    }

    #[tokio::test]
    async fn hidden_and_trashed_sibling_labels_are_not_searchable_or_snippeted() {
        let fixture = fixture().await;
        let tracks = seed_sibling_tracks(&fixture).await;
        let caller = authorize_sibling_tracks(&fixture, &tracks).await;
        let album = album_id(&fixture, "Shared Album").await;
        assert_partial_album_visibility(&fixture, &caller, album, &tracks).await;

        let stored_labels = stored_album_labels(&fixture, album).await;
        assert!(stored_labels.contains(&"Hidden Sibling Label".to_owned()));
        assert!(stored_labels.contains(&"Trashed Sibling Label".to_owned()));

        submit(&fixture, "album", album).await;
        let document = document(&fixture, "album", album);
        let searchable = std::iter::once(document.title.as_str())
            .chain(std::iter::once(document.body.as_str()))
            .chain(
                document
                    .facets
                    .iter()
                    .flat_map(|facet| facet.values.iter().map(String::as_str)),
            )
            .collect::<Vec<_>>()
            .join(" ");
        for private_label in ["Hidden Sibling Label", "Trashed Sibling Label"] {
            assert!(
                !searchable.contains(private_label),
                "album search document exposes {private_label}: {searchable}"
            );
        }
    }
}

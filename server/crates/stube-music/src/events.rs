//! Client-visible library events (music design D13): every change to a track, album,
//! artist or playlist publishes one event in the transaction that made it, carrying ids
//! and never titles or counts.
//!
//! A recipient needs `view` on the subject, so data a reader could not see must not leak
//! through an event: a stored count includes entries the recipient cannot view, and a
//! title may name a child that is hidden from them.

use stube_sdk::db::sqlx;
use stube_sdk::events::{EventType, NewEvent};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Contributions, GlobalId, ModuleCtx};
use uuid::Uuid;

/// The event a new track publishes.
pub const TRACK_CREATED: &str = "dev.stube.music.track.created";
/// The event a changed track publishes.
pub const TRACK_UPDATED: &str = "dev.stube.music.track.updated";
/// The event a track publishes when its file goes to the trash. Not `deleted`, which the core
/// takes as final: Search would refuse the restored track.
pub const TRACK_TRASHED: &str = "dev.stube.music.track.trashed";
/// The event a deleted track publishes.
pub const TRACK_DELETED: &str = "dev.stube.music.track.deleted";
/// The event a new album publishes.
pub const ALBUM_CREATED: &str = "dev.stube.music.album.created";
/// The event a changed album publishes.
pub const ALBUM_UPDATED: &str = "dev.stube.music.album.updated";
/// The event a removed album publishes.
pub const ALBUM_DELETED: &str = "dev.stube.music.album.deleted";
/// The event a new artist publishes.
pub const ARTIST_CREATED: &str = "dev.stube.music.artist.created";
/// The event a changed artist publishes.
pub const ARTIST_UPDATED: &str = "dev.stube.music.artist.updated";
/// The event a removed artist publishes.
pub const ARTIST_DELETED: &str = "dev.stube.music.artist.deleted";
/// The event a new playlist publishes.
pub const PLAYLIST_CREATED: &str = "dev.stube.music.playlist.created";
/// The event a changed playlist publishes.
pub const PLAYLIST_UPDATED: &str = "dev.stube.music.playlist.updated";
/// The event a deleted playlist publishes.
pub const PLAYLIST_DELETED: &str = "dev.stube.music.playlist.deleted";

/// Adds the library event types, each visible to a client that can `view` its
/// subject (music design D13).
pub fn contribute(contributions: &mut Contributions) {
    for type_ in event_types() {
        contributions.add(EventType::new(type_).client_visible("view"));
    }
}

/// Every event type Music publishes.
#[must_use]
pub fn event_types() -> Vec<&'static str> {
    vec![
        TRACK_CREATED,
        TRACK_UPDATED,
        TRACK_TRASHED,
        TRACK_DELETED,
        ALBUM_CREATED,
        ALBUM_UPDATED,
        ALBUM_DELETED,
        ARTIST_CREATED,
        ARTIST_UPDATED,
        ARTIST_DELETED,
        PLAYLIST_CREATED,
        PLAYLIST_UPDATED,
        PLAYLIST_DELETED,
    ]
}

/// The subject of an event about `type_` with `id`.
///
/// # Errors
///
/// The error code of an id the global ID grammar rejects.
pub(crate) fn subject(type_: &str, id: Uuid) -> Result<GlobalId, ErrorCode> {
    GlobalId::from_parts(crate::MODULE_ID, type_, id).map_err(|error| {
        tracing::warn!(%error, %id, %type_, "Music event subject is invalid");
        error_code("event-invalid")
    })
}

/// The data of a track event: its album, its artists and its source file, never its
/// title or a count.
#[must_use]
pub(crate) fn track_data(
    album: Option<&GlobalId>,
    artists: &[GlobalId],
    file: &GlobalId,
) -> String {
    serde_json::json!({"album": album, "artists": artists, "file": file}).to_string()
}

/// The data of an album event: its album artists, never a title or its track count.
#[must_use]
pub(crate) fn album_data(artists: &[GlobalId]) -> String {
    serde_json::json!({"artists": artists}).to_string()
}

/// The data of an artist event, never a title.
#[must_use]
pub(crate) fn artist_data() -> String {
    "{}".to_owned()
}

/// The data of a playlist event: its owner, never an entry count.
///
/// Playlists have no service before collection management lands, so only the tests
/// publish one today.
#[cfg(test)]
#[must_use]
pub(crate) fn playlist_data(owner: &GlobalId) -> String {
    serde_json::json!({"owner": owner}).to_string()
}

/// Publishes `type_` about `subject` at `subject_version` in the changing transaction.
///
/// The publish joins the caller's transaction, so a rolled-back change publishes nothing.
///
/// # Errors
///
/// The error code of a missing Events service or a failed publish.
pub(crate) async fn publish(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    type_: &str,
    subject: GlobalId,
    data: String,
    subject_version: i64,
) -> Result<(), ErrorCode> {
    ctx.events()
        .map_err(|error| {
            tracing::warn!(?error, %type_, "Music Events service unavailable");
            error_code("events-unavailable")
        })?
        .publish(
            tx,
            NewEvent::new(type_, subject, data).subject_version(subject_version),
        )
        .await
        .map_err(|error| {
            tracing::warn!(?error, %type_, "Music event publish failed");
            error_code("event-publish-failed")
        })?;
    Ok(())
}

/// The album and artists of a track, read before it changes.
pub(crate) async fn track_relations(
    tx: &mut HouseholdTx,
    track_id: Uuid,
) -> Result<(Option<GlobalId>, Vec<GlobalId>), ErrorCode> {
    let album: Option<Uuid> = sqlx::query_scalar(
        "SELECT album_id FROM m_music.tracks \
         WHERE household_id=core.current_household() AND id=$1",
    )
    .bind(track_id)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, %track_id, "Music track relations lookup failed");
        error_code("database-unavailable")
    })?;
    let artists = sqlx::query_scalar::<_, Uuid>(
        "SELECT artist_id FROM m_music.track_artists \
         WHERE household_id=core.current_household() AND track_id=$1 AND role='artist' ORDER BY position",
    )
    .bind(track_id)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, %track_id, "Music track artist lookup failed");
        error_code("database-unavailable")
    })?;
    let album = album.map(|id| subject("album", id)).transpose()?;
    let artists = artists
        .into_iter()
        .map(|id| subject("artist", id))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((album, artists))
}

/// Publishes a track event for `track_id` at its current relations.
///
/// # Errors
///
/// The error code of a failed lookup or publish.
pub(crate) async fn publish_track(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    type_: &str,
    track_id: Uuid,
    revision: i64,
) -> Result<(), ErrorCode> {
    let (subject, data) = track_event_data(tx, track_id).await?;
    publish(ctx, tx, type_, subject, data, revision).await?;
    search_resubmit(ctx, tx, "track", track_id, type_, revision).await
}

/// The subject and the title-free data of a track event, read while the row exists.
///
/// # Errors
///
/// The error code of a failed lookup or an invalid global ID.
pub(crate) async fn track_event_data(
    tx: &mut HouseholdTx,
    track_id: Uuid,
) -> Result<(GlobalId, String), ErrorCode> {
    let file = sqlx::query_scalar::<_, Uuid>(
        "SELECT file_id FROM m_music.tracks \
         WHERE household_id=core.current_household() AND id=$1",
    )
    .bind(track_id)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, %track_id, "Music track source lookup failed");
        error_code("database-unavailable")
    })?;
    let file = GlobalId::from_parts("files", "file", file).map_err(|error| {
        tracing::warn!(%error, %track_id, "Music track source ID is invalid");
        error_code("event-invalid")
    })?;
    let (album, artists) = track_relations(tx, track_id).await?;
    Ok((
        subject("track", track_id)?,
        track_data(album.as_ref(), &artists, &file),
    ))
}

/// Publishes an album event for `album_id` at its current album artists.
///
/// # Errors
///
/// The error code of a failed lookup or publish.
pub(crate) async fn publish_album(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    type_: &str,
    album_id: Uuid,
    revision: i64,
) -> Result<(), ErrorCode> {
    let artists = sqlx::query_scalar::<_, Uuid>(
        "SELECT artist_id FROM m_music.album_artists \
         WHERE household_id=core.current_household() AND album_id=$1 ORDER BY position",
    )
    .bind(album_id)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, %album_id, "Music album artist lookup failed");
        error_code("database-unavailable")
    })?;
    let artists = artists
        .into_iter()
        .map(|id| subject("artist", id))
        .collect::<Result<Vec<_>, _>>()?;
    publish(
        ctx,
        tx,
        type_,
        subject("album", album_id)?,
        album_data(&artists),
        revision,
    )
    .await?;
    search_resubmit(ctx, tx, "album", album_id, type_, revision).await
}

/// Publishes an artist event for `artist_id`.
///
/// # Errors
///
/// The error code of a failed lookup or publish.
pub(crate) async fn publish_artist(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    type_: &str,
    artist_id: Uuid,
    revision: i64,
) -> Result<(), ErrorCode> {
    publish(
        ctx,
        tx,
        type_,
        subject("artist", artist_id)?,
        artist_data(),
        revision,
    )
    .await?;
    search_resubmit(ctx, tx, "artist", artist_id, type_, revision).await
}

/// Submits (or, for a deletion or the trash, removes) the search document of the changed object.
async fn search_resubmit(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    type_name: &str,
    id: Uuid,
    type_: &str,
    revision: i64,
) -> Result<(), ErrorCode> {
    if type_.ends_with(".deleted") || type_ == TRACK_TRASHED {
        crate::search::remove(ctx, tx, type_name, id, revision).await
    } else {
        crate::search::submit(ctx, tx, type_name, id).await
    }
}

pub(crate) fn error_code(slug: &'static str) -> ErrorCode {
    ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use stube_db::testing::TestDb;
    use stube_sdk::db::sqlx;
    use stube_sdk::scope::TxScope;
    use uuid::Uuid;

    use crate::assemble::{self, AlbumRefreshPayload};
    use crate::music_test_common as common;

    struct Fixture {
        db: TestDb,
        household: stube_sdk::HouseholdId,
        world: common::World,
    }

    async fn fixture() -> Fixture {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Music events").await;
        let files = common::Files::default();
        let world = common::world(db.db(), &files);
        Fixture {
            db,
            household,
            world,
        }
    }

    async fn track(fixture: &Fixture, title: &str, album: &str, artist: &str) -> Uuid {
        let id = Uuid::now_v7();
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
            "year": "1969",
            "release_date": "1969",
            "original_date": null,
            "genres": ["Rock"]
        });
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id, id, file_id, file_version, space_id, folder_id, size, mime, \
              folder_path, file_name, state, title, sort_title, title_key, tag_metadata) \
             VALUES (core.current_household(), $1, $2, 1, $3, $4, 1024, 'audio/flac', \
                     'Abbey Road', 'track.flac', 'indexed', $5, $5, $5, $6)",
        )
        .bind(id)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .bind(title)
        .bind(metadata)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn refresh(fixture: &Fixture) {
        assemble::run(
            &fixture.world.music,
            &TxScope::for_job(fixture.household, "music.album-refresh"),
            AlbumRefreshPayload::default(),
        )
        .await;
    }

    fn of_type(fixture: &Fixture, type_: &str) -> Vec<stube_sdk::events::NewEvent> {
        fixture
            .world
            .events
            .published()
            .into_iter()
            .filter(|event| event.type_ == type_)
            .collect()
    }

    #[tokio::test]
    async fn album_created_has_no_title_in_data() {
        let fixture = fixture().await;
        track(&fixture, "Come Together", "Abbey Road", "The Beatles").await;

        refresh(&fixture).await;

        let published = of_type(&fixture, super::ALBUM_CREATED);
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].subject.type_name(), "album");
        let data = serde_json::from_str::<serde_json::Value>(&published[0].data).unwrap();
        assert_eq!(
            data.as_object()
                .map(|object| object.keys().map(String::as_str).collect::<Vec<_>>()),
            Some(vec!["artists"]),
            "album data carries album artists only: {data}"
        );
        let raw = published[0].data.as_str();
        assert!(!raw.contains("Abbey Road"), "{raw}");
        assert!(!raw.contains("Come Together"), "{raw}");
    }

    #[tokio::test]
    async fn album_event_has_no_track_count() {
        let fixture = fixture().await;
        track(&fixture, "Come Together", "Abbey Road", "The Beatles").await;

        refresh(&fixture).await;

        let data = serde_json::from_str::<serde_json::Value>(
            &of_type(&fixture, super::ALBUM_CREATED)[0].data,
        )
        .unwrap();
        assert!(data.get("track_count").is_none(), "{data}");
        assert!(data.get("duration_ms").is_none(), "{data}");
    }

    #[tokio::test]
    async fn events_commit_with_change_only() {
        let fixture = fixture().await;
        let track_id = track(&fixture, "Come Together", "Abbey Road", "The Beatles").await;
        refresh(&fixture).await;
        let after_first = fixture.world.events.published().len();

        refresh(&fixture).await;
        assert_eq!(
            fixture.world.events.published().len(),
            after_first,
            "an unchanged refresh publishes nothing"
        );

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "UPDATE m_music.tracks SET tag_metadata = jsonb_set(tag_metadata, '{year}', '\"1970\"') \
             WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(track_id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        refresh(&fixture).await;

        let updated = of_type(&fixture, super::ALBUM_UPDATED);
        assert_eq!(updated.len(), 1, "a changed album publishes one update");
        assert_eq!(updated[0].subject_version, Some(1));
    }

    #[tokio::test]
    async fn playlist_event_has_no_entry_count() {
        let fixture = fixture().await;
        let playlist = Uuid::now_v7();
        let owner = stube_sdk::GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.playlists (household_id, id, owner_account_id, name, entry_count) \
             VALUES (core.current_household(), $1, $2, 'Road trip', 42)",
        )
        .bind(playlist)
        .bind(owner.uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        super::publish(
            &fixture.world.music,
            &mut tx,
            super::PLAYLIST_UPDATED,
            super::subject("playlist", playlist).unwrap(),
            super::playlist_data(&owner),
            1,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let published = of_type(&fixture, super::PLAYLIST_UPDATED);
        let data = serde_json::from_str::<serde_json::Value>(&published[0].data).unwrap();
        assert_eq!(
            data.as_object()
                .map(|object| object.keys().map(String::as_str).collect::<Vec<_>>()),
            Some(vec!["owner"])
        );
        assert!(data.get("entry_count").is_none(), "{data}");
        assert_eq!(data["owner"], owner.to_string());
    }
}

//! The Music object resolvers (music task 4.2, design D7 and D15): the summary of a
//! track, album, artist and playlist, and the trashed rows they leave out.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::sync::atomic::{AtomicUsize, Ordering};

pub mod common;

use common::{begin, begin_as, engine, member, migrated};
use stube_music::resolve::{Kind, summaries};
use stube_sdk::authz::{
    Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
};
use stube_sdk::principal::Role;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::{BoxFuture, GlobalId, ObjectSummary, Principal};
use uuid::Uuid;

/// A household, its transaction, and the ids of one album, artist, track and playlist.
struct Library {
    album: Uuid,
    artist: Uuid,
    track: Uuid,
    file: Uuid,
    playlist: Uuid,
}

/// Writes one album, one track credited to one artist and one playlist with that track.
async fn library(tx: &mut HouseholdTx) -> Library {
    let album = Uuid::now_v7();
    let artist = Uuid::now_v7();
    let track = Uuid::now_v7();
    let file = Uuid::now_v7();
    let playlist = Uuid::now_v7();
    let (space, folder) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query(
        "INSERT INTO m_music.artists (household_id, id, name, sort_name, name_key) \
         VALUES (core.current_household(), $1, 'Low', 'low', 'low')",
    )
    .bind(artist)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.albums (household_id, id, album_key, title, sort_title, title_key, \
         folder_path) VALUES (core.current_household(), $1, 'transmission', 'Transmission', \
         'transmission', 'transmission', 'Music')",
    )
    .bind(album)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.album_artists (household_id, album_id, position, artist_id) \
         VALUES (core.current_household(), $1, 0, $2)",
    )
    .bind(album)
    .bind(artist)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.tracks (household_id, id, file_id, file_version, space_id, \
         folder_id, size, mime, folder_path, file_name, state, title, sort_title, title_key, \
         album_id) VALUES (core.current_household(), $1, $2, 1, $3, $4, 1024, 'audio/flac', \
         'Music', 'cherub.flac', 'indexed', 'Cherub', 'cherub', 'cherub', $5)",
    )
    .bind(track)
    .bind(file)
    .bind(space)
    .bind(folder)
    .bind(album)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.track_artists (household_id, track_id, role, position, artist_id, \
         credited_name) VALUES (core.current_household(), $1, 'artist', 0, $2, 'Low')",
    )
    .bind(track)
    .bind(artist)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.playlists (household_id, id, owner_account_id, name) \
         VALUES (core.current_household(), $1, $2, 'Drive')",
    )
    .bind(playlist)
    .bind(Uuid::now_v7())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.playlist_entries (household_id, playlist_id, entry_id, position, \
         track_id) VALUES (core.current_household(), $1, $2, 0, $3)",
    )
    .bind(playlist)
    .bind(Uuid::now_v7())
    .bind(track)
    .execute(tx.conn())
    .await
    .unwrap();
    Library {
        album,
        artist,
        track,
        file,
        playlist,
    }
}

fn id(kind: &str, uuid: Uuid) -> GlobalId {
    GlobalId::from_parts(stube_music::MODULE_ID, kind, uuid).unwrap()
}

fn only(summaries: Vec<ObjectSummary>) -> ObjectSummary {
    assert_eq!(summaries.len(), 1, "{summaries:?}");
    summaries.into_iter().next().unwrap()
}

#[tokio::test]
async fn track_summary_has_artist_album_subtitle() {
    let test_db = migrated().await;
    let h = common::household(test_db.db(), "A").await;
    let scope = TxScope::for_job(h, "music.test");
    let mut tx = begin(test_db.db(), h).await;
    let library = library(&mut tx).await;

    let summary = only(
        summaries(
            &engine(),
            &mut tx,
            &scope,
            Kind::Track,
            &[id("track", library.track)],
        )
        .await
        .unwrap(),
    );

    assert_eq!(summary.title, "Cherub");
    assert_eq!(summary.subtitle.as_deref(), Some("Low · Transmission"));
    assert_eq!(summary.icon, "music");
    assert_eq!(summary.mime.as_deref(), Some("audio/flac"));
    assert_eq!(summary.r#type, "music/track");
    assert_eq!(summary.deep_link, format!("/music/track/{}", library.track));
}

#[tokio::test]
async fn album_artist_and_playlist_summaries_name_their_artists_and_counts() {
    let test_db = migrated().await;
    let h = common::household(test_db.db(), "A").await;
    let scope = TxScope::for_job(h, "music.test");
    let mut tx = begin(test_db.db(), h).await;
    let library = library(&mut tx).await;

    let album = only(
        summaries(
            &engine(),
            &mut tx,
            &scope,
            Kind::Album,
            &[id("album", library.album)],
        )
        .await
        .unwrap(),
    );
    assert_eq!(album.title, "Transmission");
    assert_eq!(album.subtitle.as_deref(), Some("Low"));
    assert_eq!(album.deep_link, format!("/music/album/{}", library.album));

    let artist = only(
        summaries(
            &engine(),
            &mut tx,
            &scope,
            Kind::Artist,
            &[id("artist", library.artist)],
        )
        .await
        .unwrap(),
    );
    // Two visible tracks in one album: an album count, not a track count.
    assert_eq!(artist.subtitle.as_deref(), Some("1 album"));
    assert_eq!(
        artist.deep_link,
        format!("/music/artist/{}", library.artist)
    );

    let playlist = only(
        summaries(
            &engine(),
            &mut tx,
            &scope,
            Kind::Playlist,
            &[id("playlist", library.playlist)],
        )
        .await
        .unwrap(),
    );
    assert_eq!(playlist.subtitle.as_deref(), Some("1 track"));
    assert_eq!(
        playlist.deep_link,
        format!("/music/playlist/{}", library.playlist)
    );
}

#[tokio::test]
async fn invisible_ids_are_not_found() {
    let test_db = migrated().await;
    let h = common::household(test_db.db(), "A").await;
    let scope = TxScope::for_job(h, "music.test");
    let mut tx = begin(test_db.db(), h).await;
    let library = library(&mut tx).await;

    // A trashed track is invisible on every path (design D7), so it resolves to nothing.
    sqlx::query("UPDATE m_music.tracks SET trashed_at = now() WHERE id = $1")
        .bind(library.track)
        .execute(tx.conn())
        .await
        .unwrap();

    assert_eq!(
        summaries(
            &engine(),
            &mut tx,
            &scope,
            Kind::Track,
            &[id("track", library.track)]
        )
        .await
        .unwrap(),
        Vec::new()
    );
    // An album whose only track is trashed is invisible too.
    assert_eq!(
        summaries(
            &engine(),
            &mut tx,
            &scope,
            Kind::Album,
            &[id("album", library.album)]
        )
        .await
        .unwrap(),
        Vec::new()
    );
    assert_eq!(
        summaries(
            &engine(),
            &mut tx,
            &scope,
            Kind::Artist,
            &[id("artist", library.artist)]
        )
        .await
        .unwrap(),
        Vec::new()
    );
    // An id of another type, and one of another module, never resolve here.
    assert_eq!(
        summaries(
            &engine(),
            &mut tx,
            &scope,
            Kind::Track,
            &[id("album", library.album)],
        )
        .await
        .unwrap(),
        Vec::new()
    );
    let other = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
    assert_eq!(
        summaries(&engine(), &mut tx, &scope, Kind::Track, &[other])
            .await
            .unwrap(),
        Vec::new()
    );
}

/// A second album of `artist` with one track, also added to `playlist`; returns the
/// track's id and the file id it names.
async fn second_album(tx: &mut HouseholdTx, artist: Uuid, playlist: Uuid) -> (Uuid, Uuid) {
    let album = Uuid::now_v7();
    let track = Uuid::now_v7();
    let file = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_music.albums (household_id, id, album_key, title, sort_title, title_key, \
         folder_path) VALUES (core.current_household(), $1, 'high', 'High', 'high', 'high', 'Music')",
    )
    .bind(album)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.tracks (household_id, id, file_id, file_version, space_id, \
         folder_id, size, mime, folder_path, file_name, state, title, sort_title, title_key, \
         album_id) VALUES (core.current_household(), $1, $2, 1, $3, $4, 1024, 'audio/flac', \
         'Music', 'high.flac', 'indexed', 'High', 'high', 'high', $5)",
    )
    .bind(track)
    .bind(file)
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(album)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.track_artists (household_id, track_id, role, position, artist_id, \
         credited_name) VALUES (core.current_household(), $1, 'artist', 0, $2, 'Low')",
    )
    .bind(track)
    .bind(artist)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.playlist_entries (household_id, playlist_id, entry_id, position, \
         track_id) VALUES (core.current_household(), $1, $2, 1, $3)",
    )
    .bind(playlist)
    .bind(Uuid::now_v7())
    .bind(track)
    .execute(tx.conn())
    .await
    .unwrap();
    (track, file)
}

/// A second track in `album`, credited to `artist` and added to `playlist`; returns the
/// track's id and the file id it names.
async fn same_album_track(
    tx: &mut HouseholdTx,
    album: Uuid,
    artist: Uuid,
    playlist: Uuid,
) -> (Uuid, Uuid) {
    let track = Uuid::now_v7();
    let file = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_music.tracks (household_id, id, file_id, file_version, space_id, \
         folder_id, size, mime, folder_path, file_name, state, title, sort_title, title_key, \
         album_id) VALUES (core.current_household(), $1, $2, 1, $3, $4, 1024, 'audio/flac', \
         'Music', 'mezzanine.flac', 'indexed', 'Mezzanine', 'mezzanine', 'mezzanine', $5)",
    )
    .bind(track)
    .bind(file)
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(album)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.track_artists (household_id, track_id, role, position, artist_id, \
         credited_name) VALUES (core.current_household(), $1, 'artist', 0, $2, 'Low')",
    )
    .bind(track)
    .bind(artist)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.playlist_entries (household_id, playlist_id, entry_id, position, \
         track_id) VALUES (core.current_household(), $1, $2, 2, $3)",
    )
    .bind(playlist)
    .bind(Uuid::now_v7())
    .bind(track)
    .execute(tx.conn())
    .await
    .unwrap();
    (track, file)
}

/// Tuples making both tracks follow their source files, with `visible` shared to `bob`
/// and `hidden` shared with `alice` only.
async fn grant_files(
    tx: &mut HouseholdTx,
    alice: &stube_sdk::Principal,
    bob: &stube_sdk::Principal,
    visible: &[(Uuid, Uuid)],
    hidden: &[(Uuid, Uuid)],
) {
    let mut tuples = Vec::new();
    for (track, file) in visible.iter().chain(hidden) {
        tuples.push((
            ObjectRef::new("music/track", *track),
            "source",
            SubjectRef::new("files/file", *file),
        ));
    }
    for (_, file) in visible {
        tuples.push((
            ObjectRef::new("files/file", *file),
            "viewer",
            SubjectRef::new("core/account", bob.account_id().unwrap().uuid()),
        ));
    }
    for (_, file) in hidden {
        tuples.push((
            ObjectRef::new("files/file", *file),
            "editor",
            SubjectRef::new("core/account", alice.account_id().unwrap().uuid()),
        ));
    }
    let add: Vec<TupleWrite> = tuples
        .into_iter()
        .map(|(object, relation, subject)| {
            TupleWrite::permanent(TupleKey::new(object, relation, subject))
        })
        .collect();
    engine().write(tx, alice, &add, &[]).await.unwrap();
}

async fn grant_folder_tracks(
    tx: &mut HouseholdTx,
    owner: &stube_sdk::Principal,
    folder_id: Uuid,
    audience: SubjectRef,
    tracks: &[(Uuid, Uuid)],
) {
    let folder = ObjectRef::new("files/folder", folder_id);
    let mut tuples = vec![
        TupleWrite::permanent(TupleKey::new(
            folder.clone(),
            "owner",
            SubjectRef::new("core/account", owner.account_id().unwrap().uuid()),
        )),
        TupleWrite::permanent(TupleKey::new(folder, "viewer", audience)),
    ];
    for (track, file) in tracks {
        tuples.push(TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/file", *file),
            "parent",
            SubjectRef::new("files/folder", folder_id),
        )));
        tuples.push(TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("music/track", *track),
            "source",
            SubjectRef::new("files/file", *file),
        )));
    }
    engine().write(tx, owner, &tuples, &[]).await.unwrap();
}

async fn summaries_as(
    db: &stube_db::Db,
    scope: &TxScope,
    kind: Kind,
    object: GlobalId,
) -> ObjectSummary {
    let mut tx = begin_as(db, scope).await;
    let summary = only(
        summaries(&engine(), &mut tx, scope, kind, &[object])
            .await
            .unwrap(),
    );
    tx.commit().await.unwrap();
    summary
}

struct CountingAuthz {
    inner: stube_authz::engine::Engine,
    check_batch_calls: AtomicUsize,
    list_objects_calls: AtomicUsize,
}

impl Authz for CountingAuthz {
    fn check<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        permission: &'a str,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        Box::pin(self.inner.check(tx, principal, permission, object))
    }

    fn check_batch<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        self.check_batch_calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(self.inner.check_batch(tx, principal, permission, objects))
    }

    fn access<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        required: &'a str,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<Access, AuthzError>> {
        Box::pin(self.inner.access(tx, principal, required, object))
    }

    fn list_objects<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        permission: &'a str,
        type_name: &'a str,
        cursor: Option<&'a str>,
        limit: u16,
    ) -> BoxFuture<'a, Result<ListedObjects, AuthzError>> {
        self.list_objects_calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(
            self.inner
                .list_objects(tx, principal, permission, type_name, cursor, limit),
        )
    }

    fn list_subjects<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        object: &'a ObjectRef,
        permission: &'a str,
    ) -> BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>> {
        Box::pin(self.inner.list_subjects(tx, object, permission))
    }

    fn write<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        actor: &'a Principal,
        add: &'a [TupleWrite],
        remove: &'a [TupleKey],
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        Box::pin(self.inner.write(tx, actor, add, remove))
    }

    fn remove_object<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        actor: &'a Principal,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        Box::pin(self.inner.remove_object(tx, actor, object))
    }

    fn acl_epoch<'a>(&'a self, tx: &'a mut HouseholdTx) -> BoxFuture<'a, Result<u64, AuthzError>> {
        Box::pin(self.inner.acl_epoch(tx))
    }
}

#[tokio::test]
async fn playlist_summary_checks_only_supplied_tracks() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = common::household(db, "A").await;
    let alice = member(db, h, "owner").await;
    let bob = member(db, h, "member").await;
    let job = TxScope::for_job(h, "music.test");
    let mut tx = begin_as(db, &job).await;
    let library = library(&mut tx).await;
    let visible_file: (Uuid,) = sqlx::query_as("SELECT file_id FROM m_music.tracks WHERE id = $1")
        .bind(library.track)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    grant_files(
        &mut tx,
        &alice,
        &bob,
        &[(library.track, visible_file.0)],
        &[],
    )
    .await;
    let empty_playlist = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_music.playlists (household_id, id, owner_account_id, name) \
         VALUES (core.current_household(), $1, $2, 'Empty')",
    )
    .bind(empty_playlist)
    .bind(bob.account_id().unwrap().uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let authz = CountingAuthz {
        inner: engine(),
        check_batch_calls: AtomicUsize::new(0),
        list_objects_calls: AtomicUsize::new(0),
    };
    let scope = TxScope::from_principal(&bob).unwrap();
    let playlist = {
        let mut tx = begin_as(db, &scope).await;
        let result = only(
            summaries(
                &authz,
                &mut tx,
                &scope,
                Kind::Playlist,
                &[id("playlist", library.playlist)],
            )
            .await
            .unwrap(),
        );
        tx.commit().await.unwrap();
        result
    };

    assert_eq!(playlist.subtitle.as_deref(), Some("1 track"));
    assert_eq!(authz.check_batch_calls.load(Ordering::SeqCst), 1);
    assert_eq!(authz.list_objects_calls.load(Ordering::SeqCst), 0);

    let empty = {
        let mut tx = begin_as(db, &scope).await;
        let result = only(
            summaries(
                &authz,
                &mut tx,
                &scope,
                Kind::Playlist,
                &[id("playlist", empty_playlist)],
            )
            .await
            .unwrap(),
        );
        tx.commit().await.unwrap();
        result
    };

    assert_eq!(empty.subtitle.as_deref(), Some("0 tracks"));
    assert_eq!(authz.check_batch_calls.load(Ordering::SeqCst), 1);
    assert_eq!(authz.list_objects_calls.load(Ordering::SeqCst), 0);
}

/// The artist's album count and the playlist's entry count are per caller (design D7):
/// a track the caller may not view is neither counted nor numbered.
#[tokio::test]
async fn counts_cover_only_tracks_the_caller_may_view() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = common::household(db, "A").await;
    let alice = member(db, h, "owner").await;
    let bob = member(db, h, "member").await;
    let job = TxScope::for_job(h, "music.test");
    let mut tx = begin_as(db, &job).await;
    let library = library(&mut tx).await;
    let hidden = second_album(&mut tx, library.artist, library.playlist).await;
    let extra = same_album_track(&mut tx, library.album, library.artist, library.playlist).await;
    let visible_file: (Uuid,) = sqlx::query_as("SELECT file_id FROM m_music.tracks WHERE id = $1")
        .bind(library.track)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    grant_files(
        &mut tx,
        &alice,
        &bob,
        &[(library.track, visible_file.0), extra],
        &[hidden],
    )
    .await;
    tx.commit().await.unwrap();

    let scope = TxScope::from_principal(&bob).unwrap();
    let mut tx = begin_as(db, &scope).await;
    let artist = only(
        summaries(
            &engine(),
            &mut tx,
            &scope,
            Kind::Artist,
            &[id("artist", library.artist)],
        )
        .await
        .unwrap(),
    );
    // Two visible tracks in one album: an album count, not a track count.
    assert_eq!(artist.subtitle.as_deref(), Some("1 album"));
    let playlist = only(
        summaries(
            &engine(),
            &mut tx,
            &scope,
            Kind::Playlist,
            &[id("playlist", library.playlist)],
        )
        .await
        .unwrap(),
    );
    assert_eq!(playlist.subtitle.as_deref(), Some("2 tracks"));
}

#[tokio::test]
async fn guest_summaries_exclude_member_only_tracks() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = common::household(db, "A").await;
    let owner = member(db, h, "owner").await;
    let member_principal = member(db, h, "member").await;
    let guest = member_principal.clone().with_membership_role(Role::Guest);
    let mut tx = begin(db, h).await;
    let library = library(&mut tx).await;
    let guest_visible = second_album(&mut tx, library.artist, library.playlist).await;
    let member_folder = Uuid::now_v7();
    let guest_folder = Uuid::now_v7();
    grant_folder_tracks(
        &mut tx,
        &owner,
        member_folder,
        SubjectRef::new("core/household", h.uuid()).with_relation("edit"),
        &[(library.track, library.file)],
    )
    .await;
    grant_folder_tracks(
        &mut tx,
        &owner,
        guest_folder,
        SubjectRef::new("core/household", h.uuid()).with_relation("view"),
        &[guest_visible],
    )
    .await;
    tx.commit().await.unwrap();

    let member_scope = TxScope::from_principal(&member_principal).unwrap();
    assert_eq!(
        summaries_as(
            db,
            &member_scope,
            Kind::Playlist,
            id("playlist", library.playlist),
        )
        .await
        .subtitle
        .as_deref(),
        Some("2 tracks")
    );

    let guest_scope = TxScope::from_principal(&guest).unwrap();
    assert_eq!(
        summaries_as(
            db,
            &guest_scope,
            Kind::Playlist,
            id("playlist", library.playlist),
        )
        .await
        .subtitle
        .as_deref(),
        Some("1 track")
    );
    assert_eq!(
        summaries_as(db, &guest_scope, Kind::Artist, id("artist", library.artist),)
            .await
            .subtitle
            .as_deref(),
        Some("1 album")
    );
}

#[tokio::test]
async fn playlist_and_artist_counts_update_after_structural_file_move() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = common::household(db, "A").await;
    let owner = member(db, h, "owner").await;
    let viewer = member(db, h, "member").await;
    let mut tx = begin(db, h).await;
    let library = library(&mut tx).await;
    let second = second_album(&mut tx, library.artist, library.playlist).await;
    let old_folder = Uuid::now_v7();
    grant_folder_tracks(
        &mut tx,
        &owner,
        old_folder,
        SubjectRef::new("core/account", viewer.account_id().unwrap().uuid()),
        &[(library.track, library.file), second],
    )
    .await;
    let new_folder = Uuid::now_v7();
    engine()
        .write(
            &mut tx,
            &owner,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/folder", new_folder),
                "owner",
                SubjectRef::new("core/account", owner.account_id().unwrap().uuid()),
            ))],
            &[],
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let scope = TxScope::from_principal(&viewer).unwrap();
    assert_eq!(
        summaries_as(db, &scope, Kind::Playlist, id("playlist", library.playlist),)
            .await
            .subtitle
            .as_deref(),
        Some("2 tracks")
    );
    assert_eq!(
        summaries_as(db, &scope, Kind::Artist, id("artist", library.artist),)
            .await
            .subtitle
            .as_deref(),
        Some("2 albums")
    );

    let mut tx = begin(db, h).await;
    let old_parent = TupleKey::new(
        ObjectRef::new("files/file", library.file),
        "parent",
        SubjectRef::new("files/folder", old_folder),
    );
    let add = [TupleWrite::permanent(TupleKey::new(
        ObjectRef::new("files/file", library.file),
        "parent",
        SubjectRef::new("files/folder", new_folder),
    ))];
    engine()
        .write(&mut tx, &owner, &add, &[old_parent])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        summaries_as(db, &scope, Kind::Playlist, id("playlist", library.playlist),)
            .await
            .subtitle
            .as_deref(),
        Some("1 track")
    );
    assert_eq!(
        summaries_as(db, &scope, Kind::Artist, id("artist", library.artist),)
            .await
            .subtitle
            .as_deref(),
        Some("1 album")
    );
}

/// A live track keeps its album resolvable even next to a trashed sibling, and a trashed
/// entry is neither counted nor numbered (design D7).
#[tokio::test]
async fn a_live_track_keeps_its_album_and_a_trashed_entry_is_not_counted() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = common::household(db, "A").await;
    let job = TxScope::for_job(h, "music.test");
    let mut tx = begin_as(db, &job).await;
    let library = library(&mut tx).await;
    same_album_track(&mut tx, library.album, library.artist, library.playlist).await;

    sqlx::query("UPDATE m_music.tracks SET trashed_at = now() WHERE id = $1")
        .bind(library.track)
        .execute(tx.conn())
        .await
        .unwrap();

    let album = only(
        summaries(
            &engine(),
            &mut tx,
            &job,
            Kind::Album,
            &[id("album", library.album)],
        )
        .await
        .unwrap(),
    );
    assert_eq!(album.title, "Transmission");

    let playlist = only(
        summaries(
            &engine(),
            &mut tx,
            &job,
            Kind::Playlist,
            &[id("playlist", library.playlist)],
        )
        .await
        .unwrap(),
    );
    assert_eq!(playlist.subtitle.as_deref(), Some("1 track"));
}

/// An artist credited only as a composer on a live track resolves with no albums: the
/// credit exists (design D7 writes a tuple per credited track) but no track lists them as
/// the album artist.
#[tokio::test]
async fn a_composer_only_artist_resolves_with_no_albums() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = common::household(db, "A").await;
    let job = TxScope::for_job(h, "music.test");
    let mut tx = begin_as(db, &job).await;
    let library = library(&mut tx).await;
    let composer = Uuid::now_v7();
    let track = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_music.artists (household_id, id, name, sort_name, name_key) \
         VALUES (core.current_household(), $1, 'Satie', 'satie', 'satie')",
    )
    .bind(composer)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.tracks (household_id, id, file_id, file_version, space_id, \
         folder_id, size, mime, folder_path, file_name, state, title, sort_title, title_key, \
         album_id) VALUES (core.current_household(), $1, $2, 1, $3, $4, 1024, 'audio/flac', \
         'Music', 'gymnopedie.flac', 'indexed', 'Gymnopedie', 'gymnopedie', 'gymnopedie', $5)",
    )
    .bind(track)
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(library.album)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_music.track_artists (household_id, track_id, role, position, artist_id, \
         credited_name) VALUES (core.current_household(), $1, 'composer', 0, $2, 'Satie')",
    )
    .bind(track)
    .bind(composer)
    .execute(tx.conn())
    .await
    .unwrap();

    let artist = only(
        summaries(
            &engine(),
            &mut tx,
            &job,
            Kind::Artist,
            &[id("artist", composer)],
        )
        .await
        .unwrap(),
    );
    assert_eq!(artist.subtitle.as_deref(), Some("0 albums"));
}

/// Files keeps `view` on a trashed file, so the core still considers an album visible
/// through a trashed track. The resolver must not: existence needs a live track the
/// caller may view, or a member would learn that a live track remains in a folder they
/// cannot see (Cursor security review of PR #374).
#[tokio::test]
async fn a_trashed_tracks_view_does_not_resolve_its_album_or_artist() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = common::household(db, "A").await;
    let alice = member(db, h, "owner").await;
    let bob = member(db, h, "member").await;
    let job = TxScope::for_job(h, "music.test");
    let mut tx = begin_as(db, &job).await;
    let library = library(&mut tx).await;
    // A second, live track of the same album that Bob cannot see.
    same_album_track(&mut tx, library.album, library.artist, library.playlist).await;
    let trashed_file: (Uuid,) = sqlx::query_as("SELECT file_id FROM m_music.tracks WHERE id = $1")
        .bind(library.track)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    sqlx::query("UPDATE m_music.tracks SET trashed_at = now() WHERE id = $1")
        .bind(library.track)
        .execute(tx.conn())
        .await
        .unwrap();

    let tuples = [
        (
            ObjectRef::new("music/track", library.track),
            "source",
            SubjectRef::new("files/file", trashed_file.0),
        ),
        (
            ObjectRef::new("music/album", library.album),
            "track",
            SubjectRef::new("music/track", library.track),
        ),
        (
            ObjectRef::new("files/file", trashed_file.0),
            "viewer",
            SubjectRef::new("core/account", bob.account_id().unwrap().uuid()),
        ),
    ];
    let add: Vec<TupleWrite> = tuples
        .into_iter()
        .map(|(object, relation, subject)| {
            TupleWrite::permanent(TupleKey::new(object, relation, subject))
        })
        .collect();
    engine().write(&mut tx, &alice, &add, &[]).await.unwrap();
    tx.commit().await.unwrap();

    let scope = TxScope::from_principal(&bob).unwrap();
    let mut tx = begin_as(db, &scope).await;
    // The core's own check still says yes: the trashed track keeps the file's view.
    assert!(
        engine()
            .check(
                &mut tx,
                &bob,
                "view",
                &ObjectRef::new("music/album", library.album)
            )
            .await
            .unwrap(),
        "the fixture no longer exercises the oracle"
    );
    assert_eq!(
        summaries(
            &engine(),
            &mut tx,
            &scope,
            Kind::Album,
            &[id("album", library.album)]
        )
        .await
        .unwrap(),
        Vec::new()
    );
    assert_eq!(
        summaries(
            &engine(),
            &mut tx,
            &scope,
            Kind::Artist,
            &[id("artist", library.artist)]
        )
        .await
        .unwrap(),
        Vec::new()
    );
}

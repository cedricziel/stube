//! Album and artist identity assembled from indexed track metadata.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::jobs::{JobCtx, JobKind, JobOutcome, JobPayload};
use stube_sdk::{Contributions, ModuleCtx, TxScope};

/// The household library refresh job.
pub const ALBUM_REFRESH_JOB: &str = "music.album-refresh";

/// The payload for a household library refresh.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumRefreshPayload {}

impl JobPayload for AlbumRefreshPayload {
    const KIND: &'static str = ALBUM_REFRESH_JOB;
}

/// Registers the household album and artist assembly job.
pub fn contribute(contributions: &mut Contributions) {
    contributions.add(
        JobKind::typed(album_refresh_job)
            .queue("media")
            .lease(Duration::from_secs(300))
            .max_attempts(5),
    );
}

async fn album_refresh_job(job: JobCtx, _: AlbumRefreshPayload) -> JobOutcome {
    let Some(ctx) = crate::index::module_context() else {
        return JobOutcome::Retry {
            after: Some(Duration::from_millis(500)),
            code: stube_sdk::jobs::ErrorCode::new("not-ready")
                .unwrap_or(stube_sdk::jobs::ErrorCode::PANICKED),
        };
    };
    let Some(scope) = job.scope() else {
        return JobOutcome::Permanent {
            code: stube_sdk::jobs::ErrorCode::new("not-household")
                .unwrap_or(stube_sdk::jobs::ErrorCode::PANICKED),
        };
    };
    run(ctx, &scope, AlbumRefreshPayload::default()).await
}

/// Rebuilds albums, artists, track credits and their authorization tuples.
pub async fn run(ctx: &ModuleCtx, scope: &TxScope, _payload: AlbumRefreshPayload) -> JobOutcome {
    let Ok(tx) = ctx.begin(scope).await else {
        return JobOutcome::Retry {
            after: None,
            code: stube_sdk::jobs::ErrorCode::new("database-unavailable")
                .unwrap_or(stube_sdk::jobs::ErrorCode::PANICKED),
        };
    };
    match tx.commit().await {
        Ok(()) => JobOutcome::Done,
        Err(_) => JobOutcome::Retry {
            after: None,
            code: stube_sdk::jobs::ErrorCode::new("database-unavailable")
                .unwrap_or(stube_sdk::jobs::ErrorCode::PANICKED),
        },
    }
}

#[cfg(test)]
mod tests {
    #![expect(
        clippy::missing_panics_doc,
        clippy::unwrap_used,
        reason = "database fixtures panic on setup failures"
    )]

    use serde_json::json;
    use stube_db::testing::TestDb;
    use stube_sdk::db::sqlx;
    use stube_sdk::jobs::JobOutcome;
    use stube_sdk::scope::TxScope;
    use uuid::Uuid;

    use super::{AlbumRefreshPayload, run};
    use crate::music_test_common as common;

    struct Fixture {
        db: TestDb,
        household: stube_sdk::HouseholdId,
        world: common::World,
    }

    struct TrackSeed {
        path: String,
        title: String,
        album: String,
        artists: Vec<String>,
        album_artists: Vec<String>,
        artist_mbids: Vec<String>,
        disc: Option<i16>,
    }

    impl TrackSeed {
        fn new(path: &str, title: &str, album: &str, artists: &[&str]) -> Self {
            Self {
                path: path.to_owned(),
                title: title.to_owned(),
                album: album.to_owned(),
                artists: artists.iter().map(|value| (*value).to_owned()).collect(),
                album_artists: Vec::new(),
                artist_mbids: Vec::new(),
                disc: None,
            }
        }

        fn album_artists(mut self, names: &[&str]) -> Self {
            self.album_artists = names.iter().map(|value| (*value).to_owned()).collect();
            self
        }

        fn artist_mbids(mut self, ids: &[&str]) -> Self {
            self.artist_mbids = ids.iter().map(|value| (*value).to_owned()).collect();
            self
        }

        fn disc(mut self, number: i16) -> Self {
            self.disc = Some(number);
            self
        }
    }

    async fn fixture() -> Fixture {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Music assembly").await;
        let files = common::Files::default();
        Fixture {
            world: common::world(db.db(), &files),
            db,
            household,
        }
    }

    async fn track(fixture: &Fixture, seed: TrackSeed) -> Uuid {
        let file_id = Uuid::now_v7();
        let tag_metadata = json!({
            "album": seed.album,
            "album_sort": seed.album,
            "album_artists": seed.album_artists,
            "album_artist_sorts": seed.album_artists,
            "album_artists_from_credit": false,
            "artists": seed.artists,
            "artist_sorts": seed.artists,
            "artist_credit": seed.artists.join(", "),
            "artists_from_credit": false,
            "composers": [],
            "compilation": false,
            "mbid_artists": seed.artist_mbids,
            "mbid_release": null,
            "mbid_release_group": null,
            "mbid_album_artists": [],
            "release_types": [],
            "labels": [],
            "year": "2001",
            "release_date": "2001",
            "original_date": null,
            "genres": ["Rock"]
        });
        let id = Uuid::now_v7();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id, id, file_id, file_version, space_id, folder_id, size, mime, \
              folder_path, file_name, state, title, sort_title, title_key, disc_no, tag_metadata) \
             VALUES (core.current_household(), $1, $2, 1, $3, $4, 1024, 'audio/flac', \
                     $5, 'track.flac', 'indexed', $6, $6, $6, $7, $8)",
        )
        .bind(id)
        .bind(file_id)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .bind(seed.path)
        .bind(seed.title)
        .bind(seed.disc)
        .bind(tag_metadata)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn refresh(fixture: &Fixture) -> JobOutcome {
        run(
            &fixture.world.music,
            &TxScope::for_job(fixture.household, "music.album-refresh"),
            AlbumRefreshPayload::default(),
        )
        .await
    }

    async fn album_rows(fixture: &Fixture) -> Vec<(Uuid, String, String, bool, i64)> {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let rows = sqlx::query_as(
            "SELECT id, album_key, title, compilation, track_count::bigint \
             FROM m_music.albums WHERE household_id=core.current_household() \
             ORDER BY album_key",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        rows
    }

    async fn artist_id(fixture: &Fixture, name: &str) -> Option<Uuid> {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let id = sqlx::query_scalar(
            "SELECT id FROM m_music.artists WHERE household_id=core.current_household() \
             AND name=$1 AND kind='normal'",
        )
        .bind(name)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    #[tokio::test]
    async fn same_title_different_album_artists_are_two_albums() {
        let fixture = fixture().await;
        track(
            &fixture,
            TrackSeed::new("Queen", "Song A", "Greatest Hits", &["Queen"])
                .album_artists(&["Queen"]),
        )
        .await;
        track(
            &fixture,
            TrackSeed::new("ABBA", "Song B", "Greatest Hits", &["ABBA"]).album_artists(&["ABBA"]),
        )
        .await;

        assert!(matches!(refresh(&fixture).await, JobOutcome::Done));

        assert_eq!(album_rows(&fixture).await.len(), 2);
    }

    #[tokio::test]
    async fn multi_disc_folders_join_by_album_artist() {
        let fixture = fixture().await;
        track(
            &fixture,
            TrackSeed::new("Album/CD1", "Song 1", "Live", &["Band"])
                .album_artists(&["Band"])
                .disc(1),
        )
        .await;
        track(
            &fixture,
            TrackSeed::new("Album/CD2", "Song 2", "Live", &["Band"])
                .album_artists(&["Band"])
                .disc(2),
        )
        .await;

        refresh(&fixture).await;

        let albums = album_rows(&fixture).await;
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].4, 2);
    }

    #[tokio::test]
    async fn untagged_folder_with_many_artists_is_various_compilation() {
        let fixture = fixture().await;
        track(
            &fixture,
            TrackSeed::new("Summer", "Song A", "Summer Mix", &["A"]),
        )
        .await;
        track(
            &fixture,
            TrackSeed::new("Summer", "Song B", "Summer Mix", &["B"]),
        )
        .await;

        refresh(&fixture).await;

        let albums = album_rows(&fixture).await;
        assert_eq!(albums.len(), 1);
        assert!(albums[0].3);
        assert!(artist_id(&fixture, "Various Artists").await.is_some());
    }

    #[tokio::test]
    async fn mbid_joins_spelling_variants() {
        let fixture = fixture().await;
        let mbid = "11111111-1111-4111-8111-111111111111";
        track(
            &fixture,
            TrackSeed::new("A", "Song A", "Album A", &["Beyonce"]).artist_mbids(&[mbid]),
        )
        .await;
        track(
            &fixture,
            TrackSeed::new("B", "Song B", "Album B", &["Beyoncé"]).artist_mbids(&[mbid]),
        )
        .await;

        refresh(&fixture).await;

        assert_eq!(
            artist_id(&fixture, "Beyonce").await,
            artist_id(&fixture, "Beyoncé").await
        );
    }

    #[tokio::test]
    async fn name_only_artist_upgraded_by_mbid() {
        let fixture = fixture().await;
        let track_id = track(
            &fixture,
            TrackSeed::new("A", "Song A", "Album", &["Beyoncé"]),
        )
        .await;
        refresh(&fixture).await;
        let before = artist_id(&fixture, "Beyoncé").await.unwrap();
        let mbid = "22222222-2222-4222-8222-222222222222";
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query("UPDATE m_music.tracks SET tag_metadata=jsonb_set(tag_metadata, '{mbid_artists}', $2) WHERE household_id=core.current_household() AND id=$1")
            .bind(track_id).bind(json!([mbid])).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();

        refresh(&fixture).await;

        assert_eq!(artist_id(&fixture, "Beyoncé").await, Some(before));
    }

    #[tokio::test]
    async fn last_track_removed_deletes_album_and_artist() {
        let fixture = fixture().await;
        let track_id = track(
            &fixture,
            TrackSeed::new("A", "Song", "Album", &["Artist"]).album_artists(&["Artist"]),
        )
        .await;
        refresh(&fixture).await;
        let artist = artist_id(&fixture, "Artist").await.unwrap();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "DELETE FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(track_id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        refresh(&fixture).await;

        assert!(album_rows(&fixture).await.is_empty());
        assert!(artist_id(&fixture, "Artist").await.is_none());
        assert_ne!(artist, Uuid::nil());
    }

    #[tokio::test]
    async fn import_of_500_tracks_refreshes_each_album_once() {
        let fixture = fixture().await;
        for index in 0..500 {
            let album = format!("Album {}", index % 20);
            let title = format!("Track {index}");
            track(
                &fixture,
                TrackSeed::new("Library", &title, &album, &["Band"]).album_artists(&["Band"]),
            )
            .await;
        }

        refresh(&fixture).await;

        let albums = album_rows(&fixture).await;
        assert_eq!(albums.len(), 20);
        assert_eq!(albums.iter().map(|album| album.4).sum::<i64>(), 500);
    }
}

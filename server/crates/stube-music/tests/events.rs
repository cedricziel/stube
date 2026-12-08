//! Music event contracts: title-free event data is committed with the library change that
//! produced it.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

mod common;

use std::sync::Arc;

use common::{begin, household};
use serde_json::Value;
use stube_db::ModuleTxSource;
use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_gateway::SealedCursors;
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics};
use stube_sdk::db::sqlx;
use stube_sdk::events::Events;
use stube_sdk::sealer::Sealer;
use stube_sdk::{Capability, GlobalId, Manifest, SharedMetrics};
use uuid::Uuid;

async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[
            stube_db::core_migrations(),
            stube_jobs::migrations(),
            stube_search::migrations(),
            MigrationSource::module(stube_music::MODULE_ID, stube_music::migrations::MIGRATIONS),
        ],
    )
    .await
    .unwrap();
    test_db
}

fn context(db: &stube_db::Db) -> stube_sdk::ModuleCtx {
    let mut event_types = EventTypes::default();
    for event_type in stube_music::events::event_types() {
        event_types.register(stube_music::MODULE_ID, event_type);
    }
    let events = Arc::new(ModuleEvents::new(
        stube_music::MODULE_ID,
        Arc::new(event_types),
    ));
    let manifest = Manifest::new(stube_music::MODULE_ID, env!("CARGO_PKG_VERSION"))
        .capabilities(&[Capability::Db, Capability::Events]);
    let (ring, _) = stube_db::sealer::KeyRing::generate(1).unwrap();
    let sealer: Arc<dyn Sealer> = Arc::new(stube_db::sealer::PgSealer::new(ring));
    let household_modules = Arc::new(HouseholdModulesStore::new(
        db.clone(),
        [ModuleAvailability {
            id: stube_music::MODULE_ID.into(),
            default_enabled: true,
            instance_enabled: true,
        }],
    ));
    ModuleCtxBuilder::new(
        &manifest,
        serde_json::Value::Null,
        ModuleMetrics::new(stube_music::MODULE_ID, Arc::new(SharedMetrics::default())),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.clone(), stube_music::MODULE_ID).unwrap(),
    ))
    .service::<dyn Events>(Capability::Events, events)
    .sealer(Arc::clone(&sealer))
    .household_modules(household_modules)
    .cursors(Arc::new(SealedCursors::new(sealer)))
    .build()
    .unwrap()
}

async fn stored_event(db: &stube_db::Db, household: stube_sdk::HouseholdId) -> Option<Value> {
    let mut tx = begin(db, household).await;
    let event = sqlx::query_scalar("SELECT envelope FROM core.events")
        .fetch_optional(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    event
}

async fn artist_exists(db: &stube_db::Db, household: stube_sdk::HouseholdId, id: Uuid) -> bool {
    let mut tx = begin(db, household).await;
    let exists = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM m_music.artists WHERE id = $1)")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    exists
}

mod events {
    mod tests {
        use super::super::*;

        #[tokio::test]
        async fn track_event_contains_only_global_ids() {
            let test_db = migrated().await;
            let db = test_db.db();
            let household = household(db, "Music track event").await;
            let ctx = context(db);
            let track = GlobalId::from_parts("music", "track", Uuid::now_v7()).unwrap();
            let album = GlobalId::from_parts("music", "album", Uuid::now_v7()).unwrap();
            let artist = GlobalId::from_parts("music", "artist", Uuid::now_v7()).unwrap();
            let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();

            let mut tx = begin(db, household).await;
            stube_music::events::publish(
                &ctx,
                &mut tx,
                stube_music::events::Change::Updated,
                stube_music::events::Subject::Track {
                    id: track,
                    revision: 4,
                    album: Some(album.clone()),
                    artists: vec![artist.clone()],
                    file: file.clone(),
                },
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();

            let event = stored_event(db, household).await.unwrap();
            assert_eq!(event["type"], "dev.stube.music.track.updated");
            assert_eq!(event["subjectversion"], 4);
            assert_eq!(
                event["data"],
                serde_json::json!({
                    "album": album.to_string(),
                    "artists": [artist.to_string()],
                    "file": file.to_string(),
                })
            );
        }

        #[tokio::test]
        async fn album_created_has_no_title_in_data() {
            let test_db = migrated().await;
            let db = test_db.db();
            let household = household(db, "Music events").await;
            let ctx = context(db);
            let album = GlobalId::from_parts("music", "album", Uuid::now_v7()).unwrap();
            let artist = GlobalId::from_parts("music", "artist", Uuid::now_v7()).unwrap();

            let mut tx = begin(db, household).await;
            stube_music::events::publish(
                &ctx,
                &mut tx,
                stube_music::events::Change::Created,
                stube_music::events::Subject::Album {
                    id: album.clone(),
                    revision: 7,
                    artists: vec![artist.clone()],
                },
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();

            let event = stored_event(db, household).await.unwrap();
            assert_eq!(event["type"], "dev.stube.music.album.created");
            assert_eq!(event["subjectversion"], 7);
            assert_eq!(
                event["data"],
                serde_json::json!({"artists": [artist.to_string()]})
            );
        }

        #[tokio::test]
        async fn events_commit_with_change_only() {
            let test_db = migrated().await;
            let db = test_db.db();
            let household = household(db, "Music event commit").await;
            let ctx = context(db);
            let artist = GlobalId::from_parts("music", "artist", Uuid::now_v7()).unwrap();

            let mut tx = begin(db, household).await;
            sqlx::query(
                "INSERT INTO m_music.artists \
           (household_id, id, revision, name, sort_name, name_key) \
         VALUES (core.current_household(), $1, 3, 'A', 'A', 'a')",
            )
            .bind(artist.uuid())
            .execute(tx.conn())
            .await
            .unwrap();
            stube_music::events::publish(
                &ctx,
                &mut tx,
                stube_music::events::Change::Created,
                stube_music::events::Subject::Artist {
                    id: artist.clone(),
                    revision: 3,
                },
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();

            let event = stored_event(db, household).await.unwrap();
            assert!(artist_exists(db, household, artist.uuid()).await);
            assert_eq!(event["subject"], artist.to_string());
            assert_eq!(event["subjectversion"], 3);
            assert_eq!(event["data"], serde_json::json!({}));
        }

        #[tokio::test]
        async fn playlist_event_has_no_entry_count() {
            let test_db = migrated().await;
            let db = test_db.db();
            let household = household(db, "Music playlist event").await;
            let ctx = context(db);
            let playlist = GlobalId::from_parts("music", "playlist", Uuid::now_v7()).unwrap();
            let owner = GlobalId::from_parts("core", "account", Uuid::now_v7()).unwrap();

            let mut tx = begin(db, household).await;
            stube_music::events::publish(
                &ctx,
                &mut tx,
                stube_music::events::Change::Created,
                stube_music::events::Subject::Playlist {
                    id: playlist,
                    revision: 1,
                    owner: owner.clone(),
                },
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();

            let event = stored_event(db, household).await.unwrap();
            assert_eq!(
                event["data"],
                serde_json::json!({"owner": owner.to_string()})
            );
        }

        #[tokio::test]
        async fn album_event_has_no_track_count() {
            let test_db = migrated().await;
            let db = test_db.db();
            let household = household(db, "Music album event").await;
            let ctx = context(db);
            let album = GlobalId::from_parts("music", "album", Uuid::now_v7()).unwrap();

            let mut tx = begin(db, household).await;
            stube_music::events::publish(
                &ctx,
                &mut tx,
                stube_music::events::Change::Updated,
                stube_music::events::Subject::Album {
                    id: album,
                    revision: 2,
                    artists: Vec::new(),
                },
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();

            let event = stored_event(db, household).await.unwrap();
            assert_eq!(event["data"], serde_json::json!({"artists": []}));
        }

        #[tokio::test]
        async fn rolled_back_library_change_does_not_leave_an_event() {
            let test_db = migrated().await;
            let db = test_db.db();
            let household = household(db, "Music event rollback").await;
            let ctx = context(db);
            let artist = GlobalId::from_parts("music", "artist", Uuid::now_v7()).unwrap();

            let mut tx = begin(db, household).await;
            sqlx::query(
                "INSERT INTO m_music.artists \
               (household_id, id, revision, name, sort_name, name_key) \
             VALUES (core.current_household(), $1, 1, 'A', 'A', 'a')",
            )
            .bind(artist.uuid())
            .execute(tx.conn())
            .await
            .unwrap();
            stube_music::events::publish(
                &ctx,
                &mut tx,
                stube_music::events::Change::Created,
                stube_music::events::Subject::Artist {
                    id: artist.clone(),
                    revision: 1,
                },
            )
            .await
            .unwrap();
            tx.rollback().await.unwrap();

            assert!(stored_event(db, household).await.is_none());
            assert!(!artist_exists(db, household, artist.uuid()).await);
        }
    }
}

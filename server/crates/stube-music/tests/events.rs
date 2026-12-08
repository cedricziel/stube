//! Music event contracts (music task 10.1): title-free event data is committed with the
//! library change that produced it.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

mod common;

use std::sync::Arc;

use common::{begin, household, migrated};
use serde_json::Value;
use stube_db::ModuleTxSource;
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics};
use stube_sdk::db::sqlx;
use stube_sdk::events::Events;
use stube_sdk::{Capability, GlobalId, Module, SharedMetrics};
use uuid::Uuid;

fn context(db: &stube_db::Db) -> stube_sdk::ModuleCtx {
    let mut event_types = EventTypes::default();
    for event_type in stube_music::events::event_types() {
        event_types.register(stube_music::MODULE_ID, event_type);
    }
    let events = Arc::new(ModuleEvents::new(
        stube_music::MODULE_ID,
        Arc::new(event_types),
    ));
    let manifest = stube_music::Music.manifest();
    ModuleCtxBuilder::new(
        &manifest,
        serde_json::Value::Null,
        ModuleMetrics::new(stube_music::MODULE_ID, Arc::new(SharedMetrics::default())),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.clone(), stube_music::MODULE_ID).unwrap(),
    ))
    .service::<dyn Events>(Capability::Events, events)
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

#[tokio::test]
async fn album_created_has_no_title_in_data() {
    let test_db = migrated().await;
    let db = test_db.db();
    let household = household(db, "Music events").await;
    let ctx = context(db);
    let album = GlobalId::from_parts("music", "album", Uuid::now_v7()).unwrap();
    let artist = GlobalId::from_parts("music", "artist", Uuid::now_v7()).unwrap();

    let mut tx = begin(db, household).await;
    stube_music::events::publish_album_created(&ctx, &mut tx, album, 7, &[artist])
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
    assert!(event["data"].get("title").is_none());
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
    stube_music::events::publish_artist_created(&ctx, &mut tx, artist, 3)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let event = stored_event(db, household).await.unwrap();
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
    stube_music::events::publish_playlist_created(&ctx, &mut tx, playlist, 1, owner)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let event = stored_event(db, household).await.unwrap();
    assert_eq!(
        event["data"],
        serde_json::json!({"owner": owner.to_string()})
    );
    assert!(event["data"].get("entry_count").is_none());
}

#[tokio::test]
async fn album_event_has_no_track_count() {
    let test_db = migrated().await;
    let db = test_db.db();
    let household = household(db, "Music album event").await;
    let ctx = context(db);
    let album = GlobalId::from_parts("music", "album", Uuid::now_v7()).unwrap();

    let mut tx = begin(db, household).await;
    stube_music::events::publish_album_updated(&ctx, &mut tx, album, 2, &[])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let event = stored_event(db, household).await.unwrap();
    assert_eq!(event["data"], serde_json::json!({"artists": []}));
    assert!(event["data"].get("track_count").is_none());
}

#[tokio::test]
async fn rolled_back_library_change_does_not_leave_an_event() {
    let test_db = migrated().await;
    let db = test_db.db();
    let household = household(db, "Music event rollback").await;
    let ctx = context(db);
    let artist = GlobalId::from_parts("music", "artist", Uuid::now_v7()).unwrap();

    let mut tx = begin(db, household).await;
    stube_music::events::publish_artist_created(&ctx, &mut tx, artist, 1)
        .await
        .unwrap();
    tx.rollback().await.unwrap();

    assert!(stored_event(db, household).await.is_none());
}

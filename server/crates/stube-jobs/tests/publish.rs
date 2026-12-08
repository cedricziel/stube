//! Publishing (task 11.2): an event is written in the producer's transaction, only for a
//! type the publishing module declared, and its notification arrives only on commit.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;
use std::time::Duration;

use common::Fixture;
use sqlx::postgres::PgListener;
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_sdk::GlobalId;
use stube_sdk::events::{EventError, EventType, Events, NewEvent};
use uuid::Uuid;

fn types() -> Arc<EventTypes> {
    let mut types = EventTypes::default();
    types.register("files", EventType::new("dev.stube.files.file.created"));
    types.register("photos", EventType::new("dev.stube.photos.asset.created"));
    Arc::new(types)
}

fn file() -> GlobalId {
    format!("stube:files:file:{}", Uuid::now_v7())
        .parse()
        .unwrap()
}

fn created() -> NewEvent {
    NewEvent::new(
        "dev.stube.files.file.created",
        file(),
        r#"{"name":"a.txt"}"#,
    )
}

async fn event_count(fx: &Fixture) -> i64 {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let n = sqlx::query_scalar("SELECT count(*) FROM core.events")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    n
}

#[tokio::test]
async fn collection_of_type_and_id_is_accepted() {
    // D11 names a collection `<module>/<type>:<uuid>`; the colon and the UUID are part of
    // the name, so the validator must not judge it as one id segment.
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let events = ModuleEvents::new("files", types());
    let collection = format!("files/folder:{}", Uuid::now_v7());

    let mut tx = fx.tx("files", a).await;
    let ev = created().collection(collection.clone(), "state");
    let id = events.publish(&mut tx, ev).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = fx.db().instance_tx().await.unwrap();
    let stored: Option<String> =
        sqlx::query_scalar("SELECT collection FROM core.events WHERE id = $1")
            .bind(id.uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(stored.as_deref(), Some(collection.as_str()));
}

#[tokio::test]
async fn rolled_back_publish_leaves_no_event() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let events = ModuleEvents::new("files", types());

    let mut tx = fx.tx("files", a).await;
    events.publish(&mut tx, created()).await.unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(event_count(&fx).await, 0);

    let mut tx = fx.tx("files", a).await;
    let ev = created()
        .subject_version(7)
        .collection("files/files", "s:7");
    let subject = ev.subject.to_string();
    let id = events.publish(&mut tx, ev).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = fx.db().instance_tx().await.unwrap();
    let (household, module, subject_col, collection, coll_state, envelope): (
        Uuid,
        String,
        String,
        Option<String>,
        Option<String>,
        serde_json::Value,
    ) = sqlx::query_as(
        "SELECT household_id, module, subject, collection, coll_state, envelope \
         FROM core.events WHERE id = $1",
    )
    .bind(id.uuid())
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(household, a.uuid());
    assert_eq!(module, "files");
    assert_eq!(subject_col, subject);
    assert_eq!(collection.as_deref(), Some("files/files"));
    assert_eq!(coll_state.as_deref(), Some("s:7"));
    assert_eq!(envelope["id"], id.uuid().to_string());
    assert_eq!(
        envelope["source"],
        format!("/households/{}/files", a.uuid())
    );
    assert_eq!(envelope["subjectversion"], 7);
    assert_eq!(envelope["data"]["name"], "a.txt");
}

#[tokio::test]
async fn publish_rejects_foreign_module_type() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let photos = ModuleEvents::new("photos", types());

    let mut tx = fx.tx("photos", a).await;
    let error = photos.publish(&mut tx, created()).await.unwrap_err();
    tx.commit().await.unwrap();

    assert!(matches!(error, EventError::Invalid(_)), "{error:?}");
    assert_eq!(event_count(&fx).await, 0);
}

#[tokio::test]
async fn publish_rejects_undeclared_type() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let files = ModuleEvents::new("files", types());

    let mut tx = fx.tx("files", a).await;
    let undeclared = NewEvent::new("dev.stube.files.file.renamed", file(), "{}");
    let error = files.publish(&mut tx, undeclared).await.unwrap_err();
    let not_object = NewEvent::new("dev.stube.files.file.created", file(), "[1]");
    let data_error = files.publish(&mut tx, not_object).await.unwrap_err();
    let bad_collection = created().collection("files/", "s:1");
    let collection_error = files.publish(&mut tx, bad_collection).await.unwrap_err();
    tx.commit().await.unwrap();

    assert!(matches!(error, EventError::Invalid(_)), "{error:?}");
    assert!(
        matches!(data_error, EventError::Invalid(_)),
        "{data_error:?}"
    );
    assert!(
        matches!(collection_error, EventError::Invalid(_)),
        "{collection_error:?}"
    );
    assert_eq!(event_count(&fx).await, 0);
}

#[tokio::test]
async fn notify_arrives_only_after_commit() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let files = ModuleEvents::new("files", types());
    let mut listener = PgListener::connect_with(fx.db().pool()).await.unwrap();
    listener.listen("core_events").await.unwrap();

    let mut tx = fx.tx("files", a).await;
    files.publish(&mut tx, created()).await.unwrap();
    let early = tokio::time::timeout(Duration::from_millis(300), listener.recv()).await;
    assert!(early.is_err(), "notified before commit");

    tx.commit().await.unwrap();
    let notification = tokio::time::timeout(Duration::from_secs(1), listener.recv())
        .await
        .expect("no notification within 1 s of commit")
        .unwrap();
    assert_eq!(notification.channel(), "core_events");
}

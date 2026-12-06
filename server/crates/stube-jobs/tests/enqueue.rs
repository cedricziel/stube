//! Enqueue in the caller's transaction (tasks 3.1, 3.2).

pub mod common;

use common::Fixture;
use stube_sdk::jobs::{EnqueueRequest, JobError, Jobs};

fn thumbnail() -> EnqueueRequest {
    EnqueueRequest::new("files.thumbnail", r#"{"file":"a"}"#)
}

#[tokio::test]
async fn enqueue_is_visible_only_after_commit() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let mut tx = fx.tx("files", a).await;

    let id = fx
        .jobs("files")
        .enqueue(&mut tx, thumbnail())
        .await
        .unwrap();

    assert_eq!(fx.jobs_in_db().await, []);
    tx.commit().await.unwrap();
    assert_eq!(fx.jobs_in_db().await, [(id.uuid(), "scheduled".to_owned())]);

    let mut tx = fx.db().instance_tx().await.unwrap();
    let (household, queue, kind, module, payload): (
        Option<uuid::Uuid>,
        String,
        String,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT household_id, queue, kind, module, payload::text FROM core.jobs WHERE id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(household, Some(a.uuid()));
    assert_eq!(
        (queue.as_str(), kind.as_str(), module.as_str()),
        ("default", "files.thumbnail", "files")
    );
    assert_eq!(payload, r#"{"file": "a"}"#);
}

#[tokio::test]
async fn enqueue_rolled_back_leaves_no_job() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let mut tx = fx.tx("files", a).await;

    fx.jobs("files")
        .enqueue(&mut tx, thumbnail())
        .await
        .unwrap();
    tx.rollback().await.unwrap();

    assert_eq!(fx.jobs_in_db().await, []);
}

#[tokio::test]
async fn enqueue_unknown_kind_fails() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let mut tx = fx.tx("files", a).await;
    let jobs = fx.jobs("files");

    let unknown = jobs
        .enqueue(&mut tx, EnqueueRequest::new("files.nope", "{}"))
        .await;
    assert_eq!(unknown, Err(JobError::UnknownKind("files.nope".into())));

    // Another module's kind is refused too, and so is a payload that is not JSON.
    let foreign = fx.jobs("photos").enqueue(&mut tx, thumbnail()).await;
    assert_eq!(
        foreign,
        Err(JobError::ForeignKind("files.thumbnail".into()))
    );
    let bad = jobs
        .enqueue(&mut tx, EnqueueRequest::new("files.thumbnail", "{"))
        .await;
    assert!(matches!(
        bad,
        Err(JobError::Invalid {
            field: "payload",
            ..
        })
    ));
    let zero = jobs.enqueue(&mut tx, thumbnail().max_attempts(0)).await;
    assert!(matches!(
        zero,
        Err(JobError::Invalid {
            field: "max_attempts",
            ..
        })
    ));

    tx.commit().await.unwrap();
    assert_eq!(fx.jobs_in_db().await, []);
}

#[tokio::test]
async fn enqueue_for_disabled_module_fails_module_disabled() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    let mut tx = fx.tx("files", a).await;
    sqlx::query(
        "INSERT INTO core.household_modules (household_id, module_id, enabled) \
         VALUES ($1, 'files', false)",
    )
    .bind(a)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut tx = fx.tx("files", a).await;
    let disabled = fx.jobs("files").enqueue(&mut tx, thumbnail()).await;
    assert_eq!(disabled, Err(JobError::ModuleDisabled));
    tx.commit().await.unwrap();

    // Household B made no choice, so the module's default (on) applies.
    let mut tx = fx.tx("files", b).await;
    fx.jobs("files")
        .enqueue(&mut tx, thumbnail())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(fx.jobs_in_db().await.len(), 1);
}

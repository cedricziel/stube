//! Enqueue in the caller's transaction (tasks 3.1, 3.2).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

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
    let nul = jobs
        .enqueue(
            &mut tx,
            EnqueueRequest::new("files.thumbnail", r#"{"name":"a\u0000b"}"#),
        )
        .await;
    assert!(
        matches!(
            nul,
            Err(JobError::Invalid {
                field: "payload",
                ..
            })
        ),
        "{nul:?}"
    );
    tx.rollback().await.unwrap();
    let mut tx = fx.tx("files", a).await;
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

    // Instance jobs are core-only: a module kind cannot become one.
    let mut tx = fx.db().instance_tx().await.unwrap();
    let instance = stube_jobs::enqueue_instance(&mut tx, &fx.registry, thumbnail()).await;
    assert_eq!(
        instance,
        Err(JobError::ForeignKind("files.thumbnail".into()))
    );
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

async fn set_state(fx: &Fixture, id: stube_sdk::jobs::JobId, state: &str) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET state = $2::core.job_state WHERE id = $1")
        .bind(id)
        .bind(state)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn enqueue_key(fx: &Fixture, household: stube_sdk::HouseholdId) -> stube_sdk::jobs::JobId {
    let mut tx = fx.tx("files", household).await;
    let id = fx
        .jobs("files")
        .enqueue(&mut tx, thumbnail().dedup_key("photo:123"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

#[tokio::test]
async fn duplicate_dedup_key_returns_existing_id_while_pending() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;

    let first = enqueue_key(&fx, a).await;
    assert_eq!(enqueue_key(&fx, a).await, first, "while scheduled");
    set_state(&fx, first, "pending").await;
    assert_eq!(enqueue_key(&fx, a).await, first, "while pending");

    // Keys are per household: B's job with the same key is its own.
    assert_ne!(enqueue_key(&fx, b).await, first);
    assert_eq!(fx.jobs_in_db().await.len(), 2);
}

#[tokio::test]
async fn running_job_does_not_block_reenqueue() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let first = enqueue_key(&fx, a).await;
    set_state(&fx, first, "running").await;

    let second = enqueue_key(&fx, a).await;

    assert_ne!(second, first);
    assert_eq!(enqueue_key(&fx, a).await, second);
    assert_eq!(fx.jobs_in_db().await.len(), 2);
}

#[tokio::test]
async fn dedup_key_reusable_after_success() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let first = enqueue_key(&fx, a).await;
    set_state(&fx, first, "succeeded").await;

    let second = enqueue_key(&fx, a).await;

    assert_ne!(second, first);
    assert_eq!(fx.jobs_in_db().await.len(), 2);
}

/// Starts an enqueue of the shared key and waits until it ended or waits for `holder`.
async fn enqueue_behind(
    fx: &Fixture,
    household: stube_sdk::HouseholdId,
    holder: &mut stube_db::InstanceTx,
) -> tokio::task::JoinHandle<stube_sdk::jobs::JobId> {
    let mut tx = fx.tx("files", household).await;
    let jobs = fx.jobs("files");
    let task = tokio::spawn(async move {
        let id = jobs
            .enqueue(&mut tx, thumbnail().dedup_key("photo:123"))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id
    });
    wait_for_waiter(holder, || task.is_finished()).await;
    task
}

/// Waits until some session waits for `holder` or `ended` is true.
async fn wait_for_waiter(holder: &mut stube_db::InstanceTx, ended: impl Fn() -> bool) {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_locks \
                 WHERE NOT granted AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
            )
            .fetch_one(holder.conn())
            .await
            .unwrap();
            if waiting || ended() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn an_enqueue_that_waited_for_a_claim_a_cancel_or_a_finish_adds_a_new_job() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    for end in ["running", "cancelled", "succeeded"] {
        let first = enqueue_key(&fx, a).await;
        fx.promote().await;
        let mut holder = fx.db().instance_tx().await.unwrap();
        if end == "running" {
            let claimed = stube_jobs::queue::claim(&mut holder, "default", &fx.registry, 1)
                .await
                .unwrap();
            assert_eq!(claimed[0].id, first);
        } else {
            sqlx::query("UPDATE core.jobs SET state = $2::core.job_state WHERE id = $1")
                .bind(first)
                .bind(end)
                .execute(holder.conn())
                .await
                .unwrap();
        }

        let waiting = enqueue_behind(&fx, a, &mut holder).await;
        assert!(!waiting.is_finished(), "waits for the row, before {end}");
        holder.commit().await.unwrap();

        let second = waiting.await.unwrap();
        assert_ne!(second, first, "{end}");
        assert_eq!(fx.job(first).await.0, end);
        assert_eq!(fx.job(second).await.0, "scheduled", "{end}");
        set_state(&fx, second, "succeeded").await;
    }
}

async fn parent(fx: &Fixture, id: stube_sdk::jobs::JobId) -> Option<uuid::Uuid> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let parent = sqlx::query_scalar("SELECT automation_parent FROM core.jobs WHERE id = $1")
        .bind(id.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    parent
}

async fn enqueue_marked(
    fx: &Fixture,
    household: stube_sdk::HouseholdId,
    parent: uuid::Uuid,
) -> stube_sdk::jobs::JobId {
    let mut tx = fx.tx("files", household).await;
    stube_jobs::automation::set_parent(&mut tx, Some(parent));
    let id = fx
        .jobs("files")
        .enqueue(&mut tx, thumbnail().dedup_key("photo:123"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

#[tokio::test]
async fn mixed_lineage_never_deduplicates() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let (p, q) = (uuid::Uuid::now_v7(), uuid::Uuid::now_v7());

    let marked = enqueue_marked(&fx, a, p).await;
    assert_eq!(parent(&fx, marked).await, Some(p));
    let ordinary = enqueue_key(&fx, a).await;
    assert_ne!(ordinary, marked, "marked first deduplicated ordinary work");
    assert_eq!(parent(&fx, ordinary).await, None);
    assert_eq!(enqueue_key(&fx, a).await, ordinary, "same parent dedups");
    assert_eq!(
        enqueue_marked(&fx, a, p).await,
        marked,
        "same marked parent dedups"
    );

    // Ordinary first, then marked: both coexist and only equal lineages deduplicate.
    let b = fx.household("B").await;
    let plain = enqueue_key(&fx, b).await;
    let marked_p = enqueue_marked(&fx, b, p).await;
    assert_ne!(marked_p, plain);
    assert_eq!(parent(&fx, marked_p).await, Some(p));
    assert_eq!(enqueue_key(&fx, b).await, plain, "ordinary joined marked");
    assert_eq!(
        enqueue_marked(&fx, b, p).await,
        marked_p,
        "same parent duplicated"
    );
    let marked_q = enqueue_marked(&fx, b, q).await;
    assert_ne!(marked_q, marked_p);
    assert_eq!(parent(&fx, marked_q).await, Some(q));
    assert_eq!(fx.jobs_in_db().await.len(), 5);
}

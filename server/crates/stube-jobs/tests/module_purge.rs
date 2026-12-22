//! A purged module's jobs, schedules and lanes are removed (task 15.2).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::Arc;

use common::{Done, Fixture};
use stube_jobs::KindRegistry;
use stube_jobs::module_purge::{remove_module_jobs, subscriber};
use stube_jobs::queue::Claimed;
use stube_jobs::runner::finish_to;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventId};
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobError, JobKind, JobOutcome, Jobs, ScheduleRequest,
};
use stube_sdk::{CORE_ID, GlobalId, HouseholdId};
use time::OffsetDateTime;
use uuid::Uuid;

/// A fixture with two households and a kind of `photos`, `files` and the core.
async fn fixture() -> (Fixture, HouseholdId, HouseholdId) {
    let mut registry = KindRegistry::default();
    for (module, kind) in [
        ("photos", "photos.embed"),
        ("files", "files.thumbnail"),
        (CORE_ID, "core.module-purge"),
    ] {
        registry.register(module, JobKind::new(kind, Arc::new(Done)));
    }
    let fx = Fixture::from_registry(8, registry).await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    (fx, a, b)
}

/// One pending job of `module` and, for a module, one schedule.
async fn add(fx: &Fixture, module: &'static str, kind: &str, household: HouseholdId) -> Uuid {
    let jobs = fx.jobs(module);
    let mut tx = fx.tx(module, household).await;
    let id = jobs
        .enqueue(&mut tx, EnqueueRequest::new(kind, "{}"))
        .await
        .unwrap();
    if module != CORE_ID {
        let name = format!("{module}.nightly");
        jobs.upsert_schedule(&mut tx, ScheduleRequest::new(name, kind, "{}", "0 0 1 1 *"))
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    id.uuid()
}

/// A lane of `subscriber` in `household` at position 1 with work up to 20.
async fn add_lane(fx: &Fixture, subscriber: &str, household: HouseholdId) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.event_subscriptions (subscriber, scanned, last_seen_at) \
         VALUES ($1, 20, now()) ON CONFLICT DO NOTHING",
    )
    .bind(subscriber)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.event_lanes (subscriber, household_id, position, target) \
         VALUES ($1, $2, 1, 20)",
    )
    .bind(subscriber)
    .bind(household)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Lanes as `(subscriber, of A, position)`.
async fn lanes(fx: &Fixture, a: HouseholdId) -> Vec<(String, bool, i64)> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let lanes = sqlx::query_as(
        "SELECT subscriber, household_id = $1, position FROM core.event_lanes ORDER BY 1, 2",
    )
    .bind(a)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    lanes
}

/// The schedules as `(module, of A)`.
async fn schedules(fx: &Fixture, a: HouseholdId) -> Vec<(String, bool)> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let schedules =
        sqlx::query_as("SELECT module, household_id = $1 FROM core.job_schedules ORDER BY 1, 2")
            .bind(a)
            .fetch_all(tx.conn())
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    schedules
}

/// The ids of every job, in order.
async fn jobs(fx: &Fixture) -> Vec<Uuid> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let ids = sqlx::query_scalar("SELECT id FROM core.jobs ORDER BY id")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    ids
}

/// One call of the purge for `household`'s `module`.
async fn remove(fx: &Fixture, household: HouseholdId, module: &str) -> Vec<String> {
    let mut tx = fx.tx(CORE_ID, household).await;
    let running = remove_module_jobs(&mut tx, module).await.unwrap();
    tx.commit().await.unwrap();
    running
}

async fn set_state(fx: &Fixture, job: Uuid, state: &str) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.jobs SET state = $2::core.job_state, claim_token = id, \
         lease_expires_at = now() + interval '1 hour' WHERE id = $1",
    )
    .bind(job)
    .bind(state)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Records that `household`'s data of `module` was purged now, at position 10.
async fn purged(fx: &Fixture, household: HouseholdId, module: &str) -> EventEnvelope {
    let id = EventId::new();
    let subject = GlobalId::from_parts(CORE_ID, "household", household.uuid()).unwrap();
    let mut tx = fx.tx(CORE_ID, household).await;
    sqlx::query(
        "INSERT INTO core.events (id, household_id, position, type, module, subject, envelope) \
         VALUES ($1, $2, 10, 'dev.stube.core.module.purged', 'core', $3, '{}')",
    )
    .bind(id.uuid())
    .bind(household)
    .bind(subject.to_string())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    EventEnvelope::new(
        id,
        household,
        CORE_ID,
        "dev.stube.core.module.purged",
        subject,
        serde_json::json!({ "module": module }),
        OffsetDateTime::now_utc(),
    )
}

async fn deliver(fx: &Fixture, event: &EventEnvelope) {
    let tx = fx.db().instance_tx().await.unwrap();
    let mut delivery = DeliveryTx::instance(tx.into_transaction());
    subscriber()
        .handler
        .handle(&mut delivery, event)
        .await
        .unwrap();
    delivery.into_instance().unwrap().commit().await.unwrap();
}

#[tokio::test]
async fn module_purged_deletes_only_that_modules_jobs() {
    let (fx, a, b) = fixture().await;
    add(&fx, "photos", "photos.embed", a).await;
    let finished = add(&fx, "photos", "photos.embed", a).await;
    set_state(&fx, finished, "succeeded").await;
    let files = add(&fx, "files", "files.thumbnail", a).await;
    let core = add(&fx, CORE_ID, "core.module-purge", a).await;
    let other = add(&fx, "photos", "photos.embed", b).await;

    let running = remove(&fx, a, "photos").await;

    assert_eq!(running, Vec::<String>::new());
    let mut left = vec![files, core, other];
    left.sort();
    assert_eq!(jobs(&fx).await, left);
    assert_eq!(
        schedules(&fx, a).await,
        [("files".to_owned(), true), ("photos".to_owned(), false)]
    );
}

#[tokio::test]
async fn module_purge_asks_running_jobs_to_stop_and_keeps_them() {
    let (fx, a, _) = fixture().await;
    let running = add(&fx, "photos", "photos.embed", a).await;
    set_state(&fx, running, "running").await;
    add(&fx, "photos", "photos.embed", a).await;

    assert_eq!(remove(&fx, a, "photos").await, ["photos.embed"]);

    assert_eq!(jobs(&fx).await, [running]);
    let mut tx = fx.db().instance_tx().await.unwrap();
    let asked: bool = sqlx::query_scalar("SELECT cancel_requested FROM core.jobs WHERE id = $1")
        .bind(running)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert!(asked);
    // Its handler stopped.
    set_state(&fx, running, "cancelled").await;
    assert_eq!(remove(&fx, a, "photos").await, Vec::<String>::new());
    assert_eq!(jobs(&fx).await, Vec::<Uuid>::new());
}

#[tokio::test]
async fn a_dedup_key_used_before_a_purge_starts_a_new_job_after_it() {
    let (fx, a, _) = fixture().await;
    let photos = fx.jobs("photos");
    let scan = || EnqueueRequest::new("photos.embed", "{}").dedup_key("scan");
    let mut tx = fx.tx("photos", a).await;
    let old = photos.enqueue(&mut tx, scan()).await.unwrap();
    tx.commit().await.unwrap();

    fx.set_module(a, "photos", false).await;
    remove(&fx, a, "photos").await;
    let mut tx = fx.tx("photos", a).await;
    let refused = photos.enqueue(&mut tx, scan()).await;
    tx.rollback().await.unwrap();
    assert!(matches!(refused, Err(JobError::ModuleDisabled)));
    fx.set_module(a, "photos", true).await;
    let mut tx = fx.tx("photos", a).await;
    let new = photos.enqueue(&mut tx, scan()).await.unwrap();
    tx.commit().await.unwrap();

    assert_ne!(new, old);
    assert_eq!(jobs(&fx).await, [new.uuid()]);
}

#[tokio::test]
async fn module_purged_moves_only_that_modules_lanes() {
    let (fx, a, b) = fixture().await;
    add_lane(&fx, "photos.files", a).await;
    add_lane(&fx, "files.tags", a).await;
    add_lane(&fx, "photos.files", b).await;
    let event = purged(&fx, a, "photos").await;

    deliver(&fx, &event).await;

    // Position 9: everything before the purge event is skipped, and it is not.
    assert_eq!(
        lanes(&fx, a).await,
        [
            ("files.tags".to_owned(), true, 1),
            ("photos.files".to_owned(), false, 1),
            ("photos.files".to_owned(), true, 9),
        ]
    );
}

/// One running job of `photos` with `dedup_key`, as a worker claimed it.
async fn claimed(fx: &Fixture, household: HouseholdId, dedup_key: &str) -> Claimed {
    let mut tx = fx.tx("photos", household).await;
    fx.jobs("photos")
        .enqueue(
            &mut tx,
            EnqueueRequest::new("photos.embed", "{}").dedup_key(dedup_key),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    fx.promote().await;
    fx.claim("default", 1).await.remove(0)
}

/// Waits until a statement waits for a lock, for up to 30 s.
async fn blocked(fx: &Fixture) {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let mut tx = fx.db().instance_tx().await.unwrap();
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock')",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.rollback().await.unwrap();
            if waiting {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

fn retry() -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new("exif-unreadable").unwrap(),
    }
}

/// Ends a running job with `outcome` in a transaction that commits only after the
/// removal waits for it.
async fn removal_while_ending(outcome: JobOutcome) -> (Vec<String>, Vec<Uuid>) {
    let (fx, a, _) = fixture().await;
    let job = claimed(&fx, a, "scan").await;
    let mut ending = fx.db().instance_tx().await.unwrap();
    finish_to(ending.conn(), &job, &outcome).await.unwrap();

    let commit = async {
        blocked(&fx).await;
        ending.commit().await.unwrap();
    };
    let (running, ()) = tokio::join!(remove(&fx, a, "photos"), commit);

    (running, jobs(&fx).await)
}

#[tokio::test]
async fn a_job_that_succeeds_while_the_purge_waits_leaves_no_row() {
    let left = removal_while_ending(JobOutcome::Done).await;

    assert_eq!(left, (Vec::new(), Vec::new()));
}

#[tokio::test]
async fn a_job_retried_while_the_purge_waits_leaves_no_row() {
    let left = removal_while_ending(retry()).await;

    assert_eq!(left, (Vec::new(), Vec::new()));
}

#[tokio::test]
async fn a_job_returned_to_pending_while_the_purge_waits_leaves_no_row() {
    let (fx, a, _) = fixture().await;
    let job = claimed(&fx, a, "scan").await;
    // As a worker that shuts down returns it.
    let mut ending = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.jobs SET state = 'pending', claim_token = NULL, lease_expires_at = NULL \
         WHERE claim_token = $1",
    )
    .bind(job.claim_token)
    .execute(ending.conn())
    .await
    .unwrap();

    let commit = async {
        blocked(&fx).await;
        ending.commit().await.unwrap();
    };
    let (running, ()) = tokio::join!(remove(&fx, a, "photos"), commit);

    assert_eq!(running, Vec::<String>::new());
    assert_eq!(jobs(&fx).await, Vec::<Uuid>::new());
}

#[tokio::test]
async fn a_retry_that_supersedes_an_older_job_does_not_deadlock_with_a_purge() {
    let (fx, a, _) = fixture().await;
    let older = claimed(&fx, a, "scan").await;
    let newer = claimed(&fx, a, "scan").await;
    // The finisher holds its own row first, then updates the older one with its key.
    let mut ending = fx.db().instance_tx().await.unwrap();
    sqlx::query("SELECT 1 FROM core.jobs WHERE id = $1 FOR UPDATE")
        .bind(newer.id.uuid())
        .execute(ending.conn())
        .await
        .unwrap();

    let commit = async {
        blocked(&fx).await;
        finish_to(ending.conn(), &newer, &retry()).await.unwrap();
        ending.commit().await.unwrap();
    };
    let (running, ()) = tokio::join!(remove(&fx, a, "photos"), commit);

    assert_eq!(running, ["photos.embed"]);
    assert_eq!(jobs(&fx).await, [older.id.uuid()]);
}

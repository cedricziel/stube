//! A purged module's jobs, schedules and lanes are removed (task 15.2).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{Done, Fixture};
use stube_jobs::KindRegistry;
use stube_jobs::config::JobsConfig;
use stube_jobs::module_purge::{self, KIND};
use stube_jobs::runtime::{Role, Runtime};
use stube_jobs::subscriptions::Subscriptions;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventId};
use stube_sdk::jobs::{EnqueueRequest, JobKind, Jobs, ScheduleRequest};
use stube_sdk::{CORE_ID, GlobalId, HouseholdId, SharedMetrics};
use time::OffsetDateTime;
use uuid::Uuid;

/// A fixture whose jobs sit on the queue `idle`, so only the purge job ever runs.
async fn fixture() -> (Fixture, HouseholdId, HouseholdId) {
    let mut registry = KindRegistry::default();
    for (module, kind) in [
        ("photos", "photos.embed"),
        ("files", "files.thumbnail"),
        (CORE_ID, "core.module-purge"),
    ] {
        registry.register(module, JobKind::new(kind, Arc::new(Done)).queue("idle"));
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

/// The ids of every job but the cleanup's own, in order.
async fn jobs(fx: &Fixture) -> Vec<Uuid> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let ids = sqlx::query_scalar("SELECT id FROM core.jobs WHERE kind <> $1 ORDER BY id")
        .bind(KIND)
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    ids
}

/// The states of the cleanup jobs.
async fn cleanups(fx: &Fixture) -> Vec<String> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let states = sqlx::query_scalar("SELECT state::text FROM core.jobs WHERE kind = $1")
        .bind(KIND)
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    states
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
    let db = fx.db().clone();
    let (_, subscriber) = module_purge::parts(move || Some(db.clone()));
    let tx = fx.db().instance_tx().await.unwrap();
    let mut delivery = DeliveryTx::instance(tx.into_transaction());
    subscriber
        .handler
        .handle(&mut delivery, event)
        .await
        .unwrap();
    delivery.into_instance().unwrap().commit().await.unwrap();
}

/// Runs the queue `default`, where the cleanup job is.
fn worker(fx: &Fixture) -> Runtime {
    let db = fx.db().clone();
    let (kind, _) = module_purge::parts(move || Some(db.clone()));
    let mut kinds = KindRegistry::default();
    kinds.register(CORE_ID, kind);
    Runtime::start(
        fx.db().clone(),
        &Arc::new(kinds),
        Arc::new(Subscriptions::new()),
        &SharedMetrics::default(),
        &JobsConfig::default(),
        &Role::Worker {
            queues: vec!["default".to_owned()],
            concurrency: Some(1),
        },
    )
}

/// Waits until `done` holds, for up to 30 s.
async fn until(mut done: impl AsyncFnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while !done().await {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
}

async fn run_cleanup(fx: &Fixture) {
    let runtime = worker(fx);
    until(async || cleanups(fx).await == ["succeeded"]).await;
    runtime.shutdown(Duration::from_secs(5)).await;
}

#[tokio::test]
async fn purge_delivery_enqueues_one_deduplicated_job_on_redelivery() {
    let (fx, a, _) = fixture().await;
    let job = add(&fx, "photos", "photos.embed", a).await;
    let event = purged(&fx, a, "photos").await;

    deliver(&fx, &event).await;
    deliver(&fx, &event).await;

    assert_eq!(cleanups(&fx).await.len(), 1);
    assert_eq!(jobs(&fx).await, [job], "the delivery deletes nothing");
}

#[tokio::test]
async fn module_purged_deletes_only_that_modules_jobs() {
    let (fx, a, b) = fixture().await;
    add(&fx, "photos", "photos.embed", a).await;
    let files = add(&fx, "files", "files.thumbnail", a).await;
    let core = add(&fx, CORE_ID, "core.module-purge", a).await;
    let other = add(&fx, "photos", "photos.embed", b).await;
    add_lane(&fx, "photos.files", a).await;
    add_lane(&fx, "files.tags", a).await;
    add_lane(&fx, "photos.files", b).await;
    let event = purged(&fx, a, "photos").await;

    deliver(&fx, &event).await;
    run_cleanup(&fx).await;

    let mut left = vec![files, core, other];
    left.sort();
    assert_eq!(jobs(&fx).await, left);
    assert_eq!(
        schedules(&fx, a).await,
        [("files".to_owned(), true), ("photos".to_owned(), false)]
    );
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

#[tokio::test]
async fn module_purge_keeps_jobs_and_schedules_made_after_the_purge() {
    let (fx, a, _) = fixture().await;
    add(&fx, "photos", "photos.embed", a).await;
    let event = purged(&fx, a, "photos").await;
    // The owner turns the module on again before the cleanup runs; the upsert renews the
    // schedule.
    let after = add(&fx, "photos", "photos.embed", a).await;

    deliver(&fx, &event).await;
    run_cleanup(&fx).await;

    assert_eq!(jobs(&fx).await, [after]);
    assert_eq!(schedules(&fx, a).await, [("photos".to_owned(), true)]);
}

#[tokio::test]
async fn module_purge_cancels_running_jobs_before_deleting_them() {
    let (fx, a, _) = fixture().await;
    let running = add(&fx, "photos", "photos.embed", a).await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.jobs SET state = 'running', claim_token = id, \
         lease_expires_at = now() + interval '1 hour' WHERE id = $1",
    )
    .bind(running)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let event = purged(&fx, a, "photos").await;
    deliver(&fx, &event).await;
    let runtime = worker(&fx);

    // The cleanup waits for the running job, which is asked to stop.
    until(async || {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let asked: bool =
            sqlx::query_scalar("SELECT cancel_requested FROM core.jobs WHERE id = $1")
                .bind(running)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        tx.rollback().await.unwrap();
        asked
    })
    .await;
    assert_eq!(jobs(&fx).await, [running]);
    assert_ne!(cleanups(&fx).await, ["succeeded"]);
    // Its handler stopped.
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET state = 'cancelled', finished_at = now() WHERE id = $1")
        .bind(running)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    until(async || cleanups(&fx).await == ["succeeded"]).await;
    runtime.shutdown(Duration::from_secs(5)).await;
    assert_eq!(jobs(&fx).await, Vec::<Uuid>::new());
}

//! Recurring jobs (group 6).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use stube_jobs::schedule::upsert_declared;
use stube_sdk::HouseholdId;
use stube_sdk::jobs::{JobError, Jobs, RecurringJob, ScheduleRequest};
use stube_sdk::scope::HouseholdTx;
use time::OffsetDateTime;
use uuid::Uuid;

type Row = (Uuid, Option<Uuid>, String, String, bool, OffsetDateTime);

async fn schedules(fx: &Fixture) -> Vec<Row> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows = sqlx::query_as(
        "SELECT id, household_id, name, cron, per_household, next_run_at \
         FROM core.job_schedules ORDER BY name",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

#[tokio::test]
async fn module_declared_schedule_upserted_once_across_restarts() {
    let fx = Fixture::new().await;
    let nightly = RecurringJob::new("files.nightly", "files.thumbnail", "0 3 * * *")
        .timezone("Europe/Berlin")
        .per_household();

    // Three starts of the server.
    for _ in 0..3 {
        upsert_declared(fx.db(), &fx.registry, [("files", &nightly)])
            .await
            .unwrap();
    }

    let rows = schedules(&fx).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    let (id, household, name, cron, per_household, next) = rows[0].clone();
    assert_eq!(
        (household, name.as_str(), cron.as_str(), per_household),
        (None, "files.nightly", "0 3 * * *", true)
    );
    assert!(next > OffsetDateTime::now_utc());

    // A changed cron line keeps the row and replans it.
    let hourly = RecurringJob::new("files.nightly", "files.thumbnail", "0 * * * *").per_household();
    upsert_declared(fx.db(), &fx.registry, [("files", &hourly)])
        .await
        .unwrap();
    let rows = schedules(&fx).await;
    assert_eq!((rows[0].0, rows[0].3.as_str()), (id, "0 * * * *"));

    // A schedule no module declares any more is removed.
    upsert_declared(fx.db(), &fx.registry, []).await.unwrap();
    assert_eq!(schedules(&fx).await, []);

    // A bad declaration fails startup.
    let bad = RecurringJob::new("files.bad", "files.thumbnail", "61 * * * *").per_household();
    assert!(
        upsert_declared(fx.db(), &fx.registry, [("files", &bad)])
            .await
            .is_err()
    );
    let bad_tz = RecurringJob::new("files.bad", "files.thumbnail", "0 * * * *")
        .timezone("Mars/Olympus")
        .per_household();
    assert!(
        upsert_declared(fx.db(), &fx.registry, [("files", &bad_tz)])
            .await
            .is_err()
    );
}

#[tokio::test]
async fn household_schedule_upsert_and_delete() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let jobs = fx.jobs("files");
    let req = ScheduleRequest::new("files.rescan", "files.thumbnail", "{}", "*/5 * * * *");

    let mut tx = fx.tx("files", a).await;
    let id = jobs.upsert_schedule(&mut tx, req.clone()).await.unwrap();
    assert_eq!(jobs.upsert_schedule(&mut tx, req).await.unwrap(), id);
    tx.commit().await.unwrap();
    assert_eq!(schedules(&fx).await[0].1, Some(a.uuid()));

    let mut tx = fx.tx("files", a).await;
    assert_eq!(
        fx.jobs("photos")
            .delete_schedule(&mut tx, "files.rescan")
            .await,
        Err(JobError::NotFound)
    );
    jobs.delete_schedule(&mut tx, "files.rescan").await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(schedules(&fx).await, []);
}

async fn make_due(fx: &Fixture, ago: &str) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE core.job_schedules SET next_run_at = now() - interval '{ago}'"
    )))
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn job_households(fx: &Fixture) -> Vec<Option<Uuid>> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows = sqlx::query_scalar("SELECT household_id FROM core.jobs ORDER BY household_id")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    rows
}

#[tokio::test]
async fn occurrence_enqueued_once_with_three_processes() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let mut tx = fx.tx("files", a).await;
    fx.jobs("files")
        .upsert_schedule(
            &mut tx,
            ScheduleRequest::new("files.rescan", "files.thumbnail", "{}", "*/5 * * * *"),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    make_due(&fx, "1 minute").await;

    let processes: Vec<_> = (0..3)
        .map(|_| {
            let db = fx.db().clone();
            let registry = std::sync::Arc::clone(&fx.registry);
            tokio::spawn(async move { stube_jobs::schedule::run_due(&db, &registry).await })
        })
        .collect();
    let mut enqueued = 0;
    for process in processes {
        enqueued += process.await.unwrap().unwrap().jobs;
    }

    assert_eq!(enqueued, 1);
    assert_eq!(job_households(&fx).await, [Some(a.uuid())]);
}

#[tokio::test]
async fn missed_occurrences_coalesce_into_one_run() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let mut tx = fx.tx("files", a).await;
    fx.jobs("files")
        .upsert_schedule(
            &mut tx,
            ScheduleRequest::new("files.hourly", "files.thumbnail", "{}", "0 * * * *"),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // The server was down for three occurrences.
    make_due(&fx, "3 hours 5 minutes").await;

    assert_eq!(
        stube_jobs::schedule::run_due(fx.db(), &fx.registry)
            .await
            .unwrap()
            .jobs,
        1
    );
    assert_eq!(
        stube_jobs::schedule::run_due(fx.db(), &fx.registry)
            .await
            .unwrap()
            .jobs,
        0
    );
    let next = schedules(&fx).await[0].5;
    let now = OffsetDateTime::now_utc();
    assert!(
        next > now && next <= now + time::Duration::hours(1),
        "{next}"
    );
    assert_eq!((next.minute(), next.second()), (0, 0));
}

#[test]
fn berlin_0300_schedule_fires_at_local_time_across_dst() {
    use time::macros::datetime;
    let spec = stube_jobs::schedule::Spec::parse("0 3 * * *", "Europe/Berlin").unwrap();
    for (after, next) in [
        // CET (UTC+1) before the spring change on 2026-03-29, CEST (UTC+2) after it.
        (
            datetime!(2026-03-27 12:00 UTC),
            datetime!(2026-03-28 02:00 UTC),
        ),
        (
            datetime!(2026-03-28 12:00 UTC),
            datetime!(2026-03-29 01:00 UTC),
        ),
        // CEST before the autumn change on 2026-10-25, CET after it.
        (
            datetime!(2026-10-23 12:00 UTC),
            datetime!(2026-10-24 01:00 UTC),
        ),
        (
            datetime!(2026-10-24 12:00 UTC),
            datetime!(2026-10-25 02:00 UTC),
        ),
    ] {
        assert_eq!(spec.next_after(after), Some(next), "after {after}");
    }
}

#[tokio::test]
async fn per_household_schedule_skips_disabled_households() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    let c = fx.household("C").await;
    let deleted = fx.household("D").await;
    fx.set_module(b, "files", false).await;
    stube_db::households::Households::new(fx.db().clone())
        .soft_delete(deleted)
        .await
        .unwrap();
    let nightly =
        RecurringJob::new("files.nightly", "files.thumbnail", "0 3 * * *").per_household();
    upsert_declared(fx.db(), &fx.registry, [("files", &nightly)])
        .await
        .unwrap();
    make_due(&fx, "1 minute").await;

    stube_jobs::schedule::run_due(fx.db(), &fx.registry)
        .await
        .unwrap();

    let mut expected = vec![Some(a.uuid()), Some(c.uuid())];
    expected.sort();
    assert_eq!(job_households(&fx).await, expected);
    let mut tx = fx.db().instance_tx().await.unwrap();
    let linked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.jobs j JOIN core.job_schedules s ON s.id = j.schedule_id",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(linked, 2, "jobs carry their schedule's id");
}

#[tokio::test]
async fn deleted_households_own_schedule_stops() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let mut tx = fx.tx("files", a).await;
    fx.jobs("files")
        .upsert_schedule(
            &mut tx,
            ScheduleRequest::new("files.rescan", "files.thumbnail", "{}", "*/5 * * * *"),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    stube_db::households::Households::new(fx.db().clone())
        .soft_delete(a)
        .await
        .unwrap();
    make_due(&fx, "1 minute").await;

    let due = stube_jobs::schedule::run_due(fx.db(), &fx.registry)
        .await
        .unwrap();

    assert_eq!((due.schedules, due.jobs), (0, 0));
    assert_eq!(job_households(&fx).await, []);
}

#[tokio::test]
async fn upsert_schedule_for_disabled_module_fails_module_disabled() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    fx.set_module(a, "files", false).await;

    let mut tx = fx.tx("files", a).await;
    let result = fx
        .jobs("files")
        .upsert_schedule(
            &mut tx,
            ScheduleRequest::new("files.rescan", "files.thumbnail", "{}", "*/5 * * * *"),
        )
        .await;
    tx.commit().await.unwrap();

    assert_eq!(result, Err(JobError::ModuleDisabled));
    assert_eq!(schedules(&fx).await, []);
}

#[tokio::test]
async fn schedule_payload_jsonb_refuses_is_invalid() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;

    let mut tx = fx.tx("files", a).await;
    let result = fx
        .jobs("files")
        .upsert_schedule(
            &mut tx,
            ScheduleRequest::new(
                "files.rescan",
                "files.thumbnail",
                r#"{"a":"\u0000"}"#,
                "*/5 * * * *",
            ),
        )
        .await;

    assert!(
        matches!(
            result,
            Err(JobError::Invalid {
                field: "payload",
                ..
            })
        ),
        "{result:?}"
    );
}

#[tokio::test]
async fn household_schedule_of_unregistered_kind_is_disabled() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    for household in [a, b] {
        let mut tx = fx.tx("files", household).await;
        fx.jobs("files")
            .upsert_schedule(
                &mut tx,
                ScheduleRequest::new("files.rescan", "files.thumbnail", "{}", "*/5 * * * *"),
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    make_due(&fx, "1 minute").await;
    // The files module is gone from the build.
    let without_files = stube_jobs::KindRegistry::default();

    let due = stube_jobs::schedule::run_due(fx.db(), &without_files)
        .await
        .unwrap();

    assert_eq!((due.schedules, due.jobs), (2, 0));
    let mut tx = fx.db().instance_tx().await.unwrap();
    let enabled: Vec<bool> = sqlx::query_scalar("SELECT enabled FROM core.job_schedules")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(enabled, [false, false]);
}

#[tokio::test]
async fn instance_schedule_of_module_kind_must_be_per_household() {
    let fx = Fixture::new().await;
    let once = RecurringJob::new("files.nightly", "files.thumbnail", "0 3 * * *");

    let result = upsert_declared(fx.db(), &fx.registry, [("files", &once)]).await;

    assert!(result.is_err());
    assert_eq!(schedules(&fx).await, []);
}

/// What a module purge holds while it deletes: the module's lock, the module off.
async fn purging(fx: &Fixture, household: HouseholdId) -> HouseholdTx {
    fx.set_module(household, "files", false).await;
    let mut tx = fx.tx("files", household).await;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("stube/household-module/{household}/files"))
        .execute(tx.conn())
        .await
        .unwrap();
    tx
}

#[tokio::test]
async fn a_purge_does_not_hold_up_other_households_schedules() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    let nightly =
        RecurringJob::new("files.nightly", "files.thumbnail", "0 3 * * *").per_household();
    upsert_declared(fx.db(), &fx.registry, [("files", &nightly)])
        .await
        .unwrap();
    make_due(&fx, "1 minute").await;
    let _purge = purging(&fx, b).await;

    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        stube_jobs::schedule::run_due(fx.db(), &fx.registry),
    )
    .await
    .expect("the round waited for the purge")
    .unwrap();

    assert_eq!(job_households(&fx).await, [Some(a.uuid())]);
}

#[tokio::test]
async fn a_purge_can_delete_a_due_schedule_of_the_purged_module() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let mut tx = fx.tx("files", a).await;
    fx.jobs("files")
        .upsert_schedule(
            &mut tx,
            ScheduleRequest::new("files.rescan", "files.thumbnail", "{}", "*/5 * * * *"),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    make_due(&fx, "1 minute").await;
    let mut purge = purging(&fx, a).await;

    let (due, deleted) = tokio::join!(
        stube_jobs::schedule::run_due(fx.db(), &fx.registry),
        async {
            // Lets the round lock the schedule's row first.
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            let deleted = sqlx::query("DELETE FROM core.job_schedules WHERE household_id = $1")
                .bind(a)
                .execute(purge.conn())
                .await;
            purge.commit().await.unwrap();
            deleted
        }
    );

    deleted.unwrap();
    due.unwrap();
    assert_eq!(job_households(&fx).await, []);
}

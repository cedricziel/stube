//! Recurring jobs (group 6).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use stube_jobs::schedule::upsert_declared;
use stube_sdk::jobs::{JobError, Jobs, RecurringJob, ScheduleRequest};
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

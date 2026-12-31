//! Row-level security of the job tables (tasks 2.1): a household transaction sees only
//! its own jobs, never instance jobs; instance scope sees every job.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource, invariants};
use stube_sdk::HouseholdId;
use stube_sdk::scope::{TxScope, TxSource};
use uuid::Uuid;

async fn migrated(max_connections: u32) -> TestDb {
    let test_db = TestDb::with_max_connections(max_connections).await.unwrap();
    migrate(
        test_db.db(),
        &[stube_db::core_migrations(), stube_jobs::migrations()],
    )
    .await
    .unwrap();
    test_db
}

async fn household(db: &Db, name: &str) -> HouseholdId {
    Households::new(db.clone()).create(name).await.unwrap().id
}

/// Inserts a pending job in instance scope; `None` makes an instance job.
async fn job(db: &Db, household: Option<HouseholdId>) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
         VALUES ($1, $2, 'default', 'files.thumbnail', 'files', '{}', 'pending')",
    )
    .bind(id)
    .bind(household.map(|h| h.uuid()))
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn household_job_ids(db: &Db, household: HouseholdId) -> Vec<Uuid> {
    let source = ModuleTxSource::new(db.clone(), "files").unwrap();
    let mut tx = source
        .begin(&TxScope::for_job(household, "files.thumbnail"))
        .await
        .unwrap();
    let ids = sqlx::query_scalar("SELECT id FROM core.jobs ORDER BY id")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    ids
}

#[tokio::test]
async fn startup_rls_check_accepts_jobs_tables() {
    let test_db = migrated(5).await;

    invariants::check_schema(test_db.db()).await.unwrap();

    let forced: Vec<(String, bool)> = sqlx::query_as(
        "SELECT relname::text, relrowsecurity AND relforcerowsecurity FROM pg_class \
         WHERE oid IN ('core.jobs'::regclass, 'core.job_schedules'::regclass) ORDER BY 1",
    )
    .fetch_all(test_db.db().pool())
    .await
    .unwrap();
    assert_eq!(
        forced,
        [("job_schedules".into(), true), ("jobs".into(), true)]
    );
}

#[tokio::test]
async fn household_tx_sees_only_its_jobs() {
    let test_db = migrated(5).await;
    let db = test_db.db();
    let a = household(db, "A").await;
    let b = household(db, "B").await;
    let a_job = job(db, Some(a)).await;
    let b_job = job(db, Some(b)).await;

    assert_eq!(household_job_ids(db, a).await, [a_job]);
    assert_eq!(household_job_ids(db, b).await, [b_job]);

    // Enqueueing into another household is refused by the policy's check.
    let source = ModuleTxSource::new(db.clone(), "files").unwrap();
    let mut tx = source.begin(&TxScope::for_job(a, "files.x")).await.unwrap();
    let foreign = sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
         VALUES ($1, $2, 'default', 'files.x', 'files', '{}', 'pending')",
    )
    .bind(Uuid::now_v7())
    .bind(b.uuid())
    .execute(tx.conn())
    .await;
    assert!(foreign.is_err(), "inserted a job into another household");
}

#[tokio::test]
async fn household_tx_never_sees_instance_jobs() {
    let test_db = migrated(5).await;
    let db = test_db.db();
    let a = household(db, "A").await;
    job(db, None).await;

    assert_eq!(household_job_ids(db, a).await, Vec::<Uuid>::new());

    let source = ModuleTxSource::new(db.clone(), "files").unwrap();
    let mut tx = source.begin(&TxScope::for_job(a, "files.x")).await.unwrap();
    let instance = sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
         VALUES ($1, NULL, 'default', 'files.x', 'files', '{}', 'pending')",
    )
    .bind(Uuid::now_v7())
    .execute(tx.conn())
    .await;
    assert!(instance.is_err(), "a household created an instance job");
}

#[tokio::test]
async fn instance_tx_sees_jobs_of_all_households() {
    let test_db = migrated(5).await;
    let db = test_db.db();
    let a = household(db, "A").await;
    let b = household(db, "B").await;
    let mut expected = vec![
        job(db, Some(a)).await,
        job(db, Some(b)).await,
        job(db, None).await,
    ];
    expected.sort();

    let mut tx = db.instance_tx().await.unwrap();
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM core.jobs ORDER BY id")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(ids, expected);
}

#[tokio::test]
async fn instance_tx_after_household_tx_on_same_connection_claims_without_error() {
    // One connection: the household transaction's settings were transaction-local, so
    // the instance claim runs on a connection where `stube.household_id` is now ''.
    let test_db = migrated(1).await;
    let db = test_db.db();
    let a = household(db, "A").await;
    let a_job = job(db, Some(a)).await;
    let instance_job = job(db, None).await;
    assert_eq!(household_job_ids(db, a).await, [a_job]);

    let mut tx = db.instance_tx().await.unwrap();
    let mut claimed: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE core.jobs SET state = 'running', attempt = attempt + 1, \
                claim_token = gen_random_uuid(), \
                lease_expires_at = now() + make_interval(secs => 60), updated_at = now() \
         WHERE id IN (SELECT id FROM core.jobs WHERE state = 'pending' AND queue = 'default' \
                      ORDER BY vstart, priority DESC, id LIMIT 2 FOR UPDATE SKIP LOCKED) \
         RETURNING id",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    claimed.sort();
    let mut expected = vec![a_job, instance_job];
    expected.sort();
    assert_eq!(claimed, expected);
}

macro_rules! m {
    ($version:literal, $name:literal) => {
        stube_sdk::Migration {
            version: $version,
            name: $name,
            sql: include_str!(concat!("../migrations/000", $version, "_", $name, ".sql")),
        }
    };
}
const JOBS_BEFORE_AUTOMATION: [stube_sdk::Migration; 6] = [
    m!(1, "jobs"),
    m!(2, "jobs_finished"),
    m!(3, "events"),
    m!(4, "event_backfill"),
    m!(5, "event_backfill_generation"),
    m!(6, "jobs_admin_listing"),
];

#[tokio::test]
async fn automation_parent_migrates_existing_rows() {
    let test_db = TestDb::new().await.unwrap();
    let db = test_db.db();
    let old = stube_db::migrate::MigrationSource::core("jobs", &JOBS_BEFORE_AUTOMATION);
    migrate(db, &[stube_db::core_migrations(), old])
        .await
        .unwrap();
    let a = household(db, "A").await;
    let old_job = job(db, Some(a)).await;
    let old_event = Uuid::now_v7();
    let source = ModuleTxSource::new(db.clone(), "records").unwrap();
    let mut tx = source.begin(&TxScope::for_job(a, "test")).await.unwrap();
    sqlx::query(
        "INSERT INTO core.events (id, household_id, type, module, subject, envelope) \
         VALUES ($1, $2, 'dev.stube.records.record.updated', 'records', $3, '{}'::jsonb)",
    )
    .bind(old_event)
    .bind(a.uuid())
    .bind(format!("stube:tables:record:{old_event}"))
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    migrate(db, &[stube_jobs::migrations()]).await.unwrap();
    let mut tx = db.instance_tx().await.unwrap();
    let parents: (Option<Uuid>, Option<Uuid>) = sqlx::query_as(
        "SELECT j.automation_parent, e.automation_parent \
         FROM core.jobs j CROSS JOIN core.events e \
         WHERE j.id = $1 AND e.id = $2",
    )
    .bind(old_job)
    .bind(old_event)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(parents, (None, None));
}

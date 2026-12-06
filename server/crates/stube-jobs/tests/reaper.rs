//! The reaper (tasks 4.3, 4.4): expired leases take the failure path with
//! `lease-expired`, each job in its own transaction.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::Arc;

use common::{Done, Fixture};
use stube_jobs::metrics::JobMetrics;
use stube_jobs::reaper::reap;
use stube_jobs::{KindRegistry, enqueue_instance};
use stube_sdk::SharedMetrics;
use stube_sdk::jobs::{EnqueueRequest, JobId, JobKind};

async fn fixture() -> Fixture {
    let mut registry = KindRegistry::default();
    registry.register("files", JobKind::new("files.thumbnail", Arc::new(Done)));
    registry.register(
        "core",
        JobKind::new("core.prune", Arc::new(Done)).max_attempts(1),
    );
    Fixture::from_registry(5, registry).await
}

/// Claims every pending job and backdates its lease past the grace period.
async fn claim_and_expire(fx: &Fixture) {
    fx.claim("default", 100).await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.jobs SET lease_expires_at = now() - interval '10 seconds' \
         WHERE state = 'running'",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn error_code(fx: &Fixture, id: JobId) -> Option<String> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let code = sqlx::query_scalar("SELECT error_code FROM core.jobs WHERE id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    code
}

#[tokio::test]
async fn expired_lease_reschedules_with_attempt_counted_and_code_lease_expired() {
    let fx = fixture().await;
    let a = fx.household("A").await;
    let household_job = fx.pending("files", a, "files.thumbnail").await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    let instance_job = enqueue_instance(
        &mut tx,
        &fx.registry,
        EnqueueRequest::new("core.prune", "{}"),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    fx.promote().await;
    // A lease that expired within the grace period is left alone.
    fx.claim("default", 100).await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET lease_expires_at = now() - interval '2 seconds'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(reap(fx.db(), &JobMetrics::default()).await.unwrap(), 0);
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET lease_expires_at = now() - interval '10 seconds'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(reap(fx.db(), &JobMetrics::default()).await.unwrap(), 2);

    // The household job is retried later with the attempt counted; the instance job
    // had one attempt, so it is dead.
    assert_eq!(fx.job(household_job).await, ("scheduled".into(), 1, None));
    assert_eq!(
        error_code(&fx, household_job).await.as_deref(),
        Some("lease-expired")
    );
    assert_eq!(fx.job(instance_job).await.0, "dead");
    assert_eq!(
        error_code(&fx, instance_job).await.as_deref(),
        Some("lease-expired")
    );
}

/// Makes every update of job `id` fail.
async fn break_updates_of(fx: &Fixture, id: JobId) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "CREATE FUNCTION core.test_refuse() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN RAISE EXCEPTION 'refused'; END $$",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE TRIGGER test_refuse BEFORE UPDATE ON core.jobs FOR EACH ROW \
         WHEN (OLD.id = '{}') EXECUTE FUNCTION core.test_refuse()",
        id.uuid()
    )))
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn reap_with_one_broken() -> (Fixture, JobMetrics, usize) {
    let fx = fixture().await;
    let mut ids = Vec::new();
    for n in 0..4 {
        let household = fx.household(&format!("H{n}")).await;
        for _ in 0..5 {
            ids.push(fx.pending("files", household, "files.thumbnail").await);
        }
    }
    claim_and_expire(&fx).await;
    break_updates_of(&fx, ids[7]).await;
    let metrics = JobMetrics::default();
    let reaped = reap(fx.db(), &metrics).await.unwrap();
    (fx, metrics, reaped)
}

#[tokio::test]
async fn one_failing_reap_does_not_block_other_19() {
    let (fx, _metrics, reaped) = reap_with_one_broken().await;

    assert_eq!(reaped, 19);
    let states: Vec<String> = fx.jobs_in_db().await.into_iter().map(|(_, s)| s).collect();
    assert_eq!(states.iter().filter(|s| *s == "scheduled").count(), 19);
    assert_eq!(states.iter().filter(|s| *s == "running").count(), 1);
}

#[tokio::test]
async fn reap_errors_counted() {
    let (_fx, metrics, _reaped) = reap_with_one_broken().await;

    assert_eq!(metrics.reap_errors.get(), 1);
    let shared = SharedMetrics::default();
    metrics.register(&shared);
    let text = shared.encode().unwrap();
    assert!(text.contains("stube_job_reap_errors_total 1"), "{text}");
}

#[tokio::test]
async fn unreapable_job_is_set_aside_for_the_others() {
    let fx = fixture().await;
    let a = fx.household("A").await;
    let stuck = fx.pending("files", a, "files.thumbnail").await;
    let other = fx.pending("files", a, "files.thumbnail").await;
    claim_and_expire(&fx).await;
    // Only `stuck`'s state change fails; a lease-only update still works.
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "CREATE FUNCTION core.test_refuse() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN RAISE EXCEPTION 'refused'; END $$",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE TRIGGER test_refuse BEFORE UPDATE OF state ON core.jobs FOR EACH ROW \
         WHEN (OLD.id = '{}') EXECUTE FUNCTION core.test_refuse()",
        stuck.uuid()
    )))
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let metrics = JobMetrics::default();
    assert_eq!(reap(fx.db(), &metrics).await.unwrap(), 1);
    assert_eq!(fx.job(other).await.0, "scheduled");

    // Set aside: the next round does not try it again (and does not count an error).
    assert_eq!(reap(fx.db(), &metrics).await.unwrap(), 0);
    assert_eq!(metrics.reap_errors.get(), 1);
    assert_eq!(fx.job(stuck).await.0, "running");
}

//! `core.prune` (task 5.4).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use stube_jobs::prune::{BATCH, MAX_BATCHES, prune, prune_batch};

/// Inserts `n` jobs in `state`, finished `days` ago; returns nothing.
async fn old_jobs(fx: &Fixture, n: i64, state: &str, days: i64) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state, \
                                finished_at) \
         SELECT gen_random_uuid(), NULL, 'default', 'core.prune', 'core', '{}', \
                $2::core.job_state, now() - make_interval(days => $3::int) \
         FROM generate_series(1, $1)",
    )
    .bind(n)
    .bind(state)
    .bind(days)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn counts(fx: &Fixture) -> Vec<(String, i64)> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows = sqlx::query_as(
        "SELECT state::text || ' ' || (extract(day FROM now() - finished_at))::int, count(*) \
         FROM core.jobs GROUP BY 1 ORDER BY 1",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

#[tokio::test]
async fn prune_deletes_succeeded_after_7d_and_dead_after_30d() {
    let fx = Fixture::new().await;
    old_jobs(&fx, 1, "succeeded", 8).await;
    old_jobs(&fx, 1, "succeeded", 6).await;
    old_jobs(&fx, 1, "cancelled", 8).await;
    old_jobs(&fx, 1, "dead", 29).await;
    old_jobs(&fx, 1, "dead", 31).await;

    prune(fx.db(), std::future::pending()).await.unwrap();

    assert_eq!(
        counts(&fx).await,
        [("dead 29".to_owned(), 1), ("succeeded 6".to_owned(), 1)]
    );
}

#[tokio::test]
async fn prune_never_deletes_more_than_1000_rows_per_tx() {
    let fx = Fixture::new().await;
    old_jobs(&fx, 2500, "succeeded", 10).await;

    let mut tx = fx.db().instance_tx().await.unwrap();
    assert_eq!(prune_batch(&mut tx).await.unwrap(), 1000);
    tx.commit().await.unwrap();
    assert_eq!(counts(&fx).await, [("succeeded 10".to_owned(), 1500)]);

    assert_eq!(
        prune(fx.db(), std::future::pending()).await.unwrap(),
        Some(2)
    );
    assert_eq!(counts(&fx).await, []);
    let mut tx = fx.db().instance_tx().await.unwrap();
    let plan: Vec<String> = sqlx::query_scalar(
        "EXPLAIN SELECT id FROM core.jobs \
         WHERE state IN ('succeeded', 'cancelled', 'dead') \
           AND finished_at < now() - interval '7 days' LIMIT 1000",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert!(plan.join("\n").contains("jobs_finished"), "{plan:?}");
}

/// Inserts `n` audit entries, the first 364 days old and the others 366.
async fn old_entries(fx: &Fixture, n: i64) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.instance_audit \
           (id, occurred_at, account_id, module_id, action, object_id, details) \
         SELECT gen_random_uuid(), now() - make_interval(days => 364 + (n > 1)::int * 2), \
                gen_random_uuid(), 'files', 'x', 'y', '{}' \
         FROM generate_series(1, $1) AS n",
    )
    .bind(n)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn prune_deletes_audit_entries_after_a_year_in_batches() {
    let fx = Fixture::new().await;
    old_entries(&fx, 1501).await;

    let batches = prune(fx.db(), std::future::pending()).await.unwrap();

    assert_eq!(batches, Some(2));
    let left = stube_db::instance_audit::list(fx.db(), None, 10).await;
    assert_eq!(left.unwrap().len(), 1);
}

#[tokio::test]
async fn jobs_and_audit_entries_share_the_rows_of_a_transaction() {
    let fx = Fixture::new().await;
    old_jobs(&fx, 600, "succeeded", 10).await;
    old_entries(&fx, 1501).await;

    let batches = prune(fx.db(), std::future::pending()).await.unwrap();

    // 2,100 rows. Were the 1,000 not shared, two transactions would do.
    assert_eq!(batches, Some(3));
    assert_eq!(counts(&fx).await, []);
    let left = stube_db::instance_audit::list(fx.db(), None, 10).await;
    assert_eq!(left.unwrap().len(), 1);
}

#[tokio::test]
async fn a_long_backlog_is_left_to_the_next_run() {
    let fx = Fixture::new().await;
    old_jobs(&fx, BATCH * i64::from(MAX_BATCHES) + 500, "succeeded", 10).await;

    let first = prune(fx.db(), std::future::pending()).await.unwrap();
    assert_eq!(first, Some(MAX_BATCHES));
    assert_eq!(counts(&fx).await, [("succeeded 10".to_owned(), 500)]);

    let second = prune(fx.db(), std::future::pending()).await.unwrap();
    assert_eq!(second, Some(1));
    assert_eq!(counts(&fx).await, []);
}

#[tokio::test]
async fn cancelled_prune_stops_before_the_next_batch() {
    let fx = Fixture::new().await;
    old_jobs(&fx, 1500, "succeeded", 10).await;

    assert_eq!(prune(fx.db(), std::future::ready(())).await.unwrap(), None);
    assert_eq!(counts(&fx).await, [("succeeded 10".to_owned(), 1500)]);
}

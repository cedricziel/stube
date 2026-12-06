//! Fair order across households (task 3.3): start-time fair queuing per
//! `(queue, household, priority)` bucket, assigned at promotion.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use stube_sdk::HouseholdId;
use stube_sdk::jobs::{EnqueueRequest, JobId, Jobs};

async fn fixture() -> Fixture {
    Fixture::with_kinds(&[
        ("files", "files.thumbnail", "default", 0),
        ("files", "files.urgent", "default", 1),
    ])
    .await
}

async fn claims(fx: &Fixture, n: usize) -> Vec<HouseholdId> {
    let mut out = Vec::new();
    for _ in 0..n {
        out.push(fx.claim_one("default").await.unwrap());
    }
    out
}

async fn vstart(fx: &Fixture, id: JobId) -> i64 {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let vstart = sqlx::query_scalar("SELECT vstart FROM core.jobs WHERE id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    vstart
}

#[tokio::test]
async fn idle_household_job_claimed_after_at_most_one_backlog_job() {
    let fx = fixture().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    fx.enqueue_n("files", a, "files.thumbnail", 200).await;
    fx.promote().await;
    assert_eq!(claims(&fx, 3).await, [a, a, a]);

    fx.enqueue_n("files", b, "files.thumbnail", 1).await;
    fx.promote().await;

    assert!(claims(&fx, 2).await.contains(&b));
}

#[tokio::test]
async fn simultaneous_bursts_alternate_households() {
    let fx = fixture().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    fx.enqueue_n("files", a, "files.thumbnail", 100).await;
    fx.enqueue_n("files", b, "files.thumbnail", 100).await;
    fx.promote().await;

    let order = claims(&fx, 20).await;

    for pair in order.chunks(2) {
        assert!(pair.contains(&a) && pair.contains(&b), "{order:?}");
    }
}

#[tokio::test]
async fn priority_one_overtakes_own_backlog() {
    let fx = fixture().await;
    let a = fx.household("A").await;
    fx.enqueue_n("files", a, "files.thumbnail", 1000).await;
    fx.promote().await;
    claims(&fx, 5).await;

    let mut tx = fx.tx("files", a).await;
    let urgent = fx
        .jobs("files")
        .enqueue(&mut tx, EnqueueRequest::new("files.urgent", "{}"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    fx.promote().await;

    let kinds = fx.registry.kinds_on("default");
    let mut tx = fx.db().instance_tx().await.unwrap();
    let next = stube_jobs::queue::claim(&mut tx, "default", &kinds, 1)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(next[0].id, urgent);
}

#[tokio::test]
async fn priority_spam_still_serves_other_household_within_three_claims() {
    let fx = fixture().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    fx.enqueue_n("files", a, "files.urgent", 1000).await;
    fx.enqueue_n("files", a, "files.thumbnail", 1000).await;
    fx.promote().await;
    claims(&fx, 7).await;

    fx.enqueue_n("files", b, "files.thumbnail", 1).await;
    fx.promote().await;

    assert!(claims(&fx, 3).await.contains(&b));
}

#[tokio::test]
async fn duplicate_noop_does_not_shift_vstart() {
    let fx = fixture().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    fx.enqueue_n("files", b, "files.thumbnail", 10).await;
    let jobs = fx.jobs("files");
    let keyed = || EnqueueRequest::new("files.thumbnail", "{}").dedup_key("k");

    let mut tx = fx.tx("files", a).await;
    let first = jobs.enqueue(&mut tx, keyed()).await.unwrap();
    tx.commit().await.unwrap();
    fx.promote().await;
    for _ in 0..5 {
        let mut tx = fx.tx("files", a).await;
        assert_eq!(jobs.enqueue(&mut tx, keyed()).await.unwrap(), first);
        tx.commit().await.unwrap();
    }
    let mut tx = fx.tx("files", a).await;
    let next = jobs
        .enqueue(&mut tx, EnqueueRequest::new("files.thumbnail", "{}"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    fx.promote().await;

    assert_eq!(vstart(&fx, next).await, vstart(&fx, first).await + 1);
}

#[tokio::test]
async fn cancelled_backlog_does_not_penalise_next_job() {
    let fx = fixture().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    fx.enqueue_n("files", a, "files.thumbnail", 1000).await;
    fx.enqueue_n("files", b, "files.thumbnail", 100).await;
    fx.promote().await;
    claims(&fx, 10).await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.jobs SET state = 'cancelled' WHERE household_id = $1 AND state = 'pending'",
    )
    .bind(a)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    fx.enqueue_n("files", a, "files.thumbnail", 1).await;
    fx.promote().await;

    assert!(claims(&fx, 2).await.contains(&a));
}

#[tokio::test]
async fn enqueue_uses_index_probes_not_scans() {
    // The fair `vstart` is computed at promotion (spec amendment of 3.1); its head and
    // tail lookups must stay index probes with 100k pending rows.
    let fx = fixture().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state, vstart) \
         SELECT gen_random_uuid(), $1, 'default', 'files.thumbnail', 'files', '{}', \
                'pending', g FROM generate_series(1, 100000) AS g",
    )
    .bind(a)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("ANALYZE core.jobs")
        .execute(fx.db().pool())
        .await
        .unwrap();
    fx.enqueue_n("files", b, "files.thumbnail", 1).await;

    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("SET LOCAL enable_seqscan = on")
        .execute(tx.conn())
        .await
        .unwrap();
    let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "EXPLAIN {}",
        stube_jobs::queue::PROMOTE_SQL
    )))
    .bind(stube_jobs::queue::PROMOTE_BATCH)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();

    let plan = plan.join("\n");
    assert!(!plan.contains("Seq Scan on jobs"), "{plan}");
    assert!(plan.contains("jobs_bucket"), "{plan}");
    assert!(plan.contains("jobs_claim"), "{plan}");
}

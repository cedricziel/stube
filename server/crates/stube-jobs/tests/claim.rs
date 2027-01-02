//! Claiming (task 4.1): exclusive under concurrency, only known kinds, never jobs of a
//! module the household turned off.

pub mod common;

use std::sync::Arc;

use common::Fixture;
use stube_jobs::KindRegistry;
use stube_jobs::queue::{claim, move_to_current_queues};
use stube_sdk::jobs::JobKind;
use tokio::sync::Barrier;

#[tokio::test]
async fn two_workers_racing_one_job_only_one_wins() {
    let fx = Fixture::with_pool(17, &[("files", "files.thumbnail", "default", 0)], &[]).await;
    let a = fx.household("A").await;

    for round in 0..5 {
        fx.enqueue_n("files", a, "files.thumbnail", 1).await;
        fx.promote().await;
        let barrier = Arc::new(Barrier::new(16));
        let workers: Vec<_> = (0..16)
            .map(|_| {
                let db = fx.db().clone();
                let registry = Arc::clone(&fx.registry);
                let barrier = Arc::clone(&barrier);
                tokio::spawn(async move {
                    let mut tx = db.instance_tx().await.unwrap();
                    barrier.wait().await;
                    let claimed = claim(&mut tx, "default", &registry, 1).await.unwrap();
                    tx.commit().await.unwrap();
                    claimed.len()
                })
            })
            .collect();
        let mut won = 0;
        for worker in workers {
            won += worker.await.unwrap();
        }
        assert_eq!(won, 1, "round {round}");
    }
}

#[tokio::test]
async fn a_deleted_households_waiting_job_does_not_run() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    fx.enqueue_n("files", a, "files.thumbnail", 1).await;
    fx.promote().await;
    let households = stube_db::households::Households::new(fx.db().clone());
    households.soft_delete(a).await.unwrap();
    assert_eq!(fx.claim_one("default").await, None);
    let mut tx = fx.db().instance_tx().await.unwrap();
    let sql = "UPDATE core.households SET deleted_at = NULL WHERE id = $1";
    let q = sqlx::query(sql).bind(a);
    q.execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(fx.claim_one("default").await, Some(a));
}

#[tokio::test]
async fn worker_does_not_claim_kind_without_handler() {
    let fx = Fixture::with_kinds(&[
        ("files", "files.thumbnail", "default", 0),
        ("files", "files.scan", "default", 0),
    ])
    .await;
    let a = fx.household("A").await;
    fx.enqueue_n("files", a, "files.scan", 1).await;
    fx.promote().await;
    let mut partial = KindRegistry::default();
    partial.register(
        "files",
        JobKind::new("files.thumbnail", Arc::new(common::Done)),
    );

    let mut tx = fx.db().instance_tx().await.unwrap();
    let none = claim(&mut tx, "default", &partial, 10).await.unwrap();
    let some = claim(&mut tx, "default", &fx.registry, 10).await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(none, []);
    assert_eq!(some.len(), 1);
    assert_eq!(some[0].kind, "files.scan");
}

#[tokio::test]
async fn jobs_of_disabled_module_stay_pending_and_run_after_reenable() {
    let fx = Fixture::with_pool(
        5,
        &[
            ("files", "files.thumbnail", "default", 0),
            ("photos", "photos.embed", "default", 0),
        ],
        &["photos"],
    )
    .await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    fx.set_module(a, "photos", true).await;
    fx.enqueue_n("files", a, "files.thumbnail", 1).await;
    fx.enqueue_n("files", b, "files.thumbnail", 1).await;
    fx.enqueue_n("photos", a, "photos.embed", 1).await;
    fx.promote().await;

    fx.set_module(a, "files", false).await;
    // Photos is off by default: with no choice of its own a household skips it.
    fx.set_module(a, "photos", false).await;
    assert_eq!(fx.claim_one("default").await, Some(b));
    assert_eq!(fx.claim_one("default").await, None);
    assert_eq!(
        fx.jobs_in_db()
            .await
            .iter()
            .filter(|(_, state)| state == "pending")
            .count(),
        2
    );

    fx.set_module(a, "files", true).await;
    assert_eq!(fx.claim_one("default").await, Some(a));
    assert_eq!(fx.claim_one("default").await, None);
    fx.set_module(a, "photos", true).await;
    assert_eq!(fx.claim_one("default").await, Some(a));
}

#[tokio::test]
async fn default_off_module_without_choice_is_skipped() {
    let fx = Fixture::with_pool(5, &[("photos", "photos.embed", "default", 0)], &["photos"]).await;
    let a = fx.household("A").await;
    // Enabled to enqueue, then the choice is removed: the module's default (off) applies.
    fx.set_module(a, "photos", true).await;
    fx.enqueue_n("photos", a, "photos.embed", 1).await;
    fx.promote().await;
    let mut tx = fx.tx("photos", a).await;
    sqlx::query("DELETE FROM core.household_modules WHERE household_id = $1")
        .bind(a)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(fx.claim_one("default").await, None);
}

#[tokio::test]
async fn a_waiting_job_follows_its_kind_to_another_queue() {
    let fx = Fixture::with_kinds(&[
        ("files", "files.thumbnail", "default", 0),
        ("files", "files.scan", "files-scan", 0),
    ])
    .await;
    let h = fx.household("A").await;
    let stayed = fx.pending("files", h, "files.thumbnail").await;
    let moved = fx.pending("files", h, "files.scan").await;
    // As a server from before `files.scan` had a queue of its own wrote it.
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET queue = 'default'")
        .execute(tx.conn())
        .await
        .unwrap();
    let count = move_to_current_queues(&mut tx, &fx.registry).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(count, 1);
    fx.promote().await;

    let ids = |claimed: Vec<stube_jobs::queue::Claimed>| -> Vec<_> {
        claimed.into_iter().map(|job| job.id).collect()
    };
    assert_eq!(ids(fx.claim("files-scan", 10).await), [moved]);
    assert_eq!(ids(fx.claim("default", 10).await), [stayed]);
}

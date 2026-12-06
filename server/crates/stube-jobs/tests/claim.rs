//! Claiming (task 4.1): exclusive under concurrency, only known kinds, never jobs of a
//! module the household turned off.

pub mod common;

use std::sync::Arc;

use common::Fixture;
use stube_jobs::KindRegistry;
use stube_jobs::queue::claim;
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

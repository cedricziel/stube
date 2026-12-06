//! Delayed jobs (task 3.4): not claimable before `run_at`, claimable within 2 s after.

pub mod common;

use std::time::{Duration, Instant};

use common::Fixture;
use stube_sdk::jobs::{EnqueueRequest, Jobs};
use time::OffsetDateTime;

#[tokio::test]
async fn delayed_job_not_claimable_before_run_at_and_claimable_within_2s_after() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let delay = Duration::from_millis(1500);
    let run_at = OffsetDateTime::now_utc() + delay;
    let due = Instant::now() + delay;
    let mut tx = fx.tx("files", a).await;
    fx.jobs("files")
        .enqueue(
            &mut tx,
            EnqueueRequest::new("files.thumbnail", "{}").run_at(run_at),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let (stop, stopped) = tokio::sync::watch::channel(false);
    let promoter = tokio::spawn(stube_jobs::maintenance::run_maintenance(
        fx.db().clone(),
        std::sync::Arc::clone(&fx.registry),
        stube_jobs::metrics::JobMetrics::default(),
        stube_jobs::maintenance::TICK,
        stopped,
    ));

    let claimed_at = loop {
        if fx.claim_one("default").await.is_some() {
            break Instant::now();
        }
        assert!(
            Instant::now() < due + Duration::from_secs(2),
            "not claimable within 2 s of run_at"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    stop.send(true).unwrap();
    promoter.await.unwrap();

    assert!(claimed_at >= due, "claimed {:?} early", due - claimed_at);
}

#[tokio::test]
async fn maintenance_started_after_stop_returns_at_once() {
    let fx = Fixture::new().await;
    let (stop, stopped) = tokio::sync::watch::channel(false);
    stop.send(true).unwrap();

    let promoter = stube_jobs::maintenance::run_maintenance(
        fx.db().clone(),
        std::sync::Arc::clone(&fx.registry),
        stube_jobs::metrics::JobMetrics::default(),
        stube_jobs::maintenance::TICK,
        stopped,
    );

    tokio::time::timeout(Duration::from_secs(1), promoter)
        .await
        .unwrap();
}

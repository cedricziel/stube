//! The process runtime (tasks 7.1, 7.2): which queues the server and a worker claim.

pub mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{Done, Fixture};
use stube_jobs::KindRegistry;
use stube_jobs::config::{JobsConfig, QueueConfig};
use stube_jobs::runtime::{Role, Runtime, served_queues};
use stube_jobs::subscriptions::Subscriptions;
use stube_sdk::SharedMetrics;
use stube_sdk::jobs::{JobId, JobKind};

/// A fixture with `files.thumbnail` on `default` and `ml.embed` on `ml`.
async fn two_queues() -> Fixture {
    let mut registry = KindRegistry::default();
    registry.register(
        "files",
        JobKind::new("files.thumbnail", Arc::new(Done)).queue("default"),
    );
    registry.register("ml", JobKind::new("ml.embed", Arc::new(Done)).queue("ml"));
    Fixture::from_registry(5, registry).await
}

/// The configuration that moves `ml` to a worker, everything else default.
fn ml_on_a_worker() -> JobsConfig {
    let mut config = JobsConfig::default();
    config
        .queues
        .insert("ml".into(), QueueConfig::on_a_worker(1));
    config
}

/// Starts `role` over the fixture and returns its handle.
fn start(fx: &Fixture, config: &JobsConfig, role: &Role) -> Runtime {
    Runtime::start(
        fx.db().clone(),
        &fx.registry,
        Arc::new(Subscriptions::new()),
        &SharedMetrics::default(),
        config,
        role,
    )
}

/// Waits up to 10 s for job `id` to reach `state`.
async fn wait_for(fx: &Fixture, id: JobId, state: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let (current, _, _) = fx.job(id).await;
        if current == state {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "job stayed {current}, wanted {state}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[test]
fn served_queues_follow_the_role() {
    let mut registry = KindRegistry::default();
    registry.register("files", JobKind::new("files.thumbnail", Arc::new(Done)));
    registry.register("ml", JobKind::new("ml.embed", Arc::new(Done)).queue("ml"));
    let mut config = JobsConfig::default();
    config
        .queues
        .insert("ml".into(), QueueConfig::on_a_worker(1));

    assert_eq!(
        served_queues(&registry, &config, &Role::Server),
        [("default".to_owned(), 4)]
    );

    // `--concurrency` overrides the queue's own value, and a repeated queue claims once.
    let worker = Role::Worker {
        queues: vec!["ml".into(), "ml".into()],
        concurrency: Some(2),
    };
    assert_eq!(
        served_queues(&registry, &config, &worker),
        [("ml".to_owned(), 2)]
    );
}

#[tokio::test]
async fn server_does_not_claim_worker_queues() {
    let fx = two_queues().await;
    let h = fx.household("A").await;
    let served = fx.pending("files", h, "files.thumbnail").await;
    let moved = fx.pending("ml", h, "ml.embed").await;

    let runtime = start(&fx, &ml_on_a_worker(), &Role::Server);
    wait_for(&fx, served, "succeeded").await;
    // Two claim loops' worth of polling: a server claiming `ml` would have by now.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(fx.job(moved).await.0, "pending");
    drop(runtime);
}

#[tokio::test]
async fn worker_claims_only_named_queues() {
    let fx = two_queues().await;
    let h = fx.household("A").await;
    let other = fx.pending("files", h, "files.thumbnail").await;
    let named = fx.pending("ml", h, "ml.embed").await;

    let runtime = start(
        &fx,
        &JobsConfig::default(),
        &Role::Worker {
            queues: vec!["ml".into()],
            concurrency: None,
        },
    );
    wait_for(&fx, named, "succeeded").await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(fx.job(other).await.0, "pending");
    drop(runtime);
}

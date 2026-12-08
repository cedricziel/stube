//! The process runtime (tasks 7.1, 7.2, 7.3): which queues the server and a worker
//! claim, and what a graceful shutdown does with a running attempt.

pub mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{Done, Fixture, FnHandler};
use stube_jobs::KindRegistry;
use stube_jobs::config::{JobsConfig, QueueConfig};
use stube_jobs::runtime::{Role, Runtime, served_queues};
use stube_jobs::subscriptions::Subscriptions;
use stube_sdk::BoxFuture;
use stube_sdk::SharedMetrics;
use stube_sdk::jobs::{JobCtx, JobHandler, JobId, JobKind, JobOutcome};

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

/// A handler that ignores `cancelled()`: a stuck job, as far as the shutdown can tell.
fn stuck() -> Arc<dyn JobHandler> {
    Arc::new(FnHandler(|_ctx: JobCtx, _payload: String| {
        let fut: BoxFuture<'static, JobOutcome> = Box::pin(async {
            tokio::time::sleep(Duration::from_secs(10)).await;
            JobOutcome::Done
        });
        fut
    }))
}

/// A handler that finishes well inside the grace period.
fn slow_but_finishing() -> Arc<dyn JobHandler> {
    Arc::new(FnHandler(|_ctx: JobCtx, _payload: String| {
        let fut: BoxFuture<'static, JobOutcome> = Box::pin(async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            JobOutcome::Done
        });
        fut
    }))
}

/// A fixture whose `default` queue runs `handler` as `files.thumbnail`.
async fn one_kind(handler: Arc<dyn JobHandler>) -> Fixture {
    let mut registry = KindRegistry::default();
    registry.register(
        "files",
        JobKind::new("files.thumbnail", handler).queue("default"),
    );
    Fixture::from_registry(5, registry).await
}

#[tokio::test]
async fn sigterm_returns_unfinished_job_to_pending_with_attempt_restored() {
    let fx = one_kind(stuck()).await;
    let h = fx.household("A").await;
    let id = fx.pending("files", h, "files.thumbnail").await;

    let runtime = start(&fx, &JobsConfig::default(), &Role::Server);
    wait_for(&fx, id, "running").await;
    runtime.shutdown(Duration::from_millis(200)).await;

    let (state, attempt, token) = fx.job(id).await;
    assert_eq!(state, "pending");
    assert_eq!(attempt, 0, "the interrupted attempt must not count");
    assert_eq!(token, None, "the old claim must not complete the job");
}

#[tokio::test]
async fn handler_finishing_within_grace_completes_normally() {
    let fx = one_kind(slow_but_finishing()).await;
    let h = fx.household("A").await;
    let id = fx.pending("files", h, "files.thumbnail").await;

    let runtime = start(&fx, &JobsConfig::default(), &Role::Server);
    wait_for(&fx, id, "running").await;
    runtime.shutdown(Duration::from_secs(5)).await;

    let (state, attempt, _) = fx.job(id).await;
    assert_eq!(state, "succeeded");
    assert_eq!(attempt, 1);
}

//! The ranked-refill latency gate (`search-ranked-refill` task 2.7).
//!
//! The pure parts (statistics and the gate rule) run as plain tests in every CI run. The
//! measuring tests are `#[ignore]`d and are driven only by `.github/workflows/search-latency.yml`.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "search_latency/child.rs"]
mod child;
#[path = "search_latency/container.rs"]
mod container;
#[path = "search_latency/docker.rs"]
mod docker;
#[path = "search_latency/fixture.rs"]
mod fixture;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "search_latency/plan.rs"]
mod plan;
#[path = "search_latency/preflight.rs"]
mod preflight;
#[path = "search_latency/record.rs"]
mod record;
#[path = "search_latency/seed.rs"]
mod seed;
#[path = "search_latency/stats.rs"]
mod stats;

/// One timing block, run as a child of the outer timing test; inert without its guard.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "driven by the outer timing test"]
async fn search_latency_timing_child() {
    let Some(run) = child::configure(&|name| std::env::var(name).ok()).unwrap() else {
        return;
    };
    child::run(&run).await.unwrap();
}

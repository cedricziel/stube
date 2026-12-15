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
#[path = "search_latency/outer.rs"]
mod outer;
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

/// One timing block in a plain container of its own (task 2.7, step 6); inert unless the
/// workflow names a block.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "driven by the search-latency workflow"]
async fn search_latency_timing() {
    if let Some(record) = outer::timing_from_environment().await.unwrap() {
        eprintln!("recorded {} block {}", record.scenario, record.sequence);
    }
}

/// The gate over the accepted records; fails when any scenario fails the approved thresholds.
#[test]
#[ignore = "driven by the search-latency workflow"]
fn search_latency_gate() {
    if let Some(verdict) = outer::gate_from_environment().unwrap() {
        assert!(verdict.passed(), "{}", record::markdown(&verdict));
    }
}

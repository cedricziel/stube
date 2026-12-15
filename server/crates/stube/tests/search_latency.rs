//! The ranked-refill latency gate (`search-ranked-refill` task 2.7).
//!
//! The pure parts (statistics and the gate rule) run as plain tests in every CI run. The
//! measuring tests are `#[ignore]`d and are driven only by `.github/workflows/search-latency.yml`.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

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
#[path = "search_latency/record.rs"]
mod record;
#[path = "search_latency/seed.rs"]
mod seed;
#[path = "search_latency/stats.rs"]
mod stats;

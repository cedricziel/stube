//! Background jobs, the event outbox and client push for the Stube core (the
//! `jobs-and-events` change). Owns `core.jobs`, `core.job_schedules` and, later, the
//! event tables.

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

/// The migrations of `core/jobs`, applied after `core/db`.
const MIGRATIONS: [Migration; 1] = [Migration {
    version: 1,
    name: "jobs",
    sql: include_str!("../migrations/0001_jobs.sql"),
}];

/// The job and event tables' migrations, tracked as `core/jobs` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("jobs", &MIGRATIONS)
}

mod enqueue;
pub mod maintenance;
pub mod metrics;
pub mod prune;
pub mod queue;
pub mod reaper;
pub mod registry;
pub mod runner;

pub use enqueue::{ModuleJobs, enqueue_instance};
pub use registry::{KindInfo, KindRegistry};

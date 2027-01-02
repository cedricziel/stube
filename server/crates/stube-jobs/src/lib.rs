//! Background jobs, the event outbox and client push for the Stube core (the
//! `jobs-and-events` change). Owns `core.jobs`, `core.job_schedules` and the event tables.

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

/// The migrations of `core/jobs`, applied after `core/db`.
const MIGRATIONS: [Migration; 7] = [
    Migration {
        version: 1,
        name: "jobs",
        sql: include_str!("../migrations/0001_jobs.sql"),
    },
    Migration {
        version: 2,
        name: "jobs_finished",
        sql: include_str!("../migrations/0002_jobs_finished.sql"),
    },
    Migration {
        version: 3,
        name: "events",
        sql: include_str!("../migrations/0003_events.sql"),
    },
    Migration {
        version: 4,
        name: "event_backfill",
        sql: include_str!("../migrations/0004_event_backfill.sql"),
    },
    Migration {
        version: 5,
        name: "event_backfill_generation",
        sql: include_str!("../migrations/0005_event_backfill_generation.sql"),
    },
    Migration {
        version: 6,
        name: "jobs_admin_listing",
        sql: include_str!("../migrations/0006_jobs_admin_listing.sql"),
    },
    Migration {
        version: 7,
        name: "automation_parent",
        sql: include_str!("../migrations/0007_automation_parent.sql"),
    },
];

/// The job and event tables' migrations, tracked as `core/jobs` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("jobs", &MIGRATIONS)
}

mod approval;
#[doc(hidden)]
pub mod automation;
pub mod backfill;
pub mod config;
pub mod dispatch;
mod enqueue;
pub mod events;
mod execution;
mod held_back;
pub mod lanes;
pub mod maintenance;
mod matched;
pub mod metrics;
pub mod module_purge;
pub mod prune;
pub mod queue;
pub mod reaper;
pub mod registry;
pub mod runner;
pub mod runtime;
pub mod schedule;
pub mod sequencer;
pub mod subscriptions;
mod wakeup;

pub use enqueue::{ModuleJobs, enqueue_instance, enqueue_instance_in, lock_shared};
pub use registry::{KindInfo, KindRegistry};

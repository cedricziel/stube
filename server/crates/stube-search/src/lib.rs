//! The search index, its embedding spaces and the activity feed tables for the Stube
//! core (the `search-and-activity` change). Owns `core.search_*` and `core.activities`.

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

/// The migrations of `core/search`, applied after `core/jobs`.
const MIGRATIONS: [Migration; 1] = [Migration {
    version: 1,
    name: "search_activity",
    sql: include_str!("../migrations/0001_search_activity.sql"),
}];

/// The search and activity tables' migrations, tracked as `core/search` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("search", &MIGRATIONS)
}

pub mod config;
mod delete;
mod document;
pub mod index;
pub mod language;
pub mod spaces;

pub use config::{SearchConfig, SearchConfigError};
pub use index::{ApiHandle, DrainJob, SEARCH_INDEX_JOB, SearchService, contribute};
pub use spaces::{QueryEmbedderValidator, Spaces, SpacesError};

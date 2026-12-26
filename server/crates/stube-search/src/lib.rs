//! The search index, its embedding spaces and the activity feed tables for the Stube
//! core (the `search-and-activity` change). Owns `core.search_*` and `core.activities`.

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

/// The migrations of `core/search`, applied after `core/jobs`.
const MIGRATIONS: [Migration; 6] = [
    Migration {
        version: 1,
        name: "search_activity",
        sql: include_str!("../migrations/0001_search_activity.sql"),
    },
    Migration {
        version: 2,
        name: "tombstone_kind",
        sql: include_str!("../migrations/0002_tombstone_kind.sql"),
    },
    Migration {
        version: 3,
        name: "search_fold",
        sql: include_str!("../migrations/0003_search_fold.sql"),
    },
    Migration {
        version: 4,
        name: "search_prefix",
        sql: include_str!("../migrations/0004_search_prefix.sql"),
    },
    Migration {
        version: 5,
        name: "search_letters",
        sql: include_str!("../migrations/0005_search_letters.sql"),
    },
    Migration {
        version: 6,
        name: "search_source_versions",
        sql: include_str!("../migrations/0006_search_source_versions.sql"),
    },
];

/// The search and activity tables' migrations, tracked as `core/search` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("search", &MIGRATIONS)
}

mod activity;
mod aggregate;
mod authz;
pub mod config;
mod cursor;
mod delete;
mod document;
mod facets;
mod feed;
pub mod index;
pub mod language;
mod prefix;
mod purge;
pub mod query;
mod rank;
mod refold;
mod reindex;
mod render;
mod scopes;
mod semantic;
pub mod settings;
pub mod spaces;
#[cfg(test)]
mod testing;
mod versions;

pub use config::{SearchConfig, SearchConfigError};
pub use index::{ApiHandle, DrainJob, INDEX_FOLD, SEARCH_INDEX_JOB, SearchService, contribute};
pub use purge::purge_module;
pub use query::{Candidate, Filters};
pub use reindex::ReindexRun;
pub use settings::Settings;
pub use spaces::{QueryEmbedderValidator, Spaces, SpacesError};

mod lifecycle;

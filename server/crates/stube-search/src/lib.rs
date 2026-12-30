//! The search index, its embedding spaces and the activity feed tables for the Stube
//! core (the `search-and-activity` change). Owns `core.search_*` and `core.activities`.

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

/// The migrations of `core/search`, applied after `core/jobs`.
const MIGRATIONS: [Migration; 9] = [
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
    Migration {
        version: 7,
        name: "search_fuzzy_titles",
        sql: include_str!("../migrations/0007_search_fuzzy_titles.sql"),
    },
    Migration {
        version: 8,
        name: "search_audience",
        sql: include_str!("../migrations/0008_search_audience.sql"),
    },
    Migration {
        version: 9,
        name: "search_runs_side_by_side",
        sql: include_str!("../migrations/0009_search_runs_side_by_side.sql"),
    },
];

/// Makes sure near-title matching has what it needs (the `pg_trgm` extension and the index
/// on titles), creating them where the database role may. Call it after migrations at every
/// start: a database restored from a backup, or one where the extension became available
/// after the migration, gets them here. Never fails: without them search answers from words
/// alone, and the one warning carries no query.
pub async fn ensure_trigram(db: &stube_db::Db) {
    match prepare_trigram(db).await {
        Ok(true) => {}
        Ok(false) => tracing::warn!(
            "near-title search is off: the pg_trgm extension is not available; allow the database role to create it (CREATE EXTENSION pg_trgm) or install it, then restart"
        ),
        Err(error) => tracing::warn!(%error, "near-title search could not be prepared (pg_trgm)"),
    }
}

async fn prepare_trigram(db: &stube_db::Db) -> Result<bool, sqlx::Error> {
    // The path the queries use, so the operator class is found wherever the extension is.
    let mut tx = db.pool().begin().await?;
    sqlx::query("SELECT set_config('search_path', 'core, public, pg_temp', true)")
        .execute(&mut *tx)
        .await?;
    let ready = sqlx::query_scalar("SELECT core.search_ensure_trigram()")
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(ready)
}

/// The search and activity tables' migrations, tracked as `core/search` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("search", &MIGRATIONS)
}

mod activity;
mod aggregate;
mod audience;
mod authz;
pub mod config;
mod cursor;
mod delete;
mod document;
mod facets;
mod feed;
pub mod index;
pub mod language;
mod misspelling;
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

//! `core/tags`: private tags of one person and tags of the household, the same on every
//! surface (object-tags design D1 and D2).

use stube_db::migrate::MigrationSource;
use stube_sdk::{Contributions, Migration, ModuleError};

mod http;
mod service;
pub mod tools;

const MIGRATIONS: [Migration; 1] = [Migration {
    version: 1,
    name: "tags",
    sql: include_str!("../migrations/0001_tags.sql"),
}];

/// The migrations of `core/tags`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("tags", &MIGRATIONS)
}

/// The core part that contributes the routes and tools.
///
/// # Errors
///
/// When a tool misses a schema; all of them have theirs.
pub fn contribute(contributions: &mut Contributions) -> Result<(), ModuleError> {
    for route in http::routes() {
        contributions.add(route);
    }
    for tool in tools::specs().map_err(|error| ModuleError(error.to_string()))? {
        contributions.add(tool);
    }
    Ok(())
}

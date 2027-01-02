//! `core/tags`: private tags of one person and tags of the household, the same on every
//! surface (object-tags design D1 and D2).

use stube_db::migrate::MigrationSource;
use stube_sdk::{Contributions, Migration, ModuleError};

mod http;
mod items;
mod list;
mod service;
pub mod tools;

pub use items::{ApiHandle, Objects, Pairs};

const MIGRATIONS: [Migration; 4] = [
    Migration {
        version: 1,
        name: "tags",
        sql: include_str!("../migrations/0001_tags.sql"),
    },
    Migration {
        version: 2,
        name: "items",
        sql: include_str!("../migrations/0002_items.sql"),
    },
    Migration {
        version: 3,
        name: "newest",
        sql: include_str!("../migrations/0003_newest.sql"),
    },
    Migration {
        version: 4,
        name: "shown-as",
        sql: include_str!("../migrations/0004_shown_as.sql"),
    },
];

/// The migrations of `core/tags`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("tags", &MIGRATIONS)
}

/// The core part that contributes the routes and tools.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        for route in http::tags().into_iter().chain(http::items(&handle)) {
            contributions.add(route);
        }
        for tool in tools::specs().map_err(|error| ModuleError(error.to_string()))? {
            contributions.add(tool);
        }
        Ok(())
    }
}

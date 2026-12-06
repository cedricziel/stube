//! Relationship-based authorization for the Stube core (the `authorization` change):
//! the compiled schema of every declared object type, and (in later groups) the tuple
//! store, the check engine, sharing and share links.

pub mod builtins;
pub mod config;
pub mod schema;
pub mod store;
#[cfg(test)]
mod test_support;
pub mod validator;

pub use config::AuthzConfig;
pub use schema::CompiledSchema;
pub use validator::AuthzTypeValidator;

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

/// The migrations of `core/authz`, applied after `core/db` and `core/identity`
/// (its triggers read `core.memberships`).
const MIGRATIONS: [Migration; 2] = [
    Migration {
        version: 1,
        name: "tuples",
        sql: include_str!("../migrations/0001_tuples.sql"),
    },
    Migration {
        version: 2,
        name: "audit",
        sql: include_str!("../migrations/0002_audit.sql"),
    },
];

/// The authorization tables' migrations, tracked as `core/authz` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("authz", &MIGRATIONS)
}

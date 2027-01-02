//! Relationship-based authorization for the Stube core (the `authorization` change):
//! the compiled schema of every declared object type, and (in later groups) the tuple
//! store, the check engine, sharing and share links.

mod access;
#[cfg(test)]
mod approval_lifecycle;
#[cfg(test)]
mod approval_rollback;
#[cfg(test)]
mod approval_upgrade;
mod batch;
pub mod builtins;
pub mod config;
mod consistency;
mod declines;
pub mod engine;
pub mod events;
mod hooks;
pub mod http;
pub mod links;
mod list;
mod module;
#[cfg(test)]
mod one_connection;
pub mod schema;
mod service;
pub mod shares;
pub mod store;
#[cfg(test)]
mod test_support;
pub mod validator;
pub mod write;

pub use config::AuthzConfig;
pub use list::MAX_LIST_LIMIT;
pub use module::ModuleAuthz;
pub use schema::CompiledSchema;
pub use validator::AuthzTypeValidator;

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

/// The migrations of `core/authz`, applied after `core/db` (its tables reference
/// `core.households`); later migrations add triggers on identity's
/// `core.memberships`, so the server applies them after `core/identity`.
const MIGRATIONS: [Migration; 9] = [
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
    Migration {
        version: 3,
        name: "memberships_hooks",
        sql: include_str!("../migrations/0003_memberships_hooks.sql"),
    },
    Migration {
        version: 4,
        name: "groups",
        sql: include_str!("../migrations/0004_groups.sql"),
    },
    Migration {
        version: 5,
        name: "share_links",
        sql: include_str!("../migrations/0005_share_links.sql"),
    },
    Migration {
        version: 6,
        name: "held_owner_tuples",
        sql: include_str!("../migrations/0006_held_owner_tuples.sql"),
    },
    Migration {
        version: 7,
        name: "share_declines",
        sql: include_str!("../migrations/0007_share_declines.sql"),
    },
    Migration {
        version: 8,
        name: "record_approvals",
        sql: include_str!("../migrations/0008_record_approvals.sql"),
    },
    Migration {
        version: 9,
        name: "household_links",
        sql: include_str!("../migrations/0009_household_links.sql"),
    },
];

/// The authorization tables' migrations, tracked as `core/authz` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("authz", &MIGRATIONS)
}

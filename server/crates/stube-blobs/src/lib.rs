//! Content-addressed blob storage for the Stube core (blob-storage change): the
//! `[blobs]` configuration, the storage backend and the object layout.

pub mod backend;
pub mod config;
pub mod layout;

pub use backend::{Backend, BackendError};
pub use config::{BlobsConfig, BlobsConfigError};
use stube_db::migrate::MigrationSource;
use stube_sdk::{Contributions, Migration, ModuleError};

/// The migrations of `core/blobs`, applied after `core/db`.
const MIGRATIONS: [Migration; 1] = [Migration {
    version: 1,
    name: "blobs",
    sql: include_str!("../migrations/0001_blobs.sql"),
}];

/// The blob tables' migrations, tracked as `core/blobs` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("blobs", &MIGRATIONS)
}

/// The core crate's contributions to the `core` pseudo-module.
///
/// # Errors
///
/// Never; the signature matches a `CoreModule` part.
pub fn contribute(_: &mut Contributions) -> Result<(), ModuleError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob_migration_contains_no_current_setting_call() {
        // Policies come only from the core-foundation helpers (R22). The startup
        // `check_schema` test covers what this text check cannot.
        for migration in MIGRATIONS {
            let sql = migration
                .sql
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_uppercase();
            for forbidden in [
                "CURRENT_SETTING",
                "CREATE POLICY",
                "ALTER POLICY",
                "DROP POLICY",
                "DISABLE ROW LEVEL SECURITY",
                "NO FORCE ROW LEVEL SECURITY",
            ] {
                assert!(!sql.contains(forbidden), "{}: {forbidden}", migration.name);
            }
        }
    }
}

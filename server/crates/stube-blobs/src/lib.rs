//! Content-addressed blob storage for the Stube core (blob-storage change): the
//! `[blobs]` configuration, the storage backend, the object layout and the object
//! content service.

pub mod api;
pub mod append;
pub mod backend;
mod batch;
#[cfg(test)]
mod batch_tests;
pub mod check;
#[cfg(test)]
mod commit_tests;
pub mod config;
pub mod content;
mod declare;
pub mod expiry;
pub mod gc;
pub mod handle;
pub mod layout;
pub mod marker;
pub mod orphans;
mod purge;
pub mod read;
mod refs;
pub mod reservation;
mod space;
#[cfg(test)]
mod space_tests;
pub mod staging;
pub mod storage;
pub mod store;
#[cfg(test)]
mod testing;
pub mod upload;
pub mod usage;

pub use backend::{Backend, BackendError};
pub use config::{BlobsConfig, BlobsConfigError};
pub use content::ContentService;
use stube_db::migrate::MigrationSource;
use stube_sdk::events::EventType;
use stube_sdk::{Contributions, Migration, ModuleError};

/// Published when a read or scrub finds a stored blob altered.
pub const BLOB_CORRUPTED: &str = "dev.stube.core.blob.corrupted";
/// Published when an upload finishes and its content becomes a blob.
pub const UPLOAD_COMPLETED: &str = "dev.stube.core.upload.completed";

/// The migrations of `core/blobs`, applied after `core/db`.
const MIGRATIONS: [Migration; 3] = [
    Migration {
        version: 1,
        name: "blobs",
        sql: include_str!("../migrations/0001_blobs.sql"),
    },
    Migration {
        version: 2,
        name: "payer_only_refs",
        sql: include_str!("../migrations/0002_payer_only_refs.sql"),
    },
    Migration {
        version: 3,
        name: "blob_storage",
        sql: include_str!("../migrations/0003_blob_storage.sql"),
    },
];

/// The blob tables' migrations, tracked as `core/blobs` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("blobs", &MIGRATIONS)
}

/// The core crate's contributions to the `core` pseudo-module: the blob routes and jobs,
/// served from the store the handle is filled with once the core started.
///
/// # Errors
///
/// Never; the signature matches a `CoreModule` part.
pub fn contribute(
    handle: &api::BlobsApiHandle,
    max_size: u64,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        contributions.add(EventType::new(BLOB_CORRUPTED));
        contributions.add(EventType::new(UPLOAD_COMPLETED));
        for route in api::routes(&handle)
            .into_iter()
            .chain(check::routes(&handle))
            .chain(upload::routes(&handle, max_size))
            .chain(append::routes(&handle, max_size))
            .chain(storage::routes(&handle))
        {
            contributions.add(route);
        }
        expiry::contribute(&handle, contributions);
        gc::contribute(&handle, contributions);
        orphans::contribute(&handle, contributions);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob_migration_contains_no_current_setting_call() {
        // Policies read the household binding only through the core-foundation helpers
        // (R22). The migration runner already refuses policy and row-level-security
        // statements; `current_setting` is the one call it allows, for other settings.
        for migration in MIGRATIONS {
            assert!(
                !migration.sql.to_lowercase().contains("current_setting"),
                "{}",
                migration.name
            );
        }
    }
}

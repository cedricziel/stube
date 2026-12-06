//! Content-addressed blob storage for the Stube core (blob-storage change): the
//! `[blobs]` configuration, the storage backend and the object layout.

pub mod backend;
pub mod config;
pub mod layout;

pub use backend::{Backend, BackendError};
pub use config::{BlobsConfig, BlobsConfigError};
use stube_sdk::{Contributions, ModuleError};

/// The core crate's contributions to the `core` pseudo-module.
///
/// # Errors
///
/// Never; the signature matches a `CoreModule` part.
pub fn contribute(_: &mut Contributions) -> Result<(), ModuleError> {
    Ok(())
}

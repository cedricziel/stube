//! Which models to serve and whether their files are intact (photo-intelligence design
//! D5 and D6): `serve` verifies every configured file per model, so one tampered model
//! does not take the others down.

use std::collections::BTreeMap;
use std::path::Path;

use sha2::{Digest as _, Sha256};
use stube_ml_proto::catalog::{Catalog, CatalogEntry, ModelKey};
use stube_ml_proto::wire::ModelState;

use crate::config::Models;
use crate::state::{ModelSet, SelectionError};

/// The configured entries, refusing the generated test models unless allowed.
///
/// # Errors
///
/// [`LoadError::Selection`] when a profile or key names no catalog entry, and
/// [`LoadError::TestModels`] when a `test-` model is selected without permission.
pub fn resolve<'a>(
    catalog: &'a Catalog,
    selected: &Models,
    allow_test_models: bool,
) -> Result<Vec<&'a CatalogEntry>, LoadError> {
    let entries = ModelSet::select(catalog, selected).map_err(LoadError::Selection)?;
    if allow_test_models {
        return Ok(entries);
    }
    let refused: Vec<ModelKey> = entries
        .iter()
        .filter(|entry| entry.key.id().starts_with("test-"))
        .map(|entry| entry.key.clone())
        .collect();
    if refused.is_empty() {
        Ok(entries)
    } else {
        Err(LoadError::TestModels(refused))
    }
}

/// The state of every entry in `model_dir`: `ready` when every file matches its size and
/// SHA-256, `checksum-mismatch` when one does not, and `missing` when a file is absent.
#[must_use]
pub fn verify(model_dir: &Path, entries: &[&CatalogEntry]) -> ModelSet {
    let states: BTreeMap<ModelKey, ModelState> = entries
        .iter()
        .map(|entry| (entry.key.clone(), verify_entry(model_dir, entry)))
        .collect();
    let entries = entries
        .iter()
        .map(|entry| crate::state::ModelEntry::from(*entry))
        .collect();
    ModelSet::with_verified_states(entries, states)
}

/// The state of one entry.
fn verify_entry(model_dir: &Path, entry: &CatalogEntry) -> ModelState {
    let mut mismatch = false;
    for file in &entry.files {
        let path = ModelSet::model_file(model_dir, &entry.key, &file.name);
        let Ok(metadata) = std::fs::metadata(&path) else {
            return ModelState::Missing;
        };
        if metadata.len() != file.size {
            mismatch = true;
            continue;
        }
        match digest(&path) {
            Some(sha256) if sha256 == file.sha256 => {}
            _ => mismatch = true,
        }
    }
    if mismatch {
        ModelState::ChecksumMismatch
    } else {
        ModelState::Ready
    }
}

/// The lowercase hex SHA-256 of `path`, if it can be read.
fn digest(path: &Path) -> Option<String> {
    use std::io::Read as _;

    let mut hasher = Sha256::new();
    let mut file = std::fs::File::open(path).ok()?;
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(hex(&hasher.finalize()))
}

/// `bytes` as lowercase hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// Why the configured models cannot be served.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// A profile or key names no catalog entry.
    #[error(transparent)]
    Selection(#[from] SelectionError),
    /// The generated test models were selected without `--allow-test-models`.
    #[error("the test models {0:?} are refused without `--allow-test-models`")]
    TestModels(Vec<ModelKey>),
}

//! What the worker knows about its models (photo-intelligence design D3): which are
//! configured, where their files are and whether they are missing, loading or ready.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Mutex;
use std::sync::PoisonError;

use stube_ml_proto::catalog::{Catalog, CatalogEntry, Task};
use stube_ml_proto::wire::{
    FileDigest, Info, InfoModel, ModelState, ModelStatus, Models, WorkerProblem,
};

use crate::config::Models as Selected;

/// One configured model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelEntry {
    /// Its key.
    pub key: stube_ml_proto::catalog::ModelKey,
    /// What it does.
    pub task: Task,
    /// Its embedding dimension.
    pub dimension: usize,
    /// Its SPDX licence.
    pub licence: String,
    /// Its files' digests.
    pub files: Vec<FileDigest>,
}

/// The configured models and their states.
#[derive(Debug)]
pub struct ModelSet {
    entries: Vec<ModelEntry>,
    states: Mutex<BTreeMap<stube_ml_proto::catalog::ModelKey, ModelState>>,
    loaded_once: Mutex<BTreeSet<stube_ml_proto::catalog::ModelKey>>,
}

impl ModelSet {
    /// The models `selected` names, missing until their files exist.
    ///
    /// # Errors
    ///
    /// [`SelectionError`] when a key or profile names no catalog entry.
    pub fn select<'a>(
        catalog: &'a Catalog,
        selected: &Selected,
    ) -> Result<Vec<&'a CatalogEntry>, SelectionError> {
        let entries: Vec<&CatalogEntry> = match selected {
            Selected::Profile(profile) => {
                let entries = catalog.profile(profile);
                if entries.is_empty() {
                    return Err(SelectionError::Profile(profile.clone()));
                }
                entries
            }
            Selected::Keys(keys) => keys
                .iter()
                .map(|key| {
                    catalog
                        .get(key)
                        .ok_or_else(|| SelectionError::Key(key.clone()))
                })
                .collect::<Result<_, _>>()?,
        };
        Ok(entries)
    }

    /// The path of `name` of `key` in `model_dir`.
    #[must_use]
    pub fn model_file(
        model_dir: &Path,
        key: &stube_ml_proto::catalog::ModelKey,
        name: &str,
    ) -> std::path::PathBuf {
        model_dir.join(key.to_string()).join(name)
    }

    /// The states of `entries` in `model_dir`: `loading` when every file exists, else
    /// `missing`.
    #[must_use]
    pub fn new(entries: &[&CatalogEntry], model_dir: &Path) -> Self {
        let entries: Vec<ModelEntry> = entries
            .iter()
            .map(|entry| ModelEntry::from(*entry))
            .collect();
        let states = entries
            .iter()
            .map(|entry| {
                let installed = entry
                    .files
                    .iter()
                    .all(|file| Self::model_file(model_dir, &entry.key, &file.name).exists());
                let state = if installed {
                    ModelState::Loading
                } else {
                    ModelState::Missing
                };
                (entry.key.clone(), state)
            })
            .collect();
        Self {
            entries,
            states: Mutex::new(states),
            loaded_once: Mutex::new(BTreeSet::new()),
        }
    }

    /// A set with explicit states, for tests and the loader.
    #[must_use]
    pub fn with_states(
        entries: Vec<ModelEntry>,
        states: BTreeMap<stube_ml_proto::catalog::ModelKey, ModelState>,
    ) -> Self {
        let loaded_once = states
            .iter()
            .filter(|(_, state)| **state == ModelState::Ready)
            .map(|(key, _)| key.clone())
            .collect();
        Self {
            entries,
            states: Mutex::new(states),
            loaded_once: Mutex::new(loaded_once),
        }
    }

    /// A set whose file digests are verified but whose sessions have not loaded yet.
    pub(crate) fn with_verified_states(
        entries: Vec<ModelEntry>,
        states: BTreeMap<stube_ml_proto::catalog::ModelKey, ModelState>,
    ) -> Self {
        Self {
            entries,
            states: Mutex::new(states),
            loaded_once: Mutex::new(BTreeSet::new()),
        }
    }

    /// The configured entries.
    #[must_use]
    pub fn entries(&self) -> &[ModelEntry] {
        &self.entries
    }

    /// The state of `key`, or `missing` when it is not configured.
    #[must_use]
    pub fn state(&self, key: &stube_ml_proto::catalog::ModelKey) -> ModelState {
        self.states
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .copied()
            .unwrap_or(ModelState::Missing)
    }

    /// Records `key`'s state.
    pub fn set_state(&self, key: &stube_ml_proto::catalog::ModelKey, state: ModelState) {
        if state == ModelState::Ready {
            self.loaded_once
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key.clone());
        }
        self.states
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.clone(), state);
    }

    /// Whether every configured model is ready; otherwise the problem naming the ones
    /// that are not.
    ///
    /// # Errors
    ///
    /// A [`ReadyProblem`] whose kind is `models-missing` when a model's files are
    /// absent, `checksum-mismatch` when one failed verification, and `models-loading`
    /// otherwise.
    pub fn ready(&self) -> Result<(), ReadyProblem> {
        let states: BTreeMap<_, _> = self
            .states
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let loaded_once = self
            .loaded_once
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let mut missing = Vec::new();
        let mut mismatched = Vec::new();
        let mut loading = Vec::new();
        for entry in &self.entries {
            match states
                .get(&entry.key)
                .copied()
                .unwrap_or(ModelState::Missing)
            {
                ModelState::Ready => {}
                ModelState::Unloaded if loaded_once.contains(&entry.key) => {}
                ModelState::Unloaded => loading.push(entry.key.clone()),
                ModelState::Missing => missing.push(entry.key.clone()),
                ModelState::ChecksumMismatch => mismatched.push(entry.key.clone()),
                ModelState::Loading => loading.push(entry.key.clone()),
            }
        }
        if !missing.is_empty() {
            Err(ReadyProblem::new(WorkerProblem::ModelsMissing, missing))
        } else if !mismatched.is_empty() {
            Err(ReadyProblem::new(
                WorkerProblem::ChecksumMismatch,
                mismatched,
            ))
        } else if !loading.is_empty() {
            Err(ReadyProblem::new(WorkerProblem::ModelsLoading, loading))
        } else {
            Ok(())
        }
    }

    /// `GET /v1/info`.
    #[must_use]
    pub fn info(&self, version: &str) -> Info {
        Info {
            api_version: stube_ml_proto::wire::API_VERSION,
            version: version.to_owned(),
            models: self
                .entries
                .iter()
                .map(|entry| InfoModel {
                    key: entry.key.clone(),
                    files: entry.files.clone(),
                })
                .collect(),
        }
    }

    /// `GET /v1/models`.
    #[must_use]
    pub fn models(&self) -> Models {
        Models {
            models: self
                .entries
                .iter()
                .map(|entry| ModelStatus {
                    key: entry.key.clone(),
                    task: entry.task,
                    dimension: entry.dimension,
                    licence: entry.licence.clone(),
                    device: "cpu".to_owned(),
                    state: self.state(&entry.key),
                    files: entry.files.clone(),
                })
                .collect(),
        }
    }
}

impl From<&CatalogEntry> for ModelEntry {
    fn from(entry: &CatalogEntry) -> Self {
        Self {
            key: entry.key.clone(),
            task: entry.task,
            dimension: entry.dimension,
            licence: entry.licence.clone(),
            files: entry
                .files
                .iter()
                .map(|file| FileDigest {
                    name: file.name.clone(),
                    sha256: file.sha256.clone(),
                })
                .collect(),
        }
    }
}

/// Why the configured models cannot be selected.
#[derive(Debug, thiserror::Error)]
pub enum SelectionError {
    /// The profile names no model.
    #[error("no model has profile `{0}`")]
    Profile(String),
    /// The key is not in the catalog.
    #[error("`{0}` is not in models.lock")]
    Key(stube_ml_proto::catalog::ModelKey),
}

/// Why the worker is not ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadyProblem {
    /// The problem type.
    pub problem: WorkerProblem,
    /// The models that are not ready.
    pub models: Vec<stube_ml_proto::catalog::ModelKey>,
}

impl ReadyProblem {
    fn new(problem: WorkerProblem, models: Vec<stube_ml_proto::catalog::ModelKey>) -> Self {
        Self { problem, models }
    }

    /// The problem as the wire type.
    #[must_use]
    pub fn wire(&self) -> stube_ml_proto::wire::Problem {
        stube_ml_proto::wire::Problem {
            type_uri: self.problem.type_uri(),
            title: "Not ready".to_owned(),
            status: 503,
            detail: None,
            models: Some(self.models.clone()),
            max_batch: None,
        }
    }
}

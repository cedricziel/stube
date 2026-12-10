//! The model catalog (photo-intelligence design D5 and D6): every model the worker may
//! load, its licence, dimension, thresholds and the pinned files it consists of. The
//! catalog is `models.lock`, embedded at build time; the file's digests are recorded by
//! task 3.1 when the artefacts are published.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use url::Url;

/// The licences a model may be distributed under (design D5).
pub const ALLOWED_LICENCES: [&str; 5] = [
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "MIT AND Apache-2.0",
];

/// What a model does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Task {
    /// Puts images and texts into one embedding space.
    ImageText,
    /// Detects faces and embeds them for recognition.
    Face,
}

/// A model key, `<id>@<version>`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ModelKey {
    id: String,
    version: u32,
}

impl ModelKey {
    /// The key's id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The key's version.
    #[must_use]
    pub const fn version(&self) -> u32 {
        self.version
    }
}

impl fmt::Display for ModelKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.id, self.version)
    }
}

impl FromStr for ModelKey {
    type Err = KeyError;

    fn from_str(key: &str) -> Result<Self, Self::Err> {
        let (id, version) = key.split_once('@').ok_or(KeyError::MissingVersion)?;
        if id.is_empty() {
            return Err(KeyError::EmptyId);
        }
        if id.contains(['@', '/', ' ']) {
            return Err(KeyError::InvalidId);
        }
        let version = version.parse::<u32>().map_err(|_| KeyError::Version)?;
        Ok(Self {
            id: id.to_owned(),
            version,
        })
    }
}

impl TryFrom<String> for ModelKey {
    type Error = KeyError;

    fn try_from(key: String) -> Result<Self, Self::Error> {
        key.parse()
    }
}

impl From<ModelKey> for String {
    fn from(key: ModelKey) -> Self {
        key.to_string()
    }
}

/// Why a model key is malformed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    /// The key has no `@<version>`.
    #[error("a model key is `<id>@<version>`")]
    MissingVersion,
    /// The id is empty.
    #[error("the model key's id is empty")]
    EmptyId,
    /// The id holds characters a key cannot.
    #[error("the model key's id holds `@`, `/` or a space")]
    InvalidId,
    /// The version is not a number.
    #[error("the model key's version is a positive number")]
    Version,
}

/// One file of a model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelFile {
    /// The file name inside the model directory.
    pub name: String,
    /// Where it is fetched from; it must name an immutable revision.
    pub url: String,
    /// Its length in bytes.
    pub size: u64,
    /// Its SHA-256, lowercase hex.
    pub sha256: String,
}

/// The thresholds a face model is used with (design D5).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceThresholds {
    /// The lowest detection score kept.
    pub min_score: f32,
    /// The shortest box side kept, on a 1440 px preview.
    pub min_size_px: u32,
    /// The lowest quality kept when seeding persons.
    pub min_quality: f32,
    /// The cosine distance under which two faces are the same person.
    pub assign_distance: f32,
    /// The stricter distance used when clustering new persons.
    pub cluster_distance: f32,
    /// How many faces a new person needs before it is offered.
    pub min_faces: u32,
}

/// Resize policy for image-text models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResizeMode {
    /// Scale to the input square directly.
    Exact,
    /// Scale the shorter edge to input while preserving aspect ratio.
    ShortestEdge,
}

/// Crop policy for image-text models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CropMode {
    /// Center crop after shortest-edge resize.
    Center,
    /// Keep the full image after exact resize.
    None,
}

/// One model in the catalog.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogEntry {
    /// Its key.
    pub key: ModelKey,
    /// What it does.
    pub task: Task,
    /// The embedding dimension.
    pub dimension: usize,
    /// The square input edge, or the longest edge for face models.
    pub input: u32,
    /// Tokenizer maximum, including special tokens, for image-text models.
    #[serde(default)]
    pub context_length: Option<usize>,
    /// Image scaling policy for image-text models.
    #[serde(default)]
    pub resize: Option<ResizeMode>,
    /// Image cropping policy for image-text models.
    #[serde(default)]
    pub crop: Option<CropMode>,
    /// RGB means in [0, 1] for image-text models.
    #[serde(default)]
    pub mean: Option<[f32; 3]>,
    /// RGB standard deviations for image-text models.
    #[serde(default)]
    pub std: Option<[f32; 3]>,
    /// Its SPDX licence.
    pub licence: String,
    /// Rough resident memory when loaded.
    pub memory_estimate_mib: u64,
    /// The profiles that include it.
    #[serde(default)]
    pub profiles: Vec<String>,
    /// Its files.
    pub files: Vec<ModelFile>,
    /// Its thresholds, for a face model.
    #[serde(default)]
    pub thresholds: Option<FaceThresholds>,
    /// The HNSW index that holds its face embeddings.
    #[serde(default)]
    pub index_name: Option<String>,
    /// Maximum cosine distance accepted by an image-text search space.
    #[serde(default)]
    pub max_distance: Option<f32>,
    /// The upstream project.
    #[serde(default)]
    pub source: Option<String>,
}

/// Every model the worker may load.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    /// The entries, in lock order.
    #[serde(rename = "model", default)]
    pub models: Vec<CatalogEntry>,
}

impl Catalog {
    /// The catalog embedded in this crate.
    ///
    /// # Errors
    ///
    /// A malformed lock file or an entry the gate refuses.
    pub fn embedded() -> Result<Self, CatalogError> {
        let catalog = Self::parse(include_str!("../models.lock")).map_err(CatalogError::Parse)?;
        catalog.validate()?;
        Ok(catalog)
    }

    /// The catalog `toml` describes.
    ///
    /// # Errors
    ///
    /// The TOML does not match the catalog shape.
    pub fn parse(toml: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(toml)
    }

    /// The entry `key`, if the catalog holds it.
    #[must_use]
    pub fn get(&self, key: &ModelKey) -> Option<&CatalogEntry> {
        self.models.iter().find(|model| &model.key == key)
    }

    /// The entries of `profile`.
    #[must_use]
    pub fn profile(&self, profile: &str) -> Vec<&CatalogEntry> {
        self.models
            .iter()
            .filter(|model| model.profiles.iter().any(|name| name == profile))
            .collect()
    }

    /// Checks the licence and pinning gate; every failing entry is reported.
    ///
    /// # Errors
    ///
    /// One message per violation.
    pub fn validate(&self) -> Result<(), CatalogError> {
        let mut errors = Vec::new();
        for model in &self.models {
            let key = model.key.to_string();
            if !ALLOWED_LICENCES.contains(&model.licence.as_str()) {
                errors.push(format!(
                    "{key}: licence `{}` is not one of the approved SPDX expressions: {}",
                    model.licence,
                    ALLOWED_LICENCES.join(", ")
                ));
            }
            if model.files.is_empty() {
                errors.push(format!("{key}: names no files"));
            }
            for file in &model.files {
                if file.size == 0 {
                    errors.push(format!("{key}: `{}` has size 0", file.name));
                }
                if !is_sha256(&file.sha256) {
                    errors.push(format!("{key}: `{}` has no lowercase SHA-256", file.name));
                }
                if !is_pinned(&file.url) {
                    errors.push(format!(
                        "{key}: `{}` is not pinned to an immutable revision",
                        file.name
                    ));
                }
            }
            if model.dimension == 0 || model.input == 0 {
                errors.push(format!("{key}: needs a dimension and an input size"));
            }
            validate_max_distance(model, &key, &mut errors);
            match model.task {
                Task::Face => {
                    if model.context_length.is_some()
                        || model.resize.is_some()
                        || model.crop.is_some()
                        || model.mean.is_some()
                        || model.std.is_some()
                    {
                        errors.push(format!(
                            "{key}: face models cannot have image-text metadata"
                        ));
                    }
                    if model.index_name.is_none() {
                        errors.push(format!("{key}: a face model needs an HNSW index name"));
                    }
                    if model.thresholds.is_none() {
                        errors.push(format!("{key}: a face model needs its thresholds"));
                    }
                }
                Task::ImageText => {
                    if let Some(context_length) = model.context_length {
                        if context_length == 0 {
                            errors.push(format!("{key}: context_length must be positive"));
                        }
                        if model.mean.is_none()
                            || model.std.is_none()
                            || model.resize.is_none()
                            || model.crop.is_none()
                        {
                            errors.push(format!("{key}: image-text metadata must be complete"));
                        }
                        if model
                            .mean
                            .is_some_and(|mean| mean.iter().any(|value| !value.is_finite()))
                            || model.std.is_some_and(|std| {
                                std.iter().any(|value| !value.is_finite() || *value <= 0.0)
                            })
                        {
                            errors.push(format!("{key}: image normalization constants must be finite and std positive"));
                        }
                        if !matches!(
                            (model.resize, model.crop),
                            (Some(ResizeMode::Exact), Some(CropMode::None))
                                | (Some(ResizeMode::ShortestEdge), Some(CropMode::Center))
                        ) {
                            errors
                                .push(format!("{key}: resize and crop policies are incompatible"));
                        }
                    } else {
                        errors.push(format!("{key}: image-text metadata is required"));
                    }
                    if model.index_name.is_some() {
                        errors.push(format!("{key}: only a face model has an index name"));
                    }
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(CatalogError::Invalid(errors))
        }
    }
}

fn validate_max_distance(model: &CatalogEntry, key: &str, errors: &mut Vec<String>) {
    match (model.task, model.max_distance) {
        (Task::Face, Some(_)) => {
            errors.push(format!("{key}: only an image-text model has max_distance"));
        }
        (Task::ImageText, Some(value)) if value.is_finite() && (0.0..=2.0).contains(&value) => {}
        (Task::ImageText, _) => errors.push(format!(
            "{key}: image-text models need max_distance in the cosine range 0..=2"
        )),
        (Task::Face, None) => {}
    }
}

/// Whether `digest` is a lowercase hex SHA-256.
fn is_sha256(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// Whether `raw` is a URL that names an immutable revision.
fn is_pinned(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let text = format!(
        "{}{}",
        url.path(),
        url.query().map(|q| format!("?{q}")).unwrap_or_default()
    );
    // A git commit (full or abbreviated) in the path or query.
    let commit = text
        .split(['/', '?', '&', '=', '-'])
        .any(|part| (7..=40).contains(&part.len()) && part.chars().all(|c| c.is_ascii_hexdigit()));
    // A release tag under `releases/download/`, never `latest`.
    let release = url.path_segments().is_some_and(|segments| {
        let segments: Vec<&str> = segments.collect();
        segments.windows(2).any(|pair| {
            pair[0] == "download" && !pair[1].is_empty() && pair[1] != "latest" && pair[1] != "main"
        })
    });
    commit || release
}

/// Why the catalog could not be used.
#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    /// The lock file is not the catalog's TOML shape.
    #[error("models.lock does not parse: {0}")]
    Parse(#[from] toml::de::Error),
    /// Entries break the licence or pinning gate.
    #[error("models.lock is invalid:\n{}", .0.join("\n"))]
    Invalid(Vec<String>),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(url: &str) -> ModelFile {
        ModelFile {
            name: "weights.onnx".to_owned(),
            url: url.to_owned(),
            size: 10,
            sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".to_owned(),
        }
    }

    fn entry(task: Task, licence: &str, url: &str) -> CatalogEntry {
        CatalogEntry {
            key: "test-model@1".parse().unwrap(),
            task,
            dimension: 16,
            input: 32,
            context_length: (task == Task::ImageText).then_some(16),
            resize: (task == Task::ImageText).then_some(ResizeMode::Exact),
            crop: (task == Task::ImageText).then_some(CropMode::None),
            mean: (task == Task::ImageText).then_some([0.5; 3]),
            std: (task == Task::ImageText).then_some([0.5; 3]),
            licence: licence.to_owned(),
            memory_estimate_mib: 1,
            profiles: vec!["default".to_owned()],
            files: vec![file(url)],
            thresholds: (task == Task::Face).then_some(FaceThresholds {
                min_score: 0.5,
                min_size_px: 36,
                min_quality: 0.2,
                assign_distance: 0.55,
                cluster_distance: 0.5,
                min_faces: 3,
            }),
            index_name: (task == Task::Face).then(|| "ml_faces_hnsw_test".to_owned()),
            max_distance: (task == Task::ImageText).then_some(0.9),
            source: None,
        }
    }

    fn errors(models: Vec<CatalogEntry>) -> Vec<String> {
        match (Catalog { models }).validate() {
            Ok(()) => Vec::new(),
            Err(CatalogError::Invalid(errors)) => errors,
            Err(error) => panic!("unexpected: {error}"),
        }
    }

    #[test]
    fn parses_embedded_lock() {
        let catalog = Catalog::embedded().unwrap();

        assert_ne!(catalog.models, Vec::new());
        let clip = catalog
            .get(&"clip-xlmr-b32@1".parse().unwrap())
            .expect("the default image-text model is in the lock");
        assert_eq!(clip.task, Task::ImageText);
        assert_eq!(clip.dimension, 512);
        assert_eq!(clip.max_distance, Some(0.9));
        assert!(
            catalog
                .profile("default")
                .iter()
                .any(|model| model.key.id() == "clip-xlmr-b32")
        );
    }

    #[test]
    fn production_models_have_published_sizes_and_digests() {
        let catalog = Catalog::embedded().unwrap();
        let placeholder = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

        for model in catalog
            .models
            .iter()
            .filter(|model| !model.key.id().starts_with("test-tiny-"))
        {
            for file in &model.files {
                assert!(
                    file.size > 1,
                    "{}:{} still has a placeholder size",
                    model.key,
                    file.name
                );
                assert_ne!(
                    file.sha256, placeholder,
                    "{}:{} still has a placeholder digest",
                    model.key, file.name
                );
            }
        }
    }

    #[test]
    fn model_key_rejects_missing_version() {
        let error = "clip-xlmr-b32".parse::<ModelKey>().unwrap_err();

        assert_eq!(error, KeyError::MissingVersion);
        assert_eq!(
            "clip-xlmr-b32@1".parse::<ModelKey>().unwrap().to_string(),
            "clip-xlmr-b32@1"
        );
    }

    #[test]
    fn rejects_noncommercial_licence() {
        let found = errors(vec![entry(
            Task::ImageText,
            "CC-BY-NC-4.0",
            "https://github.com/cedricziel/stube/releases/download/models-2027.1/a.onnx",
        )]);

        assert!(
            found.iter().any(|error| error.contains("licence")),
            "{found:?}"
        );
    }

    #[test]
    fn rejects_unpinned_url() {
        let found = errors(vec![entry(
            Task::ImageText,
            "MIT",
            "https://example.com/main/weights.onnx",
        )]);

        assert!(
            found.iter().any(|error| error.contains("pinned")),
            "{found:?}"
        );
    }

    #[test]
    fn allows_composite_face_licences() {
        let model = entry(
            Task::Face,
            "MIT AND Apache-2.0",
            "https://github.com/cedricziel/stube/releases/download/models-2027.1/a.onnx",
        );

        assert_eq!(errors(vec![model]), Vec::<String>::new());
    }

    #[test]
    fn face_model_needs_index_name() {
        let mut model = entry(
            Task::Face,
            "MIT",
            "https://github.com/cedricziel/stube/releases/download/models-2027.1/a.onnx",
        );
        model.index_name = None;

        let found = errors(vec![model]);

        assert!(
            found.iter().any(|error| error.contains("HNSW index")),
            "{found:?}"
        );
    }

    #[test]
    fn image_text_max_distance_must_be_finite_and_in_cosine_range() {
        for max_distance in [
            None,
            Some(f32::NAN),
            Some(f32::INFINITY),
            Some(-0.1),
            Some(2.1),
        ] {
            let mut model = entry(
                Task::ImageText,
                "MIT",
                "https://github.com/cedricziel/stube/releases/download/models-2027.1/a.onnx",
            );
            model.max_distance = max_distance;

            let found = errors(vec![model]);

            assert!(
                found.iter().any(|error| error.contains("max_distance")),
                "{found:?}"
            );
        }

        let mut face = entry(
            Task::Face,
            "MIT",
            "https://github.com/cedricziel/stube/releases/download/models-2027.1/a.onnx",
        );
        face.max_distance = Some(0.9);
        let found = errors(vec![face]);

        assert!(
            found.iter().any(|error| error.contains("max_distance")),
            "{found:?}"
        );
    }
}

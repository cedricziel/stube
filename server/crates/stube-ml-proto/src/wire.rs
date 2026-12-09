//! The worker's wire types (photo-intelligence design D3): one type per JSON route body,
//! and the problem slugs the worker answers with.

use serde::{Deserialize, Serialize};

use crate::catalog::{ModelKey, Task};

/// The worker API version reported by `/v1/info`.
pub const API_VERSION: u32 = 1;

/// The namespace the worker's problem types live in.
pub const PROBLEM_NAMESPACE: &str = "urn:stube:problem:ml-worker:";

/// A worker problem type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerProblem {
    /// The request carried no valid bearer token.
    Unauthenticated,
    /// A field of the request is invalid.
    Validation,
    /// The model is unknown or not installed.
    ModelUnavailable,
    /// More images than `max_batch` were sent.
    BatchTooLarge,
    /// The request body or one image is too large.
    PayloadTooLarge,
    /// The worker queue is full.
    Overloaded,
    /// Loading the model would exceed `max_memory`.
    MemoryLimit,
    /// A configured model is not installed.
    ModelsMissing,
    /// The models are still loading.
    ModelsLoading,
    /// An installed file does not match its digest.
    ChecksumMismatch,
    /// The worker failed.
    Internal,
}

impl WorkerProblem {
    /// Every problem, for the round-trip test.
    pub const ALL: [Self; 11] = [
        Self::Unauthenticated,
        Self::Validation,
        Self::ModelUnavailable,
        Self::BatchTooLarge,
        Self::PayloadTooLarge,
        Self::Overloaded,
        Self::MemoryLimit,
        Self::ModelsMissing,
        Self::ModelsLoading,
        Self::ChecksumMismatch,
        Self::Internal,
    ];

    /// The slug after [`PROBLEM_NAMESPACE`].
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Unauthenticated => "unauthenticated",
            Self::Validation => "validation",
            Self::ModelUnavailable => "model-unavailable",
            Self::BatchTooLarge => "batch-too-large",
            Self::PayloadTooLarge => "payload-too-large",
            Self::Overloaded => "overloaded",
            Self::MemoryLimit => "memory-limit",
            Self::ModelsMissing => "models-missing",
            Self::ModelsLoading => "models-loading",
            Self::ChecksumMismatch => "checksum-mismatch",
            Self::Internal => "internal",
        }
    }

    /// The full type URI.
    #[must_use]
    pub fn type_uri(self) -> String {
        format!("{PROBLEM_NAMESPACE}{}", self.slug())
    }

    /// The problem a type URI names, if it is the worker's.
    #[must_use]
    pub fn from_type_uri(uri: &str) -> Option<Self> {
        let slug = uri.strip_prefix(PROBLEM_NAMESPACE)?;
        Self::ALL.into_iter().find(|problem| problem.slug() == slug)
    }
}

/// `GET /healthz`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Health {
    /// Always `live`.
    pub status: String,
}

impl Health {
    /// The answer to a healthy probe.
    #[must_use]
    pub fn live() -> Self {
        Self {
            status: "live".to_owned(),
        }
    }
}

impl Default for Health {
    fn default() -> Self {
        Self::live()
    }
}

/// `GET /readyz`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ready {
    /// Always `ready`.
    pub status: String,
}

impl Ready {
    /// The answer once every model is loaded.
    #[must_use]
    pub fn new() -> Self {
        Self {
            status: "ready".to_owned(),
        }
    }
}

impl Default for Ready {
    fn default() -> Self {
        Self::new()
    }
}

/// One installed file's digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileDigest {
    /// The file name inside the model directory.
    pub name: String,
    /// Its SHA-256, lowercase hex.
    pub sha256: String,
}

/// A model file's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModelState {
    /// Not installed.
    Missing,
    /// Installed, still loading.
    Loading,
    /// Verified and available for inference.
    Ready,
    /// Verified, but its runtime sessions are not resident.
    Unloaded,
    /// Installed but its digest does not match.
    ChecksumMismatch,
}

/// `GET /v1/info`: the API version, worker version and file digests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Info {
    /// [`API_VERSION`].
    pub api_version: u32,
    /// The worker's version.
    pub version: String,
    /// Every configured model and its files.
    pub models: Vec<InfoModel>,
}

/// One model in [`Info`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InfoModel {
    /// Its key.
    pub key: ModelKey,
    /// Its files' digests.
    pub files: Vec<FileDigest>,
}

/// `GET /v1/models`: every model with its state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Models {
    /// The models.
    pub models: Vec<ModelStatus>,
}

/// One model's state in [`Models`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelStatus {
    /// Its key.
    pub key: ModelKey,
    /// What it does.
    pub task: Task,
    /// Its embedding dimension.
    pub dimension: usize,
    /// Its SPDX licence.
    pub licence: String,
    /// `cpu`.
    pub device: String,
    /// Whether it is installed and loaded.
    pub state: ModelState,
    /// Its files.
    pub files: Vec<FileDigest>,
}

/// One image's outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ImageResult {
    /// Its embedding.
    Embedding {
        /// The L2-normalised vector.
        embedding: Vec<f32>,
    },
    /// Why it could not be embedded.
    Failed {
        /// The reason.
        error: ImageError,
    },
}

/// Why one image of a batch was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageError {
    /// The bytes are not a decodable image.
    #[serde(rename = "image-invalid")]
    Invalid,
    /// It exceeds 32 MiB or 50 megapixels.
    #[serde(rename = "image-too-large")]
    TooLarge,
    /// Its format is not JPEG, PNG or WebP.
    #[serde(rename = "image-unsupported")]
    Unsupported,
}

/// `POST /v1/image-embeddings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageEmbeddings {
    /// The model that ran.
    pub model: ModelKey,
    /// One result per image, in request order.
    pub results: Vec<ImageResult>,
}

/// `POST /v1/text-embeddings`'s request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextEmbeddingsRequest {
    /// The model to use.
    pub model: ModelKey,
    /// The texts.
    pub texts: Vec<String>,
}

/// `POST /v1/text-embeddings`'s answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextEmbeddings {
    /// The model that ran.
    pub model: ModelKey,
    /// One embedding per text, in request order.
    pub embeddings: Vec<Vec<f32>>,
}

/// One image's faces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FaceResult {
    /// The decoded size and every face.
    Faces {
        /// The decoded width.
        width: u32,
        /// The decoded height.
        height: u32,
        /// The faces found.
        faces: Vec<Face>,
    },
    /// Why the image could not be read.
    Failed {
        /// The reason.
        error: ImageError,
    },
}

/// One detected face.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Face {
    /// The box, normalised to `[0, 1]`.
    #[serde(rename = "box")]
    pub box_: [f32; 4],
    /// Five landmarks, normalised to `[0, 1]`.
    pub landmarks: [[f32; 2]; 5],
    /// The detection score.
    pub score: f32,
    /// The blur-and-pose quality in `[0, 1]`.
    pub quality: f32,
    /// The L2-normalised embedding.
    pub embedding: Vec<f32>,
}

/// `POST /v1/faces`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Faces {
    /// The model that ran.
    pub model: ModelKey,
    /// One result per image, in request order.
    pub results: Vec<FaceResult>,
}

/// The problem body the worker answers with (RFC 9457).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Problem {
    /// Its type URI.
    #[serde(rename = "type")]
    pub type_uri: String,
    /// Its title.
    pub title: String,
    /// Its status.
    pub status: u16,
    /// What went wrong.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The models that are missing, loading or mismatched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<ModelKey>>,
    /// The worker's batch limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_batch: Option<usize>,
}

#[cfg(test)]
mod tests {
    use serde::Serialize;
    use serde::de::DeserializeOwned;
    use serde_json::Value;

    use super::*;

    fn round_trip<T: DeserializeOwned + Serialize>(fixture: &str, name: &str) {
        let expected: Value = serde_json::from_str(fixture).unwrap();
        let typed: T = serde_json::from_value(expected.clone()).unwrap();
        assert_eq!(serde_json::to_value(typed).unwrap(), expected, "{name}");
    }

    #[test]
    fn round_trips_every_route_fixture() {
        round_trip::<Health>(include_str!("../tests/fixtures/wire/health.json"), "health");
        round_trip::<Ready>(include_str!("../tests/fixtures/wire/ready.json"), "ready");
        round_trip::<Info>(include_str!("../tests/fixtures/wire/info.json"), "info");
        round_trip::<Models>(include_str!("../tests/fixtures/wire/models.json"), "models");
        round_trip::<ImageEmbeddings>(
            include_str!("../tests/fixtures/wire/image_embeddings.json"),
            "image embeddings",
        );
        round_trip::<TextEmbeddingsRequest>(
            include_str!("../tests/fixtures/wire/text_embeddings_request.json"),
            "text request",
        );
        round_trip::<TextEmbeddings>(
            include_str!("../tests/fixtures/wire/text_embeddings.json"),
            "text embeddings",
        );
        round_trip::<Faces>(include_str!("../tests/fixtures/wire/faces.json"), "faces");
        round_trip::<Problem>(
            include_str!("../tests/fixtures/wire/problem.json"),
            "problem",
        );
    }

    #[test]
    fn problem_slugs_round_trip() {
        for problem in WorkerProblem::ALL {
            assert_eq!(
                WorkerProblem::from_type_uri(&problem.type_uri()),
                Some(problem)
            );
            assert!(problem.type_uri().starts_with(PROBLEM_NAMESPACE));
        }
        assert_eq!(
            WorkerProblem::from_type_uri("urn:stube:problem:forbidden"),
            None
        );
    }
}

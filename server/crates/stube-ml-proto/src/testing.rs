//! A deterministic worker for tests (photo-intelligence design D17). It runs no model: a
//! picture tagged with a concept and the text that names the concept get the same vector, and
//! any two other inputs get vectors that have nothing to do with each other. A picture has the
//! faces it is tagged with, and each has the vector of its name.

use std::collections::BTreeMap;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, Multipart, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use tokio::sync::{OwnedRwLockWriteGuard, RwLock};

use crate::catalog::{CatalogEntry, ModelKey, Task};
use crate::wire::{
    API_VERSION, Face, FaceResult, Faces, FileDigest, Health, ImageEmbeddings, ImageError,
    ImageResult, Info, InfoModel, Problem, Ready, TextEmbeddings, TextEmbeddingsRequest,
    WorkerProblem,
};

/// The token a [`FakeWorker`] asks for.
pub const TOKEN: &str = "a-synthetic-token-for-the-fake-worker";

const TAG: &[u8] = b"stube-test:concept=\"";
const FACES: &[u8] = b"stube-test:faces=";

/// `picture` that shows `concept`. The tag follows the picture, where decoders do not look.
#[must_use]
pub fn tagged(picture: &[u8], concept: &str) -> Vec<u8> {
    [picture, TAG, concept.as_bytes(), b"\""].concat()
}

/// `picture` with `faces`: the name of each, and x, y, width and height as parts of the picture.
#[must_use]
pub fn with_faces(picture: &[u8], faces: &[(&str, [f32; 4])]) -> Vec<u8> {
    let faces = serde_json::to_vec(faces).unwrap_or_default();
    [picture, FACES, &faces].concat()
}

/// The vector of a picture or text that is about `concept`.
#[must_use]
pub fn concept_vector(concept: &str, dimension: usize) -> Vec<f32> {
    vector(concept.to_lowercase().as_bytes(), dimension)
}

/// A worker on a free port of this computer, which ends when it is dropped.
#[derive(Debug)]
pub struct FakeWorker {
    url: String,
    shared: Arc<Shared>,
    server: tokio::task::JoinHandle<()>,
}

#[derive(Debug)]
struct Shared {
    models: Vec<CatalogEntry>,
    info: Mutex<Info>,
    failure: Mutex<Option<WorkerProblem>>,
    breaking: Mutex<Option<Breaking>>,
    down_until: Mutex<Option<Instant>>,
    reads_nothing: AtomicBool,
    requests: Mutex<BTreeMap<String, usize>>,
    batches: Mutex<Vec<usize>>,
    gate: Arc<RwLock<()>>,
}

/// The pictures a worker breaks at, by how they end, and how long it is away each time.
#[derive(Debug)]
struct Breaking {
    tag: Vec<u8>,
    away: Vec<Duration>,
}

impl FakeWorker {
    /// Starts a worker that serves `model`.
    ///
    /// # Errors
    ///
    /// No port is free.
    pub async fn start(model: &CatalogEntry) -> io::Result<Self> {
        Self::start_with(vec![model.clone()]).await
    }

    /// Starts a worker that serves all of `models`.
    ///
    /// # Errors
    ///
    /// No port is free.
    pub async fn start_with(models: Vec<CatalogEntry>) -> io::Result<Self> {
        let known = models.iter().map(|model| {
            let files = model.files.iter().map(|file| FileDigest {
                name: file.name.clone(),
                sha256: file.sha256.clone(),
            });
            InfoModel {
                key: model.key.clone(),
                files: files.collect(),
            }
        });
        let shared = Arc::new(Shared {
            info: Mutex::new(Info {
                api_version: API_VERSION,
                version: "test".to_owned(),
                models: known.collect(),
            }),
            models,
            failure: Mutex::default(),
            breaking: Mutex::default(),
            down_until: Mutex::default(),
            reads_nothing: AtomicBool::default(),
            requests: Mutex::default(),
            batches: Mutex::default(),
            gate: Arc::default(),
        });
        let router = Router::new()
            .route("/v1/info", get(info))
            .route("/v1/image-embeddings", post(image_embeddings))
            .route("/v1/faces", post(faces))
            .route("/v1/text-embeddings", post(text_embeddings))
            .route("/readyz", get(|| async { Json(Ready::new()) }))
            .route("/healthz", get(|| async { Json(Health::live()) }))
            .layer(DefaultBodyLimit::disable())
            .layer(axum::middleware::from_fn_with_state(
                Arc::clone(&shared),
                admit,
            ))
            .with_state(Arc::clone(&shared));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Ok(Self {
            url,
            shared,
            server,
        })
    }

    /// Its address.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Changes what `/v1/info` answers.
    pub fn change_info(&self, change: impl FnOnce(&mut Info)) {
        change(&mut lock(&self.shared.info));
    }

    /// Answers every request but `/healthz` with `problem`, or as usual again.
    pub fn fail_with(&self, problem: Option<WorkerProblem>) {
        *lock(&self.shared.failure) = problem;
    }

    /// Answers a call that brings a picture of `concept`, or any picture when that is empty,
    /// with an error. Then it is away, as a worker that starts again: the first time as long
    /// as `away` says first, and so on; the last one stays.
    pub fn break_at(&self, concept: &str, away: &[Duration]) {
        let tag = match concept {
            "" => Vec::new(),
            concept => tagged(&[], concept),
        };
        let away = away.iter().rev().copied().collect();
        *lock(&self.shared.breaking) = Some(Breaking { tag, away });
    }

    /// Calls every picture invalid from now on, and answers otherwise as usual.
    pub fn read_nothing(&self) {
        self.shared.reads_nothing.store(true, Ordering::SeqCst);
    }

    /// How often `path` was asked for.
    #[must_use]
    pub fn requests(&self, path: &str) -> usize {
        lock(&self.shared.requests).get(path).copied().unwrap_or(0)
    }

    /// How many pictures each call brought, in order.
    #[must_use]
    pub fn batches(&self) -> Vec<usize> {
        lock(&self.shared.batches).clone()
    }

    /// Keeps calls that bring pictures waiting, after they were counted, until the returned
    /// guard is dropped.
    pub async fn hold(&self) -> OwnedRwLockWriteGuard<()> {
        Arc::clone(&self.shared.gate).write_owned().await
    }
}

impl Shared {
    fn leave(&self) {
        let away = lock(&self.breaking).as_mut().and_then(|breaking| {
            if breaking.away.len() > 1 {
                breaking.away.pop()
            } else {
                breaking.away.first().copied()
            }
        });
        *lock(&self.down_until) = away.map(|away| Instant::now() + away);
    }
}

impl Drop for FakeWorker {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Counts the request and checks its token, as the real worker does.
async fn admit(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    let authorized = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        == Some(TOKEN);
    *lock(&shared.requests).entry(path.clone()).or_default() += 1;
    if path.starts_with("/v1/") && !authorized {
        return refuse(WorkerProblem::Unauthenticated);
    }
    let is_down = lock(&shared.down_until).is_some_and(|until| Instant::now() < until);
    let failure = is_down
        .then_some(WorkerProblem::ModelsLoading)
        .or(*lock(&shared.failure));
    match failure {
        Some(problem) if path != "/healthz" => refuse(problem),
        _ => next.run(request).await,
    }
}

fn refuse(problem: WorkerProblem) -> Response {
    let status = match problem {
        WorkerProblem::Unauthenticated => StatusCode::UNAUTHORIZED,
        WorkerProblem::Validation => StatusCode::BAD_REQUEST,
        WorkerProblem::ModelUnavailable => StatusCode::NOT_FOUND,
        WorkerProblem::BatchTooLarge | WorkerProblem::PayloadTooLarge => {
            StatusCode::PAYLOAD_TOO_LARGE
        }
        WorkerProblem::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        WorkerProblem::Overloaded
        | WorkerProblem::MemoryLimit
        | WorkerProblem::ModelsMissing
        | WorkerProblem::ModelsLoading
        | WorkerProblem::ChecksumMismatch => StatusCode::SERVICE_UNAVAILABLE,
    };
    let body = Problem {
        type_uri: problem.type_uri(),
        title: problem.slug().to_owned(),
        status: status.as_u16(),
        detail: None,
        models: None,
        max_batch: None,
    };
    (status, Json(body)).into_response()
}

async fn info(State(shared): State<Arc<Shared>>) -> Json<Info> {
    Json(lock(&shared.info).clone())
}

/// Answers a call that brings pictures for a model of `task` with one result of `read` each,
/// put together by `answer`.
async fn pictures<T, A: serde::Serialize>(
    shared: &Shared,
    mut form: Multipart,
    task: Task,
    read: impl Fn(Option<&[u8]>, usize) -> T,
    answer: impl FnOnce(ModelKey, Vec<T>) -> A,
) -> Response {
    let mut pictures = Vec::new();
    let mut asked = None;
    loop {
        let field = match form.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(_) => return refuse(WorkerProblem::Validation),
        };
        let is_model = field.name() == Some("model");
        let Ok(bytes) = field.bytes().await else {
            return refuse(WorkerProblem::Validation);
        };
        if is_model {
            asked = Some(String::from_utf8_lossy(&bytes).into_owned());
        } else {
            pictures.push(bytes);
        }
    }
    lock(&shared.batches).push(pictures.len());
    let breaks = lock(&shared.breaking).as_ref().is_some_and(|breaking| {
        let mut pictures = pictures.iter();
        pictures.any(|picture| picture.ends_with(&breaking.tag))
    });
    let _open = shared.gate.read().await;
    if breaks {
        shared.leave();
        return refuse(WorkerProblem::Internal);
    }
    let mut models = shared.models.iter().filter(|model| model.task == task);
    let Some(model) = models.find(|model| asked == Some(model.key.to_string())) else {
        return refuse(WorkerProblem::ModelUnavailable);
    };
    let reads_nothing = shared.reads_nothing.load(Ordering::SeqCst);
    let known: [&[u8]; 3] = [b"\xff\xd8\xff", b"\x89PNG", b"RIFF"];
    let results = pictures.iter().map(|picture| {
        let is_picture = !reads_nothing && known.iter().any(|magic| picture.starts_with(magic));
        read(is_picture.then_some(&picture[..]), model.dimension)
    });
    Json(answer(model.key.clone(), results.collect())).into_response()
}

async fn image_embeddings(State(shared): State<Arc<Shared>>, form: Multipart) -> Response {
    let answer = |model, results| ImageEmbeddings { model, results };
    pictures(&shared, form, Task::ImageText, embed, answer).await
}

async fn faces(State(shared): State<Arc<Shared>>, form: Multipart) -> Response {
    let answer = |model, results| Faces { model, results };
    pictures(&shared, form, Task::Face, find_faces, answer).await
}

async fn text_embeddings(
    State(shared): State<Arc<Shared>>,
    Json(request): Json<TextEmbeddingsRequest>,
) -> Response {
    let mut models = shared.models.iter();
    let Some(model) = models.find(|model| model.key == request.model) else {
        return refuse(WorkerProblem::ModelUnavailable);
    };
    let dimension = model.dimension;
    let texts = request.texts.iter();
    Json(TextEmbeddings {
        model: request.model,
        embeddings: texts.map(|text| concept_vector(text, dimension)).collect(),
    })
    .into_response()
}

/// `None` stands for what is no picture, here and in [`find_faces`].
fn embed(picture: Option<&[u8]>, dimension: usize) -> ImageResult {
    let Some(picture) = picture else {
        let error = ImageError::Invalid;
        return ImageResult::Failed { error };
    };
    let concept = after(picture, TAG)
        .and_then(|rest| rest.split(|byte| *byte == b'"').next())
        .map(String::from_utf8_lossy);
    ImageResult::Embedding {
        embedding: match concept {
            Some(concept) => concept_vector(&concept, dimension),
            None => vector(picture, dimension),
        },
    }
}

fn find_faces(picture: Option<&[u8]>, dimension: usize) -> FaceResult {
    let Some(picture) = picture else {
        let error = ImageError::Invalid;
        return FaceResult::Failed { error };
    };
    let tagged: Vec<(String, [f32; 4])> = after(picture, FACES)
        .and_then(|faces| serde_json::from_slice(faces).ok())
        .unwrap_or_default();
    let faces = tagged.into_iter().map(|(name, at)| Face {
        box_: at,
        landmarks: [[at[0], at[1]]; 5],
        score: 0.95,
        quality: 0.5,
        embedding: concept_vector(&name, dimension),
    });
    FaceResult::Faces {
        width: 1440,
        height: 1080,
        faces: faces.collect(),
    }
}

fn after<'a>(picture: &'a [u8], tag: &[u8]) -> Option<&'a [u8]> {
    let at = picture.windows(tag.len()).position(|part| part == tag)?;
    picture.get(at + tag.len()..)
}

/// A unit vector that depends on every byte of `seed`: FNV-1a, then `SplitMix64` per value.
fn vector(seed: &[u8], dimension: usize) -> Vec<f32> {
    let mut state = seed.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let values: Vec<f32> = (0..dimension)
        .map(|_| {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut mixed = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            let [high, low, ..] = (mixed ^ (mixed >> 31)).to_be_bytes();
            f32::from(u16::from_be_bytes([high, low])) / f32::from(u16::MAX) - 0.5
        })
        .collect();
    let length = values.iter().map(|value| value * value).sum::<f32>().sqrt();
    values.iter().map(|value| value / length).collect()
}

//! ONNX Runtime image and text towers for image-text catalog entries.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::{Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use ort::session::Session;
use ort::value::Tensor;
use stube_ml_proto::catalog::{CatalogEntry, CropMode, ModelKey, ResizeMode, Task};
use tokenizers::{PaddingParams, PaddingStrategy, Tokenizer, TruncationParams};

use crate::batch::{BatchError, BatchQueue};
use crate::preprocess::{
    CropMode as DecodeCrop, ImageError, PreprocessConfig, ResizeMode as DecodeResize,
    decode_and_preprocess,
};
use crate::state::ModelSet;

type ImageQueue = BatchQueue<Bytes, Vec<f32>, InferenceError>;
type TextQueue = BatchQueue<String, Vec<f32>, InferenceError>;
type FaceOutput = (u32, u32, Vec<stube_ml_proto::wire::Face>);
type FaceQueue = BatchQueue<Bytes, FaceOutput, crate::faces::FaceError>;

#[derive(Clone, Copy)]
struct InferencePolicy {
    threads: usize,
    max_batch: usize,
    max_queue: usize,
    batch_wait: Duration,
    max_memory_mib: u64,
    idle_unload: Duration,
    keep_text_warm: bool,
}

/// A loaded image-text model.
struct ImageTextModel {
    visual: Mutex<Option<Session>>,
    visual_path: PathBuf,
    textual: Mutex<Session>,
    tokenizer: Tokenizer,
    input: u32,
    context_length: usize,
    dimension: usize,
    preprocess: PreprocessConfig,
    image_input: String,
    image_output: String,
    text_inputs: Vec<String>,
    text_output: String,
    lowercase: bool,
    attend_padding: bool,
}

/// Loaded model sessions, keyed by their complete catalog key.
pub struct InferenceSet {
    models: RwLock<BTreeMap<ModelKey, Arc<ImageTextModel>>>,
    image_queues: RwLock<BTreeMap<ModelKey, ImageQueue>>,
    text_queues: RwLock<BTreeMap<ModelKey, TextQueue>>,
    face_queues: RwLock<BTreeMap<ModelKey, FaceQueue>>,
    max_batch: usize,
    memory: crate::memory::MemoryManager,
    faces: Arc<RwLock<crate::faces::InferenceSet>>,
    entries: BTreeMap<ModelKey, CatalogEntry>,
    model_dir: PathBuf,
    policy: InferencePolicy,
    lifecycle: Mutex<()>,
}

impl std::fmt::Debug for InferenceSet {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InferenceSet")
            .field(
                "models",
                &self
                    .models
                    .read()
                    .unwrap_or_else(PoisonError::into_inner)
                    .keys(),
            )
            .field("faces", &self.faces)
            .finish_non_exhaustive()
    }
}

impl InferenceSet {
    /// Loads every selected image-text model whose files passed startup verification.
    ///
    /// Returns model-specific load failures so callers can keep other verified models ready.
    #[must_use]
    pub fn load(entries: &[&CatalogEntry], model_dir: &Path) -> (Self, Vec<(ModelKey, String)>) {
        Self::load_with_limits(entries, model_dir, 16, 64, Duration::from_millis(20))
    }

    /// Loads models with the configured image batch and queue limits.
    #[must_use]
    pub fn load_with_limits(
        entries: &[&CatalogEntry],
        model_dir: &Path,
        max_batch: usize,
        max_queue: usize,
        batch_wait: Duration,
    ) -> (Self, Vec<(ModelKey, String)>) {
        Self::load_with_policy(
            entries,
            model_dir,
            InferencePolicy {
                threads: crate::config::Config::default().threads,
                max_batch,
                max_queue,
                batch_wait,
                max_memory_mib: 2048,
                idle_unload: Duration::from_secs(15 * 60),
                keep_text_warm: true,
            },
        )
    }

    /// Loads models with all runtime and memory limits from configuration.
    #[must_use]
    pub fn load_with_config(
        entries: &[&CatalogEntry],
        model_dir: &Path,
        config: &crate::config::Config,
    ) -> (Self, Vec<(ModelKey, String)>) {
        Self::load_with_policy(
            entries,
            model_dir,
            InferencePolicy {
                threads: config.threads,
                max_batch: config.max_batch,
                max_queue: config.max_queue,
                batch_wait: config.batch_wait,
                max_memory_mib: config.max_memory_mib,
                idle_unload: config.idle_unload,
                keep_text_warm: config.keep_text_warm,
            },
        )
    }

    fn load_with_policy(
        entries: &[&CatalogEntry],
        model_dir: &Path,
        policy: InferencePolicy,
    ) -> (Self, Vec<(ModelKey, String)>) {
        let memory = crate::memory::MemoryManager::new(
            policy.max_memory_mib,
            policy.idle_unload,
            policy.keep_text_warm,
        );
        let now = Instant::now();
        let mut models = BTreeMap::new();
        let mut errors = Vec::new();
        let mut eligible: Vec<&CatalogEntry> = Vec::new();
        for entry in entries {
            match memory.load(
                entry.key.clone(),
                entry.task,
                entry.memory_estimate_mib,
                now,
            ) {
                Ok(evicted) => {
                    for evicted_key in evicted {
                        eligible.retain(|loaded| loaded.key != evicted_key);
                        errors.push((evicted_key, "memory-limit".to_owned()));
                    }
                    eligible.push(*entry);
                }
                Err(crate::memory::MemoryError::MemoryLimit) => {
                    errors.push((entry.key.clone(), "memory-limit".to_owned()));
                }
            }
        }
        for entry in eligible
            .iter()
            .filter(|entry| entry.task == Task::ImageText)
        {
            let result = load_model(entry, model_dir, policy.threads);
            match result {
                Ok(model) => {
                    models.insert(entry.key.clone(), Arc::new(model));
                }
                Err(error) => {
                    memory.unload(&entry.key);
                    errors.push((entry.key.clone(), error.to_string()));
                }
            }
        }
        let image_queues: BTreeMap<_, _> = models
            .iter()
            .map(|(key, model)| (key.clone(), make_image_queue(model, policy)))
            .collect();
        let text_queues: BTreeMap<_, _> = models
            .iter()
            .map(|(key, model)| (key.clone(), make_text_queue(model, policy)))
            .collect();
        let (faces, face_errors) =
            crate::faces::InferenceSet::load(&eligible, model_dir, policy.threads);
        for (key, _) in &face_errors {
            memory.unload(key);
        }
        errors.extend(face_errors);
        let faces = Arc::new(RwLock::new(faces));
        let face_queues = eligible
            .iter()
            .filter(|entry| {
                entry.task == Task::Face
                    && faces
                        .read()
                        .unwrap_or_else(PoisonError::into_inner)
                        .contains(&entry.key)
            })
            .map(|entry| {
                (
                    entry.key.clone(),
                    make_face_queue(Arc::clone(&faces), entry.key.clone(), policy),
                )
            })
            .collect();
        (
            Self {
                models: RwLock::new(models),
                image_queues: RwLock::new(image_queues),
                text_queues: RwLock::new(text_queues),
                face_queues: RwLock::new(face_queues),
                max_batch: policy.max_batch,
                memory,
                faces,
                entries: entries
                    .iter()
                    .map(|entry| (entry.key.clone(), (*entry).clone()))
                    .collect(),
                model_dir: model_dir.to_owned(),
                policy,
                lifecycle: Mutex::new(()),
            },
            errors,
        )
    }

    /// The configured maximum number of images in an HTTP request.
    #[must_use]
    pub const fn max_batch(&self) -> usize {
        self.max_batch
    }

    /// Runs one image through the selected model.
    ///
    /// # Errors
    ///
    /// Returns an image error or an ONNX/model output error.
    pub fn image(&self, key: &ModelKey, bytes: &[u8]) -> Result<Vec<f32>, InferenceError> {
        let _model_use = self.ensure_loaded(key).map_err(|error| match error {
            EnsureLoadedError::MemoryLimit => InferenceError::MemoryLimit,
            EnsureLoadedError::Unavailable => InferenceError::Unavailable,
        })?;
        let models = self.models.read().unwrap_or_else(PoisonError::into_inner);
        let model = models.get(key).ok_or(InferenceError::Unavailable)?;
        self.ensure_visual_session(key, model)?;
        let image = decode_and_preprocess(bytes, &model.preprocess)?;
        let input = Tensor::from_array((
            [1usize, 3, model.input as usize, model.input as usize],
            image.data,
        ))
        .map_err(|_| InferenceError::Runtime)?;
        let mut visual = model.visual.lock().unwrap_or_else(PoisonError::into_inner);
        let session = visual.as_mut().ok_or(InferenceError::Runtime)?;
        let inputs = vec![(model.image_input.as_str(), input)];
        let outputs = session.run(inputs).map_err(|_| InferenceError::Runtime)?;
        let (_, values) = outputs
            .get(model.image_output.as_str())
            .ok_or(InferenceError::Runtime)?
            .try_extract_tensor::<f32>()
            .map_err(|_| InferenceError::Runtime)?;
        normalize(values, model.dimension)
    }

    /// Batches images with concurrent requests for the same model.
    ///
    /// # Errors
    ///
    /// Returns [`BatchError::Overloaded`] when the queue is full,
    /// [`BatchError::BatchTooLarge`] when `images` exceeds the batch limit, or
    /// [`BatchError::Closed`] when no queue is available for the model.
    pub async fn images(
        &self,
        key: &ModelKey,
        images: Vec<Bytes>,
    ) -> Result<Vec<Result<Vec<f32>, InferenceError>>, BatchError> {
        if images.len() > self.max_batch {
            return Err(BatchError::BatchTooLarge);
        }
        if images.is_empty() {
            return Ok(Vec::new());
        }
        let _model_use = self.ensure_loaded(key).map_err(|error| match error {
            EnsureLoadedError::MemoryLimit => BatchError::MemoryLimit,
            EnsureLoadedError::Unavailable => BatchError::Closed,
        })?;
        let model = self
            .models
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
            .ok_or(BatchError::Closed)?;
        self.ensure_visual_session(key, &model)
            .map_err(|_| BatchError::Closed)?;
        let queue = self
            .image_queues
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
            .ok_or(BatchError::Closed)?;
        queue.submit(images).await
    }

    fn ensure_visual_session(
        &self,
        key: &ModelKey,
        model: &ImageTextModel,
    ) -> Result<(), InferenceError> {
        let mut visual = model.visual.lock().unwrap_or_else(PoisonError::into_inner);
        if visual.is_none() {
            let (session, input, output) = load_visual(&model.visual_path, self.policy.threads)?;
            if input != model.image_input || output != model.image_output {
                return Err(InferenceError::Runtime);
            }
            *visual = Some(session);
            self.memory.visual_loaded(key);
        }
        Ok(())
    }

    /// Whether the model currently has all sessions required for inference resident.
    #[must_use]
    pub fn is_loaded(&self, key: &ModelKey) -> bool {
        if !self.memory.loaded_keys().contains(key) {
            return false;
        }
        match self.entries.get(key).map(|entry| entry.task) {
            Some(Task::ImageText) => self
                .models
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .get(key)
                .is_some_and(|model| {
                    model
                        .visual
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .is_some()
                }),
            Some(Task::Face) => self
                .faces
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .contains(key),
            None => false,
        }
    }

    /// Drops sessions for idle models and returns the unloaded keys.
    pub fn unload_idle(&self, now: Instant) -> Vec<ModelKey> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut unloaded_sessions = Vec::new();
        if let Some(key) = self.memory.unload_idle_visual(now)
            && let Some(model) = self
                .models
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&key)
        {
            let was_loaded = model
                .visual
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
                .is_some();
            if was_loaded {
                unloaded_sessions.push(key);
            }
        }
        let fully_unloaded = self.memory.unload_idle(now);
        self.unload_sessions(&fully_unloaded);
        unloaded_sessions.extend(fully_unloaded);
        unloaded_sessions
    }

    /// Batches text requests through a queue separate from image inference.
    ///
    /// # Errors
    ///
    /// Returns [`BatchError::Overloaded`] when the queue is full,
    /// [`BatchError::BatchTooLarge`] when `texts` exceeds the batch limit, or
    /// [`BatchError::Closed`] when no queue is available for the model.
    pub async fn texts(
        &self,
        key: &ModelKey,
        texts: &[String],
    ) -> Result<Vec<Result<Vec<f32>, InferenceError>>, BatchError> {
        let _model_use = self.ensure_loaded(key).map_err(|error| match error {
            EnsureLoadedError::MemoryLimit => BatchError::MemoryLimit,
            EnsureLoadedError::Unavailable => BatchError::Closed,
        })?;
        let queue = self
            .text_queues
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
            .ok_or(BatchError::Closed)?;
        queue.submit(texts.to_vec()).await
    }

    /// Detects and embeds faces in images using the selected face model.
    ///
    /// # Errors
    ///
    /// Returns [`BatchError::Overloaded`] when the queue is full,
    /// [`BatchError::BatchTooLarge`] when `images` exceeds the batch limit,
    /// [`BatchError::MemoryLimit`] when the model cannot fit in memory, or
    /// [`BatchError::Closed`] when no queue is available for the model.
    pub async fn face_images(
        &self,
        key: &ModelKey,
        images: Vec<Bytes>,
    ) -> Result<
        Vec<Result<(u32, u32, Vec<stube_ml_proto::wire::Face>), crate::faces::FaceError>>,
        BatchError,
    > {
        let _model_use = self.ensure_loaded(key).map_err(|error| match error {
            EnsureLoadedError::MemoryLimit => BatchError::MemoryLimit,
            EnsureLoadedError::Unavailable => BatchError::Closed,
        })?;
        let queue = self
            .face_queues
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
            .ok_or(BatchError::Closed)?;
        queue.submit(images).await
    }

    fn ensure_loaded(&self, key: &ModelKey) -> Result<ModelUse<'_>, EnsureLoadedError> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let entry = self
            .entries
            .get(key)
            .ok_or(EnsureLoadedError::Unavailable)?;
        let loaded = match entry.task {
            Task::ImageText => self
                .models
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .contains_key(key),
            Task::Face => self
                .faces
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .contains(key),
        };
        if loaded && self.memory.begin_use(key, Instant::now()) {
            return Ok(ModelUse {
                memory: &self.memory,
                key: key.clone(),
            });
        }

        let now = Instant::now();
        let evicted = self
            .memory
            .load(key.clone(), entry.task, entry.memory_estimate_mib, now)
            .map_err(|_| EnsureLoadedError::MemoryLimit)?;
        self.unload_sessions(&evicted);

        let result = match entry.task {
            Task::ImageText => {
                load_model(entry, &self.model_dir, self.policy.threads).map(|model| {
                    let model = Arc::new(model);
                    self.image_queues
                        .write()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(key.clone(), make_image_queue(&model, self.policy));
                    self.text_queues
                        .write()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(key.clone(), make_text_queue(&model, self.policy));
                    self.models
                        .write()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(key.clone(), model);
                })
            }
            Task::Face => {
                let result = self
                    .faces
                    .write()
                    .unwrap_or_else(PoisonError::into_inner)
                    .load_one(entry, &self.model_dir, self.policy.threads)
                    .map_err(|_| InferenceError::Runtime);
                if result.is_ok() {
                    self.face_queues
                        .write()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(
                            key.clone(),
                            make_face_queue(Arc::clone(&self.faces), key.clone(), self.policy),
                        );
                }
                result
            }
        };
        if result.is_err() {
            self.memory.unload(key);
            return Err(EnsureLoadedError::Unavailable);
        }
        if !self.memory.begin_use(key, Instant::now()) {
            self.memory.unload(key);
            return Err(EnsureLoadedError::Unavailable);
        }
        Ok(ModelUse {
            memory: &self.memory,
            key: key.clone(),
        })
    }

    fn unload_sessions(&self, keys: &[ModelKey]) {
        let mut image_queues = self
            .image_queues
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let mut text_queues = self
            .text_queues
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let mut face_queues = self
            .face_queues
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let mut models = self.models.write().unwrap_or_else(PoisonError::into_inner);
        let mut faces = self.faces.write().unwrap_or_else(PoisonError::into_inner);
        for key in keys {
            image_queues.remove(key);
            text_queues.remove(key);
            face_queues.remove(key);
            models.remove(key);
            faces.unload(key);
        }
    }
}

#[derive(Clone, Copy)]
enum EnsureLoadedError {
    MemoryLimit,
    Unavailable,
}

struct ModelUse<'a> {
    memory: &'a crate::memory::MemoryManager,
    key: ModelKey,
}

impl Drop for ModelUse<'_> {
    fn drop(&mut self) {
        self.memory.end_use(&self.key, Instant::now());
    }
}

fn load_model(
    entry: &CatalogEntry,
    model_dir: &Path,
    threads: usize,
) -> Result<ImageTextModel, InferenceError> {
    let visual_path = ModelSet::model_file(model_dir, &entry.key, "visual.onnx");
    let text_path = ModelSet::model_file(model_dir, &entry.key, "textual.onnx");
    let tokenizer_path = ModelSet::model_file(model_dir, &entry.key, "tokenizer.json");
    let (visual, image_input, image_output) = load_visual(&visual_path, threads)?;
    let textual = crate::session::open(text_path, threads).map_err(|_| InferenceError::Runtime)?;
    let tokenizer = Tokenizer::from_file(tokenizer_path).map_err(|_| InferenceError::Tokenizer)?;
    let context_length = entry.context_length.ok_or(InferenceError::Catalog)?;
    let tokenizer = fixed_length(tokenizer, context_length)?;
    let text_inputs: Vec<String> = textual
        .inputs()
        .iter()
        .map(|input| input.name().to_owned())
        .collect();
    let text_output = textual
        .outputs()
        .first()
        .ok_or(InferenceError::Runtime)?
        .name()
        .to_owned();
    if text_inputs.is_empty()
        || !text_inputs.iter().any(|name| name == "input_ids")
        || text_inputs
            .iter()
            .any(|name| !matches!(name.as_str(), "input_ids" | "attention_mask"))
    {
        return Err(InferenceError::Runtime);
    }
    let resize = match entry.resize.ok_or(InferenceError::Catalog)? {
        ResizeMode::Exact => DecodeResize::Exact,
        ResizeMode::ShortestEdge => DecodeResize::ShortestEdge,
    };
    let crop = match entry.crop.ok_or(InferenceError::Catalog)? {
        CropMode::Center => DecodeCrop::Center,
        CropMode::None => DecodeCrop::None,
    };
    let mean = entry.mean.ok_or(InferenceError::Catalog)?;
    let std = entry.std.ok_or(InferenceError::Catalog)?;
    Ok(ImageTextModel {
        visual: Mutex::new(Some(visual)),
        visual_path,
        textual: Mutex::new(textual),
        tokenizer,
        input: entry.input,
        context_length,
        dimension: entry.dimension,
        preprocess: PreprocessConfig {
            input: entry.input,
            resize,
            crop,
            mean,
            std,
        },
        image_input,
        image_output,
        text_inputs,
        text_output,
        lowercase: entry.lowercase,
        attend_padding: entry.attend_padding,
    })
}

/// The tokenizer, set to return exactly `length` tokens.
///
/// The padding token is the one the model was trained with, so it comes from the tokenizer
/// file: its padding section, or its `<pad>` token. Text filled with another token still gives
/// a vector, but one that finds the wrong photos.
fn fixed_length(mut tokenizer: Tokenizer, length: usize) -> Result<Tokenizer, InferenceError> {
    let (pad_id, pad_token) = match tokenizer.get_padding() {
        Some(padding) => (padding.pad_id, padding.pad_token.clone()),
        None => (
            tokenizer
                .token_to_id("<pad>")
                .ok_or(InferenceError::Padding)?,
            "<pad>".to_owned(),
        ),
    };
    tokenizer
        .with_truncation(Some(TruncationParams {
            max_length: length,
            ..TruncationParams::default()
        }))
        .map_err(|_| InferenceError::Tokenizer)?
        .with_padding(Some(PaddingParams {
            strategy: PaddingStrategy::Fixed(length),
            pad_id,
            pad_token,
            ..PaddingParams::default()
        }));
    Ok(tokenizer)
}

/// The token ids of `text` and which of them the model may look at.
fn tokenize(
    tokenizer: &Tokenizer,
    text: &str,
    lowercase: bool,
    attend_padding: bool,
) -> Result<(Vec<i64>, Vec<i64>), InferenceError> {
    let lowered = lowercase.then(|| text.to_lowercase());
    let encoding = tokenizer
        .encode(lowered.as_deref().unwrap_or(text), true)
        .map_err(|_| InferenceError::Tokenizer)?;
    let ids: Vec<i64> = encoding.get_ids().iter().map(|id| i64::from(*id)).collect();
    let mask = if attend_padding {
        vec![1; ids.len()]
    } else {
        encoding
            .get_attention_mask()
            .iter()
            .map(|value| i64::from(*value))
            .collect()
    };
    Ok((ids, mask))
}

fn load_visual(path: &Path, threads: usize) -> Result<(Session, String, String), InferenceError> {
    let visual = crate::session::open(path, threads).map_err(|_| InferenceError::Runtime)?;
    let input = visual
        .inputs()
        .first()
        .ok_or(InferenceError::Runtime)?
        .name()
        .to_owned();
    let output = visual
        .outputs()
        .first()
        .ok_or(InferenceError::Runtime)?
        .name()
        .to_owned();
    Ok((visual, input, output))
}

fn make_image_queue(model: &Arc<ImageTextModel>, policy: InferencePolicy) -> ImageQueue {
    let model = Arc::clone(model);
    BatchQueue::new(
        policy.max_batch,
        policy.max_queue,
        policy.batch_wait,
        move |images: Vec<Bytes>| {
            let model = Arc::clone(&model);
            async move { infer_image_batch(&model, &images) }
        },
    )
}

fn make_text_queue(model: &Arc<ImageTextModel>, policy: InferencePolicy) -> TextQueue {
    let model = Arc::clone(model);
    BatchQueue::new(
        32,
        policy.max_queue,
        Duration::from_millis(5),
        move |texts: Vec<String>| {
            let model = Arc::clone(&model);
            async move { infer_text_batch(&model, &texts) }
        },
    )
}

fn make_face_queue(
    faces: Arc<RwLock<crate::faces::InferenceSet>>,
    key: ModelKey,
    policy: InferencePolicy,
) -> FaceQueue {
    BatchQueue::new(
        policy.max_batch,
        policy.max_queue,
        policy.batch_wait,
        move |images: Vec<Bytes>| {
            let faces = Arc::clone(&faces);
            let key = key.clone();
            async move {
                let count = images.len();
                tokio::task::spawn_blocking(move || {
                    let faces = faces.read().unwrap_or_else(PoisonError::into_inner);
                    images
                        .into_iter()
                        .map(|bytes| faces.faces(&key, &bytes))
                        .collect()
                })
                .await
                .unwrap_or_else(|_| {
                    std::iter::repeat_with(|| {
                        Err(crate::faces::FaceError::Runtime("face inference task"))
                    })
                    .take(count)
                    .collect()
                })
            }
        },
    )
}

fn infer_text_batch(
    model: &ImageTextModel,
    texts: &[String],
) -> Vec<Result<Vec<f32>, InferenceError>> {
    // One run per text: the towers are quantised with one scale per run, so a text in a batch
    // would get a vector that depends on its neighbours.
    texts.iter().map(|text| embed_text(model, text)).collect()
}

fn embed_text(model: &ImageTextModel, text: &str) -> Result<Vec<f32>, InferenceError> {
    let (ids, attention) = tokenize(
        &model.tokenizer,
        text,
        model.lowercase,
        model.attend_padding,
    )?;
    let input = Tensor::from_array(([1, model.context_length], ids))
        .map_err(|_| InferenceError::Runtime)?;
    let mut session = model.textual.lock().unwrap_or_else(PoisonError::into_inner);
    let mask = Tensor::from_array(([1, model.context_length], attention))
        .map_err(|_| InferenceError::Runtime)?;
    let mut inputs = Vec::with_capacity(model.text_inputs.len());
    if let Some(name) = model
        .text_inputs
        .iter()
        .find(|name| name.as_str() == "input_ids")
    {
        inputs.push((name.as_str(), input));
    }
    if let Some(name) = model
        .text_inputs
        .iter()
        .find(|name| name.as_str() == "attention_mask")
    {
        inputs.push((name.as_str(), mask));
    }
    if inputs.len() != model.text_inputs.len() {
        return Err(InferenceError::Runtime);
    }
    let outputs = session.run(inputs).map_err(|_| InferenceError::Runtime)?;
    let (_, values) = outputs
        .get(model.text_output.as_str())
        .ok_or(InferenceError::Runtime)?
        .try_extract_tensor::<f32>()
        .map_err(|_| InferenceError::Runtime)?;
    normalize(values, model.dimension)
}

fn infer_image_batch(
    model: &ImageTextModel,
    images: &[Bytes],
) -> Vec<Result<Vec<f32>, InferenceError>> {
    let mut results: Vec<Option<Result<Vec<f32>, InferenceError>>> =
        (0..images.len()).map(|_| None).collect();
    let mut indices = Vec::new();
    let mut pixels = Vec::new();
    for (index, bytes) in images.iter().enumerate() {
        match decode_and_preprocess(bytes, &model.preprocess) {
            Ok(image) => {
                indices.push(index);
                pixels.extend(image.data);
            }
            Err(error) => results[index] = Some(Err(InferenceError::Image(error))),
        }
    }
    if indices.is_empty() {
        return results
            .into_iter()
            .map(|result| result.unwrap_or(Err(InferenceError::Runtime)))
            .collect();
    }
    let batch_size = indices.len();
    let input = Tensor::from_array((
        [batch_size, 3, model.input as usize, model.input as usize],
        pixels,
    ));
    let values = match input {
        Ok(input) => {
            let mut visual = model.visual.lock().unwrap_or_else(PoisonError::into_inner);
            visual.as_mut().and_then(|session| {
                session
                    .run(vec![(model.image_input.as_str(), input)])
                    .ok()
                    .and_then(|output| {
                        output
                            .get(model.image_output.as_str())
                            .and_then(|value| value.try_extract_tensor::<f32>().ok())
                            .map(|(_, values)| values.to_vec())
                    })
            })
        }
        Err(_) => None,
    };
    if let Some(values) = values.filter(|values| values.len() == batch_size * model.dimension) {
        for (index, vector) in indices
            .into_iter()
            .zip(values.chunks_exact(model.dimension))
        {
            results[index] = Some(normalize(vector, model.dimension));
        }
    } else {
        for index in indices {
            results[index] = Some(Err(InferenceError::Runtime));
        }
    }
    results
        .into_iter()
        .map(|result| result.unwrap_or(Err(InferenceError::Runtime)))
        .collect()
}

fn normalize(values: &[f32], dimension: usize) -> Result<Vec<f32>, InferenceError> {
    if values.len() != dimension || values.iter().any(|value| !value.is_finite()) {
        return Err(InferenceError::Runtime);
    }
    let norm = values.iter().map(|value| value * value).sum::<f32>().sqrt();
    if !norm.is_finite() || norm <= f32::EPSILON {
        return Err(InferenceError::Runtime);
    }
    Ok(values.iter().map(|value| value / norm).collect())
}

/// Why an inference request could not be completed.
#[derive(Debug, Clone, thiserror::Error)]
pub enum InferenceError {
    /// Model is not loaded.
    #[error("model is not loaded")]
    Unavailable,
    /// Model cannot be loaded within the configured memory budget.
    #[error("model exceeds the configured memory limit")]
    MemoryLimit,
    /// Image could not be decoded or prepared.
    #[error(transparent)]
    Image(#[from] ImageError),
    /// ONNX Runtime failed or returned invalid output.
    #[error("model inference failed")]
    Runtime,
    /// Tokenizer could not encode text.
    #[error("model tokenizer failed")]
    Tokenizer,
    /// Tokenizer file names no padding token.
    #[error("model tokenizer names no padding token")]
    Padding,
    /// Required model metadata is absent.
    #[error("image-text model catalog metadata is incomplete")]
    Catalog,
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder as _;

    fn copy_model_file(source_root: &Path, target_root: &Path, key: &ModelKey, name: &str) {
        let source = ModelSet::model_file(source_root, key, name);
        let target = ModelSet::model_file(target_root, key, name);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::copy(source, target).unwrap();
    }

    #[tokio::test]
    async fn idle_unload_keeps_text_session_and_reloads_visual_lazily() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/models");
        let directory = tempfile::tempdir().unwrap();
        let key: ModelKey = "test-tiny-clip@1".parse().unwrap();
        copy_model_file(&source, directory.path(), &key, "visual.onnx");
        copy_model_file(&source, directory.path(), &key, "textual.onnx");
        copy_model_file(&source, directory.path(), &key, "tokenizer.json");
        let catalog = stube_ml_proto::catalog::Catalog::parse(include_str!(
            "../tests/models/test-models.lock"
        ))
        .unwrap();
        let entries = catalog.profile("test");
        let entries: Vec<_> = entries
            .into_iter()
            .filter(|entry| entry.task == Task::ImageText)
            .collect();
        let (inference, errors) = InferenceSet::load(&entries, directory.path());
        assert!(errors.is_empty(), "{errors:?}");

        assert_eq!(
            inference.unload_idle(Instant::now() + Duration::from_secs(16 * 60)),
            vec![key.clone()]
        );
        std::fs::remove_file(ModelSet::model_file(directory.path(), &key, "visual.onnx")).unwrap();
        std::fs::remove_file(ModelSet::model_file(directory.path(), &key, "textual.onnx")).unwrap();

        assert!(
            inference
                .texts(&key, &["warm text query".to_owned()])
                .await
                .unwrap()[0]
                .is_ok()
        );
        let pixels = image::RgbImage::from_pixel(32, 32, image::Rgb([255, 0, 0]));
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(&pixels, 32, 32, image::ExtendedColorType::Rgb8)
            .unwrap();
        assert!(matches!(
            inference
                .images(&key, vec![Bytes::from(bytes.clone())])
                .await,
            Err(BatchError::Closed)
        ));
        copy_model_file(&source, directory.path(), &key, "visual.onnx");
        assert!(
            inference
                .images(&key, vec![Bytes::from(bytes)])
                .await
                .unwrap()[0]
                .is_ok()
        );
    }

    /// A word tokenizer whose start token is 0 and whose padding token is 1, as in
    /// `clip-xlmr-b32@1`. Its file has no padding section either.
    fn start_is_zero_tokenizer(padding_token: &str) -> Tokenizer {
        serde_json::json!({
            "version": "1.0",
            "added_tokens": [],
            "normalizer": null,
            "pre_tokenizer": {"type": "Whitespace"},
            "post_processor": {
                "type": "BertProcessing", "cls": ["<s>", 0], "sep": ["</s>", 2]
            },
            "decoder": null,
            "model": {
                "type": "WordLevel",
                "vocab": {"<s>": 0, padding_token: 1, "</s>": 2, "<unk>": 3, "ein": 4, "hund": 5},
                "unk_token": "<unk>"
            }
        })
        .to_string()
        .parse()
        .unwrap()
    }

    #[test]
    fn short_text_is_filled_with_the_padding_token_of_the_tokenizer() {
        let tokenizer = fixed_length(start_is_zero_tokenizer("<pad>"), 6).unwrap();

        let (ids, mask) = tokenize(&tokenizer, "ein hund", false, false).unwrap();

        assert_eq!(ids, [0, 4, 5, 2, 1, 1]);
        assert_eq!(mask, [1, 1, 1, 1, 0, 0]);
    }

    #[test]
    fn long_text_keeps_its_end_token() {
        let tokenizer = fixed_length(start_is_zero_tokenizer("<pad>"), 4).unwrap();

        let (ids, _) = tokenize(&tokenizer, "ein hund ein hund ein", false, false).unwrap();

        assert_eq!(ids, [0, 4, 5, 2]);
    }

    #[test]
    fn a_model_trained_on_lowercase_text_that_reads_its_padding_gets_both() {
        let tokenizer = fixed_length(start_is_zero_tokenizer("<pad>"), 6).unwrap();

        let (ids, mask) = tokenize(&tokenizer, "Ein HUND", true, true).unwrap();

        assert_eq!(ids, [0, 4, 5, 2, 1, 1]);
        assert_eq!(mask, [1; 6]);
    }

    #[test]
    fn a_tokenizer_without_a_padding_token_is_refused() {
        assert!(matches!(
            fixed_length(start_is_zero_tokenizer("filler"), 6),
            Err(InferenceError::Padding)
        ));
    }

    #[test]
    fn normalize_rejects_non_finite_or_zero_outputs() {
        assert!(normalize(&[0.0, 0.0], 2).is_err());
        assert!(normalize(&[f32::NAN, 1.0], 2).is_err());
        assert_eq!(normalize(&[3.0, 4.0], 2).unwrap(), [0.6, 0.8]);
    }
}

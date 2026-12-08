//! ONNX Runtime image and text towers for image-text catalog entries.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use ort::session::Session;
use ort::value::Tensor;
use stube_ml_proto::catalog::{CatalogEntry, CropMode, ModelKey, ResizeMode, Task};
use tokenizers::Tokenizer;

use crate::preprocess::{
    CropMode as DecodeCrop, ImageError, PreprocessConfig, ResizeMode as DecodeResize,
    decode_and_preprocess,
};
use crate::state::ModelSet;

/// A loaded image-text model.
struct ImageTextModel {
    visual: Mutex<Session>,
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
}

/// Loaded model sessions, keyed by their complete catalog key.
pub struct InferenceSet {
    models: BTreeMap<ModelKey, ImageTextModel>,
    faces: crate::faces::InferenceSet,
}

impl std::fmt::Debug for InferenceSet {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InferenceSet")
            .field("models", &self.models.keys())
            .field("faces", &self.faces)
            .finish()
    }
}

impl InferenceSet {
    /// Loads every selected image-text model whose files passed startup verification.
    ///
    /// Returns model-specific load failures so callers can keep other verified models ready.
    #[must_use]
    pub fn load(entries: &[&CatalogEntry], model_dir: &Path) -> (Self, Vec<(ModelKey, String)>) {
        let mut models = BTreeMap::new();
        let mut errors = Vec::new();
        for entry in entries.iter().filter(|entry| entry.task == Task::ImageText) {
            let result = load_model(entry, model_dir);
            match result {
                Ok(model) => {
                    models.insert(entry.key.clone(), model);
                }
                Err(error) => errors.push((entry.key.clone(), error.to_string())),
            }
        }
        let (faces, face_errors) = crate::faces::InferenceSet::load(entries, model_dir);
        errors.extend(face_errors);
        (Self { models, faces }, errors)
    }

    /// Runs one image through the selected model.
    ///
    /// # Errors
    ///
    /// Returns an image error or an ONNX/model output error.
    pub fn image(&self, key: &ModelKey, bytes: &[u8]) -> Result<Vec<f32>, InferenceError> {
        let model = self.models.get(key).ok_or(InferenceError::Unavailable)?;
        let image = decode_and_preprocess(bytes, &model.preprocess)?;
        let input = Tensor::from_array((
            [1usize, 3, model.input as usize, model.input as usize],
            image.data,
        ))
        .map_err(|_| InferenceError::Runtime)?;
        let mut session = model.visual.lock().unwrap_or_else(PoisonError::into_inner);
        let inputs = vec![(model.image_input.as_str(), input)];
        let outputs = session.run(inputs).map_err(|_| InferenceError::Runtime)?;
        let (_, values) = outputs
            .get(model.image_output.as_str())
            .ok_or(InferenceError::Runtime)?
            .try_extract_tensor::<f32>()
            .map_err(|_| InferenceError::Runtime)?;
        normalize(values, model.dimension)
    }

    /// Runs texts through the selected model, truncating and padding to its catalog context.
    ///
    /// # Errors
    ///
    /// Returns an error when the model, tokenizer or ONNX output is unavailable or malformed.
    pub fn texts(&self, key: &ModelKey, texts: &[String]) -> Result<Vec<Vec<f32>>, InferenceError> {
        let model = self.models.get(key).ok_or(InferenceError::Unavailable)?;
        let mut ids = Vec::with_capacity(texts.len() * model.context_length);
        let mut attention = Vec::with_capacity(texts.len() * model.context_length);
        for text in texts {
            let encoding = model
                .tokenizer
                .encode(text.as_str(), true)
                .map_err(|_| InferenceError::Tokenizer)?;
            let mut row: Vec<i64> = encoding
                .get_ids()
                .iter()
                .take(model.context_length)
                .map(|id| i64::from(*id))
                .collect();
            let mut mask: Vec<i64> = encoding
                .get_attention_mask()
                .iter()
                .take(model.context_length)
                .map(|value| i64::from(*value))
                .collect();
            row.resize(model.context_length, 0);
            mask.resize(model.context_length, 0);
            ids.extend(row);
            attention.extend(mask);
        }
        let input = Tensor::from_array(([texts.len(), model.context_length], ids))
            .map_err(|_| InferenceError::Runtime)?;
        let mut session = model.textual.lock().unwrap_or_else(PoisonError::into_inner);
        let mask = Tensor::from_array(([texts.len(), model.context_length], attention))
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
        if values.len() != texts.len() * model.dimension {
            return Err(InferenceError::Runtime);
        }
        values
            .chunks_exact(model.dimension)
            .map(|vector| normalize(vector, model.dimension))
            .collect()
    }

    /// Detects and embeds faces in an image using the selected face model.
    ///
    /// # Errors
    ///
    /// Returns an image error or an ONNX/model output error.
    pub fn faces(
        &self,
        key: &ModelKey,
        bytes: &[u8],
    ) -> Result<(u32, u32, Vec<stube_ml_proto::wire::Face>), crate::faces::FaceError> {
        self.faces.faces(key, bytes)
    }
}

fn load_model(entry: &CatalogEntry, model_dir: &Path) -> Result<ImageTextModel, InferenceError> {
    let visual_path = ModelSet::model_file(model_dir, &entry.key, "visual.onnx");
    let text_path = ModelSet::model_file(model_dir, &entry.key, "textual.onnx");
    let tokenizer_path = ModelSet::model_file(model_dir, &entry.key, "tokenizer.json");
    let visual = Session::builder()
        .map_err(|_| InferenceError::Runtime)?
        .commit_from_file(visual_path)
        .map_err(|_| InferenceError::Runtime)?;
    let textual = Session::builder()
        .map_err(|_| InferenceError::Runtime)?
        .commit_from_file(text_path)
        .map_err(|_| InferenceError::Runtime)?;
    let tokenizer = Tokenizer::from_file(tokenizer_path).map_err(|_| InferenceError::Tokenizer)?;
    let image_input = visual
        .inputs()
        .first()
        .ok_or(InferenceError::Runtime)?
        .name()
        .to_owned();
    let image_output = visual
        .outputs()
        .first()
        .ok_or(InferenceError::Runtime)?
        .name()
        .to_owned();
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
    let context_length = entry.context_length.ok_or(InferenceError::Catalog)?;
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
        visual: Mutex::new(visual),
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
    })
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
#[derive(Debug, thiserror::Error)]
pub enum InferenceError {
    /// Model is not loaded.
    #[error("model is not loaded")]
    Unavailable,
    /// Image could not be decoded or prepared.
    #[error(transparent)]
    Image(#[from] ImageError),
    /// ONNX Runtime failed or returned invalid output.
    #[error("model inference failed")]
    Runtime,
    /// Tokenizer could not encode text.
    #[error("model tokenizer failed")]
    Tokenizer,
    /// Required model metadata is absent.
    #[error("image-text model catalog metadata is incomplete")]
    Catalog,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_rejects_non_finite_or_zero_outputs() {
        assert!(normalize(&[0.0, 0.0], 2).is_err());
        assert!(normalize(&[f32::NAN, 1.0], 2).is_err());
        assert_eq!(normalize(&[3.0, 4.0], 2).unwrap(), [0.6, 0.8]);
    }
}

//! `YuNet` detection, landmark alignment and face embeddings.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use image::{DynamicImage, GenericImageView, ImageBuffer, Rgb};
use ort::session::Session;
use ort::value::{Tensor, TensorElementType};
use stube_ml_proto::catalog::{CatalogEntry, FaceThresholds, ModelKey};
use stube_ml_proto::wire::Face;

use crate::preprocess::{ImageError, decode_image};
use crate::state::ModelSet;

const QUALITY_BLUR_REFERENCE: f32 = 1200.0;
const YUNET_STRIDES: [usize; 3] = [8, 16, 32];
const ALIGNMENT_TARGETS: [[f32; 2]; 5] = [
    [38.2946, 51.6963],
    [73.5318, 51.5014],
    [56.0252, 71.7366],
    [41.5493, 92.3655],
    [70.7299, 92.2041],
];

/// A loaded face detector and recognizer.
pub struct Model {
    detector: Mutex<Session>,
    recognizer: Mutex<Session>,
    detector_input: String,
    recognizer_input: String,
    recognizer_output: String,
    recognizer_input_edge: u32,
    dimension: usize,
    input: u32,
    recognizer_input_mode: RecognizerInputMode,
    thresholds: FaceThresholds,
}

#[derive(Debug, Clone, Copy)]
enum RecognizerInputMode {
    SFaceBgr,
    AuraFaceRgb,
}

impl std::fmt::Debug for Model {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FaceModel")
            .field("dimension", &self.dimension)
            .field("input", &self.input)
            .finish_non_exhaustive()
    }
}

/// Face models keyed by their complete catalog key.
#[derive(Debug, Default)]
pub struct InferenceSet {
    models: BTreeMap<ModelKey, Model>,
}

impl InferenceSet {
    /// Loads configured face models whose files passed startup verification, each session
    /// with `threads` threads.
    #[must_use]
    pub fn load(
        entries: &[&CatalogEntry],
        model_dir: &Path,
        threads: usize,
    ) -> (Self, Vec<(ModelKey, String)>) {
        let mut models = BTreeMap::new();
        let mut errors = Vec::new();
        for entry in entries {
            if entry.task != stube_ml_proto::catalog::Task::Face {
                continue;
            }
            if let Err(error) = Self::load_entry(&mut models, entry, model_dir, threads) {
                errors.push((entry.key.clone(), error));
            }
        }
        (Self { models }, errors)
    }

    /// Loads one face model into this set.
    pub(crate) fn load_entry(
        models: &mut BTreeMap<ModelKey, Model>,
        entry: &CatalogEntry,
        model_dir: &Path,
        threads: usize,
    ) -> Result<(), String> {
        let model = load_model(entry, model_dir, threads)?;
        models.insert(entry.key.clone(), model);
        Ok(())
    }

    /// Loads one face model when memory policy allows it.
    pub(crate) fn load_one(
        &mut self,
        entry: &CatalogEntry,
        model_dir: &Path,
        threads: usize,
    ) -> Result<(), String> {
        Self::load_entry(&mut self.models, entry, model_dir, threads)
    }

    /// Whether this set currently holds `key`'s sessions.
    pub(crate) fn contains(&self, key: &ModelKey) -> bool {
        self.models.contains_key(key)
    }

    /// Drops an idle model's ONNX sessions.
    pub fn unload(&mut self, key: &ModelKey) -> bool {
        self.models.remove(key).is_some()
    }

    /// Detects, aligns and embeds all qualifying faces in an image.
    ///
    /// # Errors
    ///
    /// Returns an image error or an ONNX/model output error.
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Decoded dimensions are capped at 50 megapixels and the positive scale is clamped to at least one pixel."
    )]
    pub fn faces(&self, key: &ModelKey, bytes: &[u8]) -> Result<(u32, u32, Vec<Face>), FaceError> {
        let model = self.models.get(key).ok_or(FaceError::Unavailable)?;
        let image = decode_image(bytes)?;
        let (width, height) = image.dimensions();
        let scale = model.input as f32 / width.max(height) as f32;
        let resized_width = ((width as f32 * scale).round() as u32).max(1);
        let resized_height = ((height as f32 * scale).round() as u32).max(1);
        let resized = image.resize_exact(
            resized_width,
            resized_height,
            image::imageops::FilterType::CatmullRom,
        );
        let input_width = model.input;
        let input_height = model.input;
        let input = detector_tensor(&resized, input_width, input_height);
        let detector_input = Tensor::from_array((
            [1usize, 3, input_height as usize, input_width as usize],
            input,
        ))
        .map_err(|_| FaceError::Runtime("detector input tensor"))?;
        let candidates = {
            let mut detector = model
                .detector
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let outputs = detector
                .run(vec![(model.detector_input.as_str(), detector_input)])
                .map_err(|_| FaceError::Runtime("detector session"))?;
            parse_yunet_outputs(&outputs, input_width, input_height)?
        };
        let detections = decode_yunet(
            &candidates,
            width,
            height,
            resized_width,
            resized_height,
            model.thresholds,
        );
        let mut faces = Vec::with_capacity(detections.len());
        for detection in detections {
            let Some(aligned) = align_face(&image, &detection.landmarks_px) else {
                continue;
            };
            let quality = face_quality(&aligned, &detection.landmarks_px);
            let face_tensor = recognizer_tensor(
                &aligned,
                model.recognizer_input_mode,
                model.recognizer_input_edge,
            );
            let edge = model.recognizer_input_edge as usize;
            let tensor = Tensor::from_array(([1usize, 3, edge, edge], face_tensor))
                .map_err(|_| FaceError::Runtime("recognizer input tensor"))?;
            let mut recognizer = model
                .recognizer
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let outputs = recognizer
                .run(vec![(model.recognizer_input.as_str(), tensor)])
                .map_err(|_| FaceError::Runtime("recognizer session"))?;
            let (_, values) = outputs
                .get(model.recognizer_output.as_str())
                .ok_or(FaceError::Runtime("recognizer output missing"))?
                .try_extract_tensor::<f32>()
                .map_err(|_| FaceError::Runtime("recognizer output tensor"))?;
            let Some(embedding) = normalize(values, model.dimension)? else {
                continue;
            };
            faces.push(Face {
                box_: detection.box_normalized,
                landmarks: detection.landmarks_normalized,
                score: detection.score,
                quality,
                embedding,
            });
        }
        Ok((width, height, faces))
    }
}

#[derive(Debug, Clone, Copy)]
struct Candidate {
    box_px: [f32; 4],
    landmarks_px: [[f32; 2]; 5],
    score: f32,
}

#[derive(Debug, Clone, Copy)]
struct Detection {
    box_normalized: [f32; 4],
    landmarks_normalized: [[f32; 2]; 5],
    landmarks_px: [[f32; 2]; 5],
    score: f32,
}

fn load_model(entry: &CatalogEntry, model_dir: &Path, threads: usize) -> Result<Model, String> {
    let detector = crate::session::open(
        ModelSet::model_file(model_dir, &entry.key, "detector.onnx"),
        threads,
    )
    .map_err(|error| error.to_string())?;
    let recognizer = crate::session::open(
        ModelSet::model_file(model_dir, &entry.key, "recognizer.onnx"),
        threads,
    )
    .map_err(|error| error.to_string())?;
    let detector_input = detector
        .inputs()
        .first()
        .ok_or_else(|| "detector has no input".to_owned())?
        .name()
        .to_owned();
    let recognizer_input = recognizer
        .inputs()
        .first()
        .ok_or_else(|| "recognizer has no input".to_owned())?
        .name()
        .to_owned();
    let recognizer_output = recognizer
        .outputs()
        .first()
        .ok_or_else(|| "recognizer has no output".to_owned())?
        .name()
        .to_owned();
    let recognizer_input_edge = recognizer_input_edge(&recognizer)?;
    if recognizer
        .outputs()
        .first()
        .and_then(|output| output.dtype().tensor_type())
        != Some(TensorElementType::Float32)
    {
        return Err("recognizer output must be float32".to_owned());
    }
    let thresholds = entry
        .thresholds
        .ok_or_else(|| "face thresholds are missing".to_owned())?;
    Ok(Model {
        detector: Mutex::new(detector),
        recognizer: Mutex::new(recognizer),
        detector_input,
        recognizer_input,
        recognizer_output,
        recognizer_input_edge,
        dimension: entry.dimension,
        input: entry.input,
        recognizer_input_mode: if entry.key.id() == "faces-yunet-auraface" {
            RecognizerInputMode::AuraFaceRgb
        } else {
            RecognizerInputMode::SFaceBgr
        },
        thresholds,
    })
}

fn recognizer_input_edge(session: &Session) -> Result<u32, String> {
    let input = session
        .inputs()
        .first()
        .ok_or_else(|| "recognizer has no input".to_owned())?;
    if input.dtype().tensor_type() != Some(TensorElementType::Float32) {
        return Err("recognizer input must be float32".to_owned());
    }
    let shape = input
        .dtype()
        .tensor_shape()
        .ok_or_else(|| "recognizer input must be a tensor".to_owned())?;
    if shape.len() != 4 || shape[1] != 3 {
        return Err("recognizer input must be NCHW with three channels".to_owned());
    }
    let height = shape[2];
    let width = shape[3];
    if height > 0 && height == width {
        return u32::try_from(height).map_err(|_| "recognizer input edge is too large".to_owned());
    }
    if height <= 0 && width <= 0 {
        return Ok(112);
    }
    Err("recognizer input must be square".to_owned())
}

fn detector_tensor(image: &DynamicImage, width: u32, height: u32) -> Vec<f32> {
    let rgb = image.to_rgb8();
    let plane = width as usize * height as usize;
    let mut output = vec![0.0; plane * 3];
    for (x, y, pixel) in rgb.enumerate_pixels() {
        let index = y as usize * width as usize + x as usize;
        for channel in 0..3 {
            output[channel * plane + index] = f32::from(pixel[2 - channel]);
        }
    }
    output
}

#[expect(
    clippy::cast_precision_loss,
    reason = "YuNet grid indices and strides are bounded by its 640 pixel model input."
)]
fn parse_yunet_outputs(
    outputs: &ort::session::SessionOutputs<'_>,
    width: u32,
    height: u32,
) -> Result<Vec<Candidate>, FaceError> {
    let mut candidates = Vec::new();
    // The test detector emits a score map. Its cells are synthetic, fixed-size boxes;
    // production YuNet emits the four output tensors for each of its three strides.
    if let Some(scores) = outputs.get("scores") {
        let (shape, values) = scores
            .try_extract_tensor::<f32>()
            .map_err(|_| FaceError::Runtime("score map tensor"))?;
        if shape.len() == 4 && shape[0] == 1 && shape[1] == 1 {
            let rows = usize::try_from(shape[2]).map_err(|_| FaceError::Runtime("score rows"))?;
            let columns =
                usize::try_from(shape[3]).map_err(|_| FaceError::Runtime("score columns"))?;
            for (index, score) in values.iter().copied().enumerate() {
                let score = sigmoid(score);
                if score < 0.9 {
                    continue;
                }
                let row = index / columns;
                let column = index % columns;
                let stride_x = width as f32 / columns as f32;
                let stride_y = height as f32 / rows as f32;
                let x = column as f32 * stride_x;
                let y = row as f32 * stride_y;
                candidates.push(candidate_for_box([x, y, stride_x, stride_y], score));
            }
            return Ok(candidates);
        }
        return Err(FaceError::Runtime("score map shape"));
    }
    for stride in YUNET_STRIDES {
        let suffix = stride.to_string();
        let scores = output_values(outputs, &format!("cls_{suffix}"))?;
        let objectness = output_values(outputs, &format!("obj_{suffix}"))?;
        let boxes = output_values(outputs, &format!("bbox_{suffix}"))?;
        let landmarks = output_values(outputs, &format!("kps_{suffix}"))?;
        if objectness.len() != scores.len()
            || boxes.len() != scores.len() * 4
            || landmarks.len() != scores.len() * 10
        {
            return Err(FaceError::Runtime("YuNet output length"));
        }
        let grid_width = width as usize / stride;
        let grid_height = height as usize / stride;
        if scores.len() != grid_width * grid_height {
            return Err(FaceError::Runtime("YuNet grid shape"));
        }
        for index in 0..scores.len() {
            let score = (scores[index].clamp(0.0, 1.0) * objectness[index].clamp(0.0, 1.0)).sqrt();
            if score < 0.05 {
                continue;
            }
            let column = index % grid_width;
            let row = index / grid_width;
            let values = &boxes[index * 4..index * 4 + 4];
            let center_x = (column as f32 + values[0]) * stride as f32;
            let center_y = (row as f32 + values[1]) * stride as f32;
            let box_width = values[2].exp() * stride as f32;
            let box_height = values[3].exp() * stride as f32;
            let mut points = [[0.0; 2]; 5];
            let (landmark_pairs, remainder) =
                landmarks[index * 10..index * 10 + 10].as_chunks::<2>();
            if !remainder.is_empty() {
                return Err(FaceError::Runtime("YuNet landmark shape"));
            }
            for (point, pair) in points.iter_mut().zip(landmark_pairs) {
                *point = [
                    (column as f32 + pair[0]) * stride as f32,
                    (row as f32 + pair[1]) * stride as f32,
                ];
            }
            candidates.push(Candidate {
                box_px: [
                    center_x - box_width / 2.0,
                    center_y - box_height / 2.0,
                    box_width,
                    box_height,
                ],
                landmarks_px: points,
                score,
            });
        }
    }
    Ok(candidates)
}

fn output_values<'a>(
    outputs: &'a ort::session::SessionOutputs<'_>,
    name: &str,
) -> Result<&'a [f32], FaceError> {
    let value = outputs
        .get(name)
        .ok_or(FaceError::Runtime("YuNet output missing"))?;
    let (_, values) = value
        .try_extract_tensor::<f32>()
        .map_err(|_| FaceError::Runtime("YuNet output tensor"))?;
    Ok(values)
}

fn candidate_for_box(box_px: [f32; 4], score: f32) -> Candidate {
    let [x, y, width, height] = box_px;
    Candidate {
        box_px,
        landmarks_px: [
            [x + width * 0.32, y + height * 0.38],
            [x + width * 0.68, y + height * 0.38],
            [x + width * 0.50, y + height * 0.56],
            [x + width * 0.36, y + height * 0.76],
            [x + width * 0.64, y + height * 0.76],
        ],
        score,
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Image dimensions passed here come from the decoder's 50 megapixel limit."
)]
fn decode_yunet(
    candidates: &[Candidate],
    original_width: u32,
    original_height: u32,
    resized_width: u32,
    resized_height: u32,
    thresholds: FaceThresholds,
) -> Vec<Detection> {
    if original_width == 0 || original_height == 0 || resized_width == 0 || resized_height == 0 {
        return Vec::new();
    }
    let scale_x = original_width as f32 / resized_width as f32;
    let scale_y = original_height as f32 / resized_height as f32;
    let min_side =
        thresholds.min_size_px as f32 * original_width.max(original_height) as f32 / 1440.0;
    let mut accepted: Vec<_> = candidates
        .iter()
        .copied()
        .filter_map(|candidate| {
            let [x, y, width, height] = candidate.box_px;
            let box_px = [x * scale_x, y * scale_y, width * scale_x, height * scale_y];
            if !candidate.score.is_finite()
                || candidate.score < thresholds.min_score
                || !box_px.iter().all(|value| value.is_finite())
                || box_px[2].min(box_px[3]) < min_side
            {
                return None;
            }
            let left = box_px[0].clamp(0.0, original_width as f32);
            let top = box_px[1].clamp(0.0, original_height as f32);
            let right = (box_px[0] + box_px[2]).clamp(0.0, original_width as f32);
            let bottom = (box_px[1] + box_px[3]).clamp(0.0, original_height as f32);
            if right <= left || bottom <= top {
                return None;
            }
            let landmarks_px = candidate
                .landmarks_px
                .map(|point| [point[0] * scale_x, point[1] * scale_y]);
            if landmarks_px
                .iter()
                .flatten()
                .any(|value| !value.is_finite())
            {
                return None;
            }
            Some(Detection {
                box_normalized: [
                    left / original_width as f32,
                    top / original_height as f32,
                    (right - left) / original_width as f32,
                    (bottom - top) / original_height as f32,
                ],
                landmarks_normalized: landmarks_px.map(|point| {
                    [
                        point[0].clamp(0.0, original_width as f32) / original_width as f32,
                        point[1].clamp(0.0, original_height as f32) / original_height as f32,
                    ]
                }),
                landmarks_px,
                score: candidate.score.clamp(0.0, 1.0),
            })
        })
        .collect();
    accepted.sort_by(|left, right| right.score.total_cmp(&left.score));
    accepted.truncate(5_000);
    let mut kept = Vec::new();
    for face in accepted {
        if kept
            .iter()
            .all(|prior: &Detection| box_iou(face.box_normalized, prior.box_normalized) <= 0.3)
        {
            kept.push(face);
        }
    }
    kept
}

fn box_iou(left: [f32; 4], right: [f32; 4]) -> f32 {
    let x1 = left[0].max(right[0]);
    let y1 = left[1].max(right[1]);
    let x2 = (left[0] + left[2]).min(right[0] + right[2]);
    let y2 = (left[1] + left[3]).min(right[1] + right[3]);
    let intersection = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
    let union = left[2] * left[3] + right[2] * right[3] - intersection;
    if union <= 0.0 {
        0.0
    } else {
        intersection / union
    }
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Landmarks and sample coordinates are checked against the bounded source image before nearest-pixel conversion."
)]
fn align_face(image: &DynamicImage, landmarks: &[[f32; 2]; 5]) -> Option<DynamicImage> {
    let (a, b, offset_x, offset_y) = similarity_transform(landmarks)?;
    let determinant = a * a + b * b;
    if determinant < f32::EPSILON {
        return None;
    }
    let source = image.to_rgb8();
    let mut aligned = ImageBuffer::new(112, 112);
    for y in 0..112 {
        for x in 0..112 {
            let tx = x as f32 - offset_x;
            let ty = y as f32 - offset_y;
            let source_x = (a * tx + b * ty) / determinant;
            let source_y = (-b * tx + a * ty) / determinant;
            let pixel = if source_x >= 0.0
                && source_y >= 0.0
                && source_x < source.width() as f32
                && source_y < source.height() as f32
            {
                *source.get_pixel(
                    source_x
                        .round()
                        .clamp(0.0, source.width().saturating_sub(1) as f32)
                        as u32,
                    source_y
                        .round()
                        .clamp(0.0, source.height().saturating_sub(1) as f32)
                        as u32,
                )
            } else {
                Rgb([0, 0, 0])
            };
            aligned.put_pixel(x, y, pixel);
        }
    }
    Some(DynamicImage::ImageRgb8(aligned))
}

fn similarity_transform(source: &[[f32; 2]; 5]) -> Option<(f32, f32, f32, f32)> {
    if source.iter().flatten().any(|value| !value.is_finite()) {
        return None;
    }
    let source_center = [
        source.iter().map(|point| point[0]).sum::<f32>() / 5.0,
        source.iter().map(|point| point[1]).sum::<f32>() / 5.0,
    ];
    let target_center = [
        ALIGNMENT_TARGETS.iter().map(|point| point[0]).sum::<f32>() / 5.0,
        ALIGNMENT_TARGETS.iter().map(|point| point[1]).sum::<f32>() / 5.0,
    ];
    let mut denominator = 0.0;
    let mut real = 0.0;
    let mut imaginary = 0.0;
    for (from, to) in source.iter().zip(ALIGNMENT_TARGETS) {
        let x = from[0] - source_center[0];
        let y = from[1] - source_center[1];
        let u = to[0] - target_center[0];
        let v = to[1] - target_center[1];
        denominator += x * x + y * y;
        real += x * u + y * v;
        imaginary += x * v - y * u;
    }
    if denominator <= f32::EPSILON {
        return None;
    }
    let a = real / denominator;
    let b = imaginary / denominator;
    let offset_x = target_center[0] - a * source_center[0] + b * source_center[1];
    let offset_y = target_center[1] - b * source_center[0] - a * source_center[1];
    Some((a, b, offset_x, offset_y))
}

fn face_quality(image: &DynamicImage, landmarks: &[[f32; 2]; 5]) -> f32 {
    let gray = image.to_luma8();
    let width = gray.width();
    let height = gray.height();
    let mut sum = 0.0;
    let mut sum_squared = 0.0;
    let mut count = 0.0;
    for y in 1..height - 1 {
        for x in 1..width - 1 {
            let center = f32::from(gray.get_pixel(x, y)[0]);
            let laplacian = f32::from(gray.get_pixel(x - 1, y)[0])
                + f32::from(gray.get_pixel(x + 1, y)[0])
                + f32::from(gray.get_pixel(x, y - 1)[0])
                + f32::from(gray.get_pixel(x, y + 1)[0])
                - 4.0 * center;
            sum += laplacian;
            sum_squared += laplacian * laplacian;
            count += 1.0;
        }
    }
    let variance = (sum_squared / count - (sum / count).powi(2)).max(0.0);
    let eye_mid = f32::midpoint(landmarks[0][0], landmarks[1][0]);
    let mouth_mid = f32::midpoint(landmarks[3][0], landmarks[4][0]);
    let eye_span = (landmarks[1][0] - landmarks[0][0]).abs().max(1.0);
    let mouth_span = (landmarks[4][0] - landmarks[3][0]).abs().max(1.0);
    let eye_symmetry = (1.0 - (landmarks[2][0] - eye_mid).abs() / eye_span * 2.0).clamp(0.0, 1.0);
    let mouth_symmetry =
        (1.0 - (landmarks[2][0] - mouth_mid).abs() / mouth_span * 2.0).clamp(0.0, 1.0);
    let symmetry = f32::midpoint(eye_symmetry, mouth_symmetry);
    (variance / QUALITY_BLUR_REFERENCE).clamp(0.0, 1.0) * (0.5 + 0.5 * symmetry)
}

fn recognizer_tensor(image: &DynamicImage, mode: RecognizerInputMode, edge: u32) -> Vec<f32> {
    let rgb = image
        .resize_exact(edge, edge, image::imageops::FilterType::CatmullRom)
        .to_rgb8();
    let plane = edge as usize * edge as usize;
    let mut output = vec![0.0; plane * 3];
    for (x, y, pixel) in rgb.enumerate_pixels() {
        let index = y as usize * edge as usize + x as usize;
        for channel in 0..3 {
            output[channel * plane + index] = match mode {
                RecognizerInputMode::SFaceBgr => f32::from(pixel[2 - channel]),
                RecognizerInputMode::AuraFaceRgb => f32::from(pixel[channel]) / 127.5 - 1.0,
            };
        }
    }
    output
}

fn normalize(values: &[f32], dimension: usize) -> Result<Option<Vec<f32>>, FaceError> {
    if values.len() != dimension || values.iter().any(|value| !value.is_finite()) {
        return Err(FaceError::Runtime("recognizer embedding shape"));
    }
    let norm = values.iter().map(|value| value * value).sum::<f32>().sqrt();
    if !norm.is_finite() {
        return Err(FaceError::Runtime("recognizer embedding norm"));
    }
    if norm <= f32::EPSILON {
        return Ok(None);
    }
    Ok(Some(values.iter().map(|value| value / norm).collect()))
}

fn sigmoid(value: f32) -> f32 {
    1.0 / (1.0 + (-value).exp())
}

/// Why face inference could not complete.
#[derive(Debug, thiserror::Error)]
pub enum FaceError {
    /// Model is not loaded.
    #[error("face model is not loaded")]
    Unavailable,
    /// Model cannot be loaded within the configured memory budget.
    #[error("face model exceeds the configured memory limit")]
    MemoryLimit,
    /// Image could not be decoded or prepared.
    #[error(transparent)]
    Image(#[from] ImageError),
    /// ONNX Runtime failed or returned invalid output.
    #[error("face model inference failed")]
    Runtime(&'static str),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_people_fixture_yields_two_boxes() {
        let (inference, key) = yunet_test_model();
        let bytes = include_bytes!("../tests/fixtures/faces/two-people.jpg");
        let (_, _, faces) = inference.faces(&key, bytes).unwrap();

        assert_eq!(faces.len(), 2);
        assert!(faces.iter().all(|face| {
            face.box_[0] >= 0.0
                && face.box_[1] >= 0.0
                && face.box_[0] + face.box_[2] <= 1.0
                && face.box_[1] + face.box_[3] <= 1.0
                && face
                    .landmarks
                    .iter()
                    .flatten()
                    .all(|point| (0.0..=1.0).contains(point))
        }));
    }

    #[test]
    fn mountain_fixture_yields_none() {
        use image::ImageEncoder as _;

        let (inference, key) = yunet_test_model();
        let image = ImageBuffer::from_fn(320, 240, |x, y| {
            let near_peak = 205 - i32::try_from(x).unwrap() / 3;
            let far_peak = 150 + i32::try_from(x).unwrap() / 4;
            if i32::try_from(y).unwrap() > near_peak || i32::try_from(y).unwrap() > far_peak {
                Rgb([55, 105, 68])
            } else {
                Rgb([165, 195, 220])
            }
        });
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(&image, 320, 240, image::ExtendedColorType::Rgb8)
            .unwrap();
        let (_, _, faces) = inference.faces(&key, &bytes).unwrap();

        assert_eq!(faces.len(), 0);
    }

    #[test]
    fn detection_below_catalog_score_is_omitted() {
        let thresholds = FaceThresholds {
            min_score: 0.9,
            min_size_px: 2,
            min_quality: 0.2,
            assign_distance: 0.55,
            cluster_distance: 0.5,
            min_faces: 3,
        };
        let candidate = candidate_for_box([100.0, 100.0, 80.0, 80.0], 0.89);

        assert_eq!(
            decode_yunet(&[candidate], 640, 640, 640, 640, thresholds).len(),
            0
        );
    }

    #[test]
    fn alignment_matches_reference_crop() {
        let image = reference_alignment_image();
        let aligned = align_face(&image, &reference_landmarks()).unwrap();
        assert_eq!((aligned.width(), aligned.height()), (112, 112));
        assert_eq!(aligned.to_rgb8().as_raw(), image.to_rgb8().as_raw());
    }

    #[test]
    fn blurred_face_has_lower_quality() {
        let sharp = reference_alignment_image();
        let blurred = DynamicImage::ImageRgb8(image::imageops::blur(&sharp.to_rgb8(), 6.0));
        assert!(
            face_quality(&sharp, &reference_landmarks())
                > face_quality(&blurred, &reference_landmarks())
        );
    }

    fn yunet_test_model() -> (InferenceSet, ModelKey) {
        let catalog = stube_ml_proto::catalog::Catalog::parse(include_str!(
            "../tests/models/yunet-test-models.lock"
        ))
        .unwrap();
        catalog.validate().unwrap();
        let entry = catalog.models.first().unwrap();
        let model_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/models");
        let verified = crate::models::verify(&model_dir, &[entry]);
        assert_eq!(
            verified.state(&entry.key),
            stube_ml_proto::wire::ModelState::Ready
        );
        let (inference, errors) = InferenceSet::load(&[entry], &model_dir, 1);
        assert!(errors.is_empty(), "{errors:?}");
        (inference, entry.key.clone())
    }

    fn reference_landmarks() -> [[f32; 2]; 5] {
        ALIGNMENT_TARGETS
    }

    fn reference_alignment_image() -> DynamicImage {
        let image = ImageBuffer::from_fn(112, 112, |x, y| {
            let value = if x % 8 == 0 || y % 8 == 0 { 255 } else { 0 };
            Rgb([value, value, value])
        });
        DynamicImage::ImageRgb8(image)
    }
}

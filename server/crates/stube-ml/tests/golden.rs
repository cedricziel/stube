//! Opt-in production-model quality gates; tiny models keep `make check` fast.

#![expect(
    clippy::unwrap_used,
    reason = "golden data failures should identify the broken vector"
)]
#![expect(
    clippy::print_stderr,
    reason = "opt-in calibration tests report the observed distances"
)]
#![expect(
    clippy::panic,
    reason = "golden data failures need fixture-specific diagnostics"
)]
#![expect(
    clippy::expect_used,
    reason = "missing opt-in model configuration should identify its requirement"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use axum::body::Bytes;
use serde::Deserialize;
use stube_ml::inference::InferenceSet;
use stube_ml_proto::catalog::{Catalog, CatalogEntry, FaceThresholds, ModelKey, Task};

const RETRIEVAL_LABELS: [&str; 6] = ["dog", "beach", "birthday-cake", "mountain", "cat", "car"];

#[derive(Debug, Deserialize)]
struct GoldenVectors {
    images: Vec<GoldenImage>,
    texts: Vec<GoldenText>,
    models: BTreeMap<String, ModelVectors>,
}

#[derive(Debug, Deserialize)]
struct GoldenImage {
    file: String,
    labels: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct GoldenText {
    text: String,
    label: String,
}

#[derive(Debug, Deserialize)]
struct ModelVectors {
    image_cosine_tolerance: f32,
    text_cosine_tolerance: f32,
    images: BTreeMap<String, Vec<f32>>,
    texts: BTreeMap<String, Vec<f32>>,
}

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn vectors() -> GoldenVectors {
    let path = fixture_root().join("golden-vectors.json");
    let contents = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!("cannot read {}: {error}", path.display());
    });
    serde_json::from_str(&contents).unwrap_or_else(|error| {
        panic!("cannot parse {}: {error}", path.display());
    })
}

fn model_dir() -> PathBuf {
    std::env::var_os("STUBE_ML_MODELS_DIR")
        .map(PathBuf::from)
        .expect("STUBE_ML_MODELS_DIR must name fetched production model assets")
}

fn cosine_distance(left: &[f32], right: &[f32]) -> f32 {
    assert_eq!(left.len(), right.len());
    1.0 - left.iter().zip(right).map(|(a, b)| a * b).sum::<f32>()
}

fn assert_dog_top1_matches_reference(
    key: &str,
    data: &GoldenVectors,
    expected: &ModelVectors,
    actual_images: &[Vec<f32>],
    actual_texts: &[Vec<f32>],
) -> Result<(), String> {
    let dog_text = data
        .texts
        .iter()
        .position(|text| text.label == "dog")
        .unwrap();
    let retrieval_images: Vec<_> = data
        .images
        .iter()
        .enumerate()
        .filter(|(_, image)| {
            image
                .labels
                .iter()
                .any(|label| RETRIEVAL_LABELS.contains(&label.as_str()))
        })
        .map(|(index, _)| index)
        .collect();
    let dog_images: Vec<_> = retrieval_images
        .iter()
        .copied()
        .filter(|index| {
            data.images[*index]
                .labels
                .iter()
                .any(|label| label == "dog")
        })
        .collect();
    let dog_prompt = &data.texts[dog_text].text;
    let reference_text = expected
        .texts
        .get(dog_prompt)
        .unwrap_or_else(|| panic!("no reference text vector for {key}/{dog_prompt:?}"));
    let actual_scores: Vec<_> = retrieval_images
        .iter()
        .map(|&index| {
            (
                index,
                cosine_distance(&actual_images[index], &actual_texts[dog_text]),
            )
        })
        .collect();
    let reference_scores: Vec<_> = retrieval_images
        .iter()
        .map(|&index| {
            let image = &data.images[index];
            let vector = expected.images.get(&image.file).unwrap_or_else(|| {
                panic!("no reference image vector for {key}/{}", image.file);
            });
            (index, cosine_distance(vector, reference_text))
        })
        .collect();
    let max_score_delta = actual_scores
        .iter()
        .zip(&reference_scores)
        .map(|((_, actual), (_, reference))| (actual - reference).abs())
        .fold(0.0_f32, f32::max);
    let mut ranked_images = actual_scores;
    ranked_images.sort_by(|left, right| left.1.total_cmp(&right.1));
    let mut reference_ranking = reference_scores;
    reference_ranking.sort_by(|left, right| left.1.total_cmp(&right.1));
    if !dog_images.contains(&ranked_images[0].0) {
        return Err(format!(
            "the dog prompt must retrieve a dog fixture; Rust ranking: {:?}; reference ranking: {:?}; max score delta: {max_score_delta:.6}",
            ranked_images
                .iter()
                .map(|(index, distance)| (&data.images[*index].file, distance))
                .collect::<Vec<_>>(),
            reference_ranking
                .iter()
                .map(|(index, distance)| (&data.images[*index].file, distance))
                .collect::<Vec<_>>()
        ));
    }
    Ok(())
}

fn entry<'a>(catalog: &'a Catalog, key: &str) -> &'a CatalogEntry {
    let key: ModelKey = key.parse().unwrap();
    catalog
        .get(&key)
        .unwrap_or_else(|| panic!("missing catalog entry {key}"))
}

fn check_model_vectors(key: &str, data: &GoldenVectors) -> Result<(), String> {
    let expected = data
        .models
        .get(key)
        .unwrap_or_else(|| panic!("no vectors for {key}"));
    let catalog = Catalog::embedded().unwrap();
    let model = entry(&catalog, key);
    assert_eq!(model.task, Task::ImageText);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (inference, errors) =
        runtime.block_on(async { InferenceSet::load(&[model], &model_dir()) });
    if !errors.is_empty() {
        return Err(format!("could not load model: {errors:?}"));
    }

    let images: Vec<_> = data
        .images
        .iter()
        .map(|image| {
            let path = fixture_root().join(&image.file);
            let bytes = fs::read(&path).unwrap_or_else(|error| {
                panic!("cannot read {}: {error}", path.display());
            });
            (image, bytes)
        })
        .collect();
    let texts: Vec<_> = data.texts.iter().map(|text| text.text.clone()).collect();

    let mut actual_images = Vec::with_capacity(images.len());
    for (image, bytes) in &images {
        let actual = inference.image(&model.key, bytes).unwrap_or_else(|error| {
            panic!("image {} failed for {key}: {error}", image.file);
        });
        let vector = expected.images.get(&image.file).unwrap_or_else(|| {
            panic!("no golden image vector for {key}/{}", image.file);
        });
        let distance = cosine_distance(&actual, vector);
        if distance > expected.image_cosine_tolerance {
            return Err(format!(
                "{} cosine distance {distance} exceeds {}",
                image.file, expected.image_cosine_tolerance
            ));
        }
        actual_images.push(actual);
    }

    let actual_texts = runtime
        .block_on(inference.texts(&model.key, &texts))
        .unwrap();
    let mut checked_texts = Vec::with_capacity(actual_texts.len());
    for (result, text) in actual_texts.into_iter().zip(&data.texts) {
        let actual =
            result.unwrap_or_else(|error| panic!("text {:?} failed for {key}: {error}", text.text));
        let vector = expected.texts.get(&text.text).unwrap_or_else(|| {
            panic!("no golden text vector for {key}/{:?}", text.text);
        });
        let distance = cosine_distance(&actual, vector);
        if distance > expected.text_cosine_tolerance {
            return Err(format!(
                "text {:?} cosine distance {distance} exceeds {}",
                text.text, expected.text_cosine_tolerance
            ));
        }
        checked_texts.push(actual);
    }

    assert_dog_top1_matches_reference(key, data, expected, &actual_images, &checked_texts)
}

fn face_result(key: &str, file: &str) -> (Vec<f32>, f32, FaceThresholds) {
    let catalog = Catalog::embedded().unwrap();
    let model = entry(&catalog, key);
    let thresholds = model.thresholds.unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (inference, errors) =
        runtime.block_on(async { InferenceSet::load(&[model], &model_dir()) });
    assert!(errors.is_empty(), "could not load {key}: {errors:?}");
    let bytes = Bytes::from(fs::read(fixture_root().join(file)).unwrap());
    let result = runtime
        .block_on(inference.face_images(&model.key, vec![bytes]))
        .unwrap()
        .into_iter()
        .next()
        .unwrap()
        .unwrap();
    let face = result
        .2
        .into_iter()
        .max_by(|left, right| left.score.total_cmp(&right.score))
        .unwrap_or_else(|| panic!("no face detected in {file} by {key}"));
    (face.embedding, face.quality, thresholds)
}

#[test]
#[ignore = "requires pinned production models in STUBE_ML_MODELS_DIR"]
fn golden_vectors_match() {
    let data = vectors();
    assert_eq!(
        data.images.len(),
        12,
        "the fixture set must contain all 12 photographs"
    );
    assert_eq!(
        data.texts.len(),
        6,
        "the fixture set must contain all 6 prompts"
    );
    for label in RETRIEVAL_LABELS {
        assert!(
            data.images
                .iter()
                .any(|image| image.labels.iter().any(|image_label| image_label == label)),
            "the fixture set must include the {label} retrieval category"
        );
    }
    for key in ["clip-xlmr-b32@1", "siglip2-b16@1"] {
        assert!(
            data.models.contains_key(key),
            "golden vectors are missing {key}"
        );
    }
    let failures: Vec<_> = data
        .models
        .keys()
        .filter_map(|key| {
            check_model_vectors(key, &data)
                .err()
                .map(|error| format!("{key}: {error}"))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "golden model checks failed:\n{}",
        failures.join("\n")
    );
}

#[test]
#[ignore = "requires pinned production models in STUBE_ML_MODELS_DIR"]
fn same_person_pairs_below_assign_distance() {
    for key in ["faces-yunet-sface@1", "faces-yunet-auraface@1"] {
        let (first, first_quality, thresholds) = face_result(key, "golden/obama-senate.jpg");
        let (second, second_quality, _) = face_result(key, "golden/obama-profile.jpg");
        let pair_distance = cosine_distance(&first, &second);
        eprintln!(
            "{key} same-person distance={pair_distance:.6} assign={} min_quality={} observed_quality={first_quality:.4},{second_quality:.4}",
            thresholds.assign_distance, thresholds.min_quality
        );
        assert!(first_quality >= thresholds.min_quality);
        assert!(second_quality >= thresholds.min_quality);
        assert!(
            pair_distance < thresholds.assign_distance,
            "{key} same-person distance {pair_distance} must be below {}",
            thresholds.assign_distance
        );
    }
}

#[test]
#[ignore = "requires pinned production models in STUBE_ML_MODELS_DIR"]
fn different_people_above_cluster_distance() {
    for key in ["faces-yunet-sface@1", "faces-yunet-auraface@1"] {
        let (obama, _, thresholds) = face_result(key, "golden/obama-senate.jpg");
        let (trump, _, _) = face_result(key, "golden/trump-2017.jpg");
        let pair_distance = cosine_distance(&obama, &trump);
        eprintln!(
            "{key} different-person distance={pair_distance:.6} cluster={}",
            thresholds.cluster_distance
        );
        assert!(
            pair_distance > thresholds.cluster_distance,
            "{key} different-person distance {pair_distance} must exceed {}",
            thresholds.cluster_distance
        );
    }
}

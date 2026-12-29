//! The published default model in the worker against vectors of the upstream library.
//!
//! Ignored by default, because it needs the model files (610 MiB). The CI job `ml-models`
//! runs it for a change to the worker and once a week.

#![expect(
    clippy::unwrap_used,
    reason = "a broken fixture fails the test where it breaks"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use stube_ml::inference::InferenceSet;
use stube_ml_proto::catalog::{Catalog, ModelKey};

/// How far a vector may be from the reference (design D17).
const TOLERANCE: f32 = 0.01;

/// Each search and the start of the names of the photos that show it.
const SEARCHES: [(&str, &str); 6] = [
    ("ein Hund", "dog-"),
    ("eine Katze", "cat-"),
    ("ein Strand", "beach-"),
    ("eine Geburtstagstorte", "birthday-"),
    ("a mountain", "mountain-"),
    ("a car", "car-"),
];

/// Searches that put a wrong photo first, and that photo. A search that gets better or worse
/// fails the test, so the list always says what the model really does.
const KNOWN_MISSES: [(&str, &str); 0] = [];

#[derive(Deserialize)]
struct Vectors {
    images: BTreeMap<String, String>,
    texts: BTreeMap<String, String>,
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn vector(line: &str) -> Vec<f32> {
    line.split(',')
        .map(|value| value.parse().unwrap())
        .collect()
}

fn distance(left: &[f32], right: &[f32]) -> f32 {
    assert_eq!(left.len(), right.len());
    1.0 - left.iter().zip(right).map(|(a, b)| a * b).sum::<f32>()
}

#[tokio::test]
#[ignore = "needs the published model files in STUBE_ML_MODELS_DIR"]
async fn golden_vectors_match() {
    let models = PathBuf::from(std::env::var_os("STUBE_ML_MODELS_DIR").unwrap());
    let key: ModelKey = "clip-xlmr-b32@1".parse().unwrap();
    let golden = std::fs::read_to_string(fixtures().join("golden-vectors.json")).unwrap();
    let mut golden: BTreeMap<String, Vectors> = serde_json::from_str(&golden).unwrap();
    let golden = golden.remove(&key.to_string()).unwrap();
    let catalog = Catalog::embedded().unwrap();
    let (worker, errors) = InferenceSet::load(&[catalog.get(&key).unwrap()], &models);
    assert!(errors.is_empty(), "{errors:?}");

    let mut wrong = Vec::new();
    let mut photos = BTreeMap::new();
    for (name, expected) in &golden.images {
        let bytes = std::fs::read(fixtures().join("golden").join(name)).unwrap();
        let actual = worker.image(&key, &bytes).unwrap();
        let off = distance(&actual, &vector(expected));
        if off > TOLERANCE {
            wrong.push(format!("{name}: {off} from the reference"));
        }
        photos.insert(name.as_str(), actual);
    }
    let texts: Vec<String> = SEARCHES.map(|(text, _)| text.to_owned()).to_vec();
    let answers = worker.texts(&key, &texts).await.unwrap();
    let mut misses = Vec::new();
    for ((text, shows), actual) in SEARCHES.into_iter().zip(answers) {
        let actual = actual.unwrap();
        let off = distance(&actual, &vector(&golden.texts[text]));
        if off > TOLERANCE {
            wrong.push(format!("{text}: {off} from the reference"));
        }
        let (first, _) = photos
            .iter()
            .min_by(|a, b| distance(a.1, &actual).total_cmp(&distance(b.1, &actual)))
            .unwrap();
        if !first.starts_with(shows) {
            misses.push((text, *first));
        }
    }

    assert_eq!(misses, KNOWN_MISSES, "searches with a wrong photo first");
    assert!(wrong.is_empty(), "{wrong:#?}");
}

//! Model startup verification and the test-model gate.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use stube_ml::config::Models;
use stube_ml::models;
use stube_ml::state::ModelSet;
use stube_ml_proto::catalog::{Catalog, CatalogEntry};
use stube_ml_proto::wire::ModelState;

fn sha(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    use sha2::Digest as _;
    let mut hasher = sha2::Sha256::new();
    hasher.update(bytes);
    let mut text = String::new();
    for byte in hasher.finalize() {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn catalog(entries: &[(&str, &str, &str)]) -> Catalog {
    use std::fmt::Write as _;

    let hash = sha(b"good");
    let mut models = String::new();
    for (key, name, profiles) in entries {
        let _ = write!(
            models,
            "[[model]]\nkey = \"{key}\"\ntask = \"image-text\"\ndimension = 16\ninput = 32\ncontext_length = 16\nresize = \"exact\"\ncrop = \"none\"\nmean = [0.5, 0.5, 0.5]\nstd = [0.5, 0.5, 0.5]\nlicence = \"MIT\"\nmemory_estimate_mib = 1\nprofiles = [{profiles}]\nfiles = [{{ name = \"{name}\", url = \"https://github.com/cedricziel/stube/releases/download/models-2027.1/{name}\", size = 4, sha256 = \"{hash}\" }}]\n"
        );
    }
    Catalog::parse(&models).unwrap()
}

fn write(dir: &std::path::Path, key: &str, name: &str, bytes: &[u8]) {
    let path = ModelSet::model_file(dir, &key.parse().unwrap(), name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn entries(catalog: &Catalog) -> Vec<&CatalogEntry> {
    catalog.models.iter().collect()
}

#[tokio::test]
async fn tampered_file_marks_model_checksum_mismatch() {
    let catalog = catalog(&[("one@1", "one.onnx", "\"default\"")]);
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "one@1", "one.onnx", b"good");

    let verified = models::verify(dir.path(), &entries(&catalog));
    assert_eq!(verified.state(&"one@1".parse().unwrap()), ModelState::Ready);

    write(dir.path(), "one@1", "one.onnx", b"evil");
    let verified = models::verify(dir.path(), &entries(&catalog));

    assert_eq!(
        verified.state(&"one@1".parse().unwrap()),
        ModelState::ChecksumMismatch
    );
}

#[tokio::test]
async fn other_models_still_serve_when_one_is_bad() {
    let catalog = catalog(&[
        ("one@1", "one.onnx", "\"default\""),
        ("two@1", "two.onnx", "\"default\""),
    ]);
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "one@1", "one.onnx", b"good");
    write(dir.path(), "two@1", "two.onnx", b"evil");

    let verified = models::verify(dir.path(), &entries(&catalog));

    assert_eq!(verified.state(&"one@1".parse().unwrap()), ModelState::Ready);
    assert_eq!(
        verified.state(&"two@1".parse().unwrap()),
        ModelState::ChecksumMismatch
    );
}

#[tokio::test]
async fn test_models_refused_by_default() {
    let catalog = catalog(&[("test-tiny-clip@1", "visual.onnx", "\"test\"")]);
    let models = Models::Profile("test".to_owned());

    let refused = models::resolve(&catalog, &models, false).unwrap_err();
    assert!(
        matches!(refused, models::LoadError::TestModels(_)),
        "{refused}"
    );

    assert_eq!(models::resolve(&catalog, &models, true).unwrap().len(), 1);
}

#[test]
fn tiny_models_load_and_verify() {
    let catalog = Catalog::parse(include_str!("models/test-models.lock")).unwrap();
    catalog.validate().unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/models");
    let verified = models::verify(&root, &entries(&catalog));
    let environment = ort::init().build().unwrap();

    for model in &catalog.models {
        assert_eq!(
            verified.state(&model.key),
            ModelState::Ready,
            "{}",
            model.key
        );
        assert!(
            model.files.iter().map(|file| file.size).sum::<u64>() < 200_000,
            "{} exceeds the tiny-model size limit",
            model.key
        );
        for file in &model.files {
            let path = ModelSet::model_file(&root, &model.key, &file.name);
            if path
                .extension()
                .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("onnx"))
            {
                ort::session::Session::builder(&environment)
                    .unwrap()
                    .commit_from_file(path)
                    .unwrap();
            }
        }
    }
}

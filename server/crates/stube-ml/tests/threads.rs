//! `threads` holds for every session the worker opens.
//!
//! ONNX Runtime starts `threads - 1` threads per session and computes on the caller's thread
//! too. The test counts them in `/proc`, so it is the only one in this file: another test in
//! the same process would add its own.

#![cfg(target_os = "linux")]
#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

use axum::body::Bytes;
use stube_ml::config::Config;
use stube_ml::inference::InferenceSet;
use stube_ml_proto::catalog::{Catalog, CatalogEntry};

const LATER: Duration = Duration::from_secs(60 * 60);

fn running() -> BTreeSet<u32> {
    std::fs::read_dir("/proc/self/task")
        .unwrap()
        .map(|task| task.unwrap().file_name().to_str().unwrap().parse().unwrap())
        .collect()
}

fn started_since(before: &BTreeSet<u32>) -> usize {
    running().difference(before).count()
}

fn load(entry: &CatalogEntry, threads: usize) -> InferenceSet {
    let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/models");
    let config = Config {
        threads,
        ..Config::default()
    };
    let (worker, errors) = InferenceSet::load_with_config(&[entry], &models, &config);
    assert!(errors.is_empty(), "{errors:?}");
    worker
}

#[tokio::test]
async fn every_session_computes_with_the_configured_threads() {
    let catalog = Catalog::parse(include_str!("models/test-models.lock")).unwrap();
    let find = |key: &str| catalog.get(&key.parse().unwrap()).unwrap();
    let (pictures, faces) = (find("test-tiny-clip@1"), find("test-tiny-face@1"));
    let picture = Bytes::from_static(include_bytes!("fixtures/golden/cat-tabby.jpg"));
    // Neither the runtime of ONNX nor the thread that looks for faces counts as a new one.
    drop(load(pictures, 1));
    tokio::task::spawn_blocking(|| ()).await.unwrap();

    // Two numbers, because one of them may be what the machine would take by itself.
    for threads in [1, 5] {
        let per_session = threads - 1;

        let before = running();
        let worker = load(pictures, threads);
        assert_eq!(
            started_since(&before),
            2 * per_session,
            "text and picture sessions with {threads} threads"
        );

        assert_eq!(worker.unload_idle(Instant::now() + LATER).len(), 1);
        let before = running();
        let read = worker.images(&pictures.key, vec![picture.clone()]).await;
        assert!(read.unwrap()[0].is_ok());
        assert_eq!(
            started_since(&before),
            per_session,
            "picture session opened again with {threads} threads"
        );

        let before = running();
        let worker = load(faces, threads);
        assert_eq!(
            started_since(&before),
            2 * per_session,
            "both face sessions with {threads} threads"
        );

        assert_eq!(worker.unload_idle(Instant::now() + LATER).len(), 1);
        let before = running();
        let _ = worker.face_images(&faces.key, vec![picture.clone()]).await;
        assert_eq!(
            started_since(&before),
            2 * per_session,
            "both face sessions opened again with {threads} threads"
        );
    }
}

//! `stube-ml healthcheck` probes readiness within three seconds.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use stube_ml::auth::Token;
use stube_ml::healthcheck;
use stube_ml::http::{App, router as serve};
use stube_ml::metrics::Metrics;
use stube_ml::state::{ModelEntry, ModelSet};
use stube_ml_proto::catalog::Task;
use stube_ml_proto::wire::{FileDigest, ModelState};
use tokio::net::TcpListener;

fn app_router(state: ModelState) -> Router {
    let entry = ModelEntry {
        key: "clip-xlmr-b32@1".parse().unwrap(),
        task: Task::ImageText,
        dimension: 512,
        licence: "MIT".to_owned(),
        files: vec![FileDigest {
            name: "visual.onnx".to_owned(),
            sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".to_owned(),
        }],
    };
    let states = BTreeMap::from([(entry.key.clone(), state)]);
    serve(Arc::new(App {
        models: ModelSet::with_states(vec![entry], states),
        inference: None,
        token: Token::from_bytes(b"a-worker-token-of-at-least-32-bytes".to_vec()),
        metrics: Metrics::new(),
        version: "0.1.0".to_owned(),
    }))
}

async fn start(state: ModelState) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(axum::serve(listener, app_router(state)).into_future());
    addr.to_string()
}

#[tokio::test]
async fn exits_nonzero_when_not_ready() {
    let addr = start(ModelState::Missing).await;

    let error = healthcheck::probe(&addr).await.unwrap_err();

    assert!(
        matches!(error, healthcheck::ProbeError::Status(_, _)),
        "{error}"
    );
}

#[tokio::test]
async fn exits_zero_when_ready() {
    let addr = start(ModelState::Ready).await;

    healthcheck::probe(&addr).await.unwrap();
}

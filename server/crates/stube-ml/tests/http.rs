//! The worker's HTTP surface: readiness states, the bearer on `/v1`, digests and metrics.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::Value;
use stube_ml::auth::Token;
use stube_ml::http::{App, router};
use stube_ml::metrics::Metrics;
use stube_ml::state::{ModelEntry, ModelSet};
use stube_ml_proto::catalog::Task;
use stube_ml_proto::wire::{FileDigest, ModelState};
use tower::ServiceExt as _;

const TOKEN: &str = "a-worker-token-of-at-least-32-bytes";

fn entry() -> ModelEntry {
    ModelEntry {
        key: "clip-xlmr-b32@1".parse().unwrap(),
        task: Task::ImageText,
        dimension: 512,
        licence: "MIT".to_owned(),
        files: vec![FileDigest {
            name: "visual.onnx".to_owned(),
            sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".to_owned(),
        }],
    }
}

fn app(state: ModelState) -> Router {
    app_with(state, Metrics::new())
}

fn app_with(state: ModelState, metrics: Metrics) -> Router {
    let entries = vec![entry()];
    let states = BTreeMap::from([(entries[0].key.clone(), state)]);
    router(Arc::new(App {
        models: ModelSet::with_states(entries, states),
        token: Token::from_bytes(TOKEN.as_bytes().to_vec()),
        metrics,
        version: "0.1.0".to_owned(),
    }))
}

async fn get(app: Router, path: &str, bearer: Option<&str>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut request = Request::get(path);
    if let Some(bearer) = bearer {
        request = request.header("authorization", format!("Bearer {bearer}"));
    }
    let response = app
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, body)
}

fn json(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

#[tokio::test]
async fn ready_is_503_when_configured_model_missing() {
    let (status, _, body) = get(app(ModelState::Missing), "/readyz", None).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        json(&body)["type"],
        "urn:stube:problem:ml-worker:models-missing"
    );
    assert_eq!(json(&body)["models"][0], "clip-xlmr-b32@1");
}

#[tokio::test]
async fn ready_is_503_while_loading() {
    let (status, _, body) = get(app(ModelState::Loading), "/readyz", None).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        json(&body)["type"],
        "urn:stube:problem:ml-worker:models-loading"
    );
}

#[tokio::test]
async fn ready_when_loaded() {
    let (status, _, body) = get(app(ModelState::Ready), "/readyz", None).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["status"], "ready");
}

#[tokio::test]
async fn health_needs_no_token() {
    let (status, _, body) = get(app(ModelState::Missing), "/healthz", None).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["status"], "live");
}

#[tokio::test]
async fn missing_token_is_401_problem() {
    let (status, headers, body) = get(app(ModelState::Ready), "/v1/models", None).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(headers["www-authenticate"], "Bearer");
    assert_eq!(
        json(&body)["type"],
        "urn:stube:problem:ml-worker:unauthenticated"
    );
}

#[tokio::test]
async fn wrong_token_is_401_problem() {
    let wrong = "b".repeat(TOKEN.len());
    let (status, _, body) = get(app(ModelState::Ready), "/v1/models", Some(&wrong)).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        json(&body)["type"],
        "urn:stube:problem:ml-worker:unauthenticated"
    );
}

#[tokio::test]
async fn info_lists_file_digests() {
    let (status, _, body) = get(app(ModelState::Ready), "/v1/info", Some(TOKEN)).await;

    assert_eq!(status, StatusCode::OK);
    let info = json(&body);
    assert_eq!(info["api_version"], 1);
    assert_eq!(info["models"][0]["key"], "clip-xlmr-b32@1");
    assert_eq!(info["models"][0]["files"][0]["name"], "visual.onnx");
    assert_eq!(
        info["models"][0]["files"][0]["sha256"]
            .as_str()
            .unwrap()
            .len(),
        64
    );
}

#[tokio::test]
async fn info_needs_token() {
    let (status, _, _) = get(app(ModelState::Ready), "/v1/info", None).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn metrics_count_requests_by_outcome() {
    let metrics = Metrics::new();
    metrics.batch("clip-xlmr-b32@1", 8, 0.25);
    metrics.queue("clip-xlmr-b32@1", 0);
    metrics.loaded("clip-xlmr-b32@1", true);
    let app = app_with(ModelState::Ready, metrics);
    let _ = get(app.clone(), "/v1/models", Some(TOKEN)).await;
    let _ = get(app.clone(), "/v1/models", None).await;

    let (status, headers, body) = get(app, "/metrics", None).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers["content-type"],
        "application/openmetrics-text; version=1.0.0; charset=utf-8"
    );
    let text = String::from_utf8(body).unwrap();
    assert!(
        text.contains(r#"stube_ml_requests_total{endpoint="models",model="",outcome="ok"} 1"#),
        "{text}"
    );
    assert!(
        text.contains(r#"stube_ml_requests_total{endpoint="models",model="",outcome="error"} 1"#),
        "{text}"
    );
    for family in [
        "stube_ml_inference_seconds",
        "stube_ml_batch_size",
        "stube_ml_queue_depth",
        "stube_ml_model_loaded",
    ] {
        assert!(text.contains(family), "{family}: {text}");
    }
}

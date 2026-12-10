//! The worker's HTTP surface: readiness states, the bearer on `/v1`, digests and metrics.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::Value;
use stube_ml::auth::Token;
use stube_ml::http::{App, router};
use stube_ml::inference::InferenceSet;
use stube_ml::metrics::Metrics;
use stube_ml::state::{ModelEntry, ModelSet};
use stube_ml_proto::catalog::{ModelKey, Task};
use stube_ml_proto::wire::{FileDigest, ModelState, TextEmbeddingsRequest};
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
        inference: None,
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

async fn post(
    app: Router,
    path: &str,
    content_type: &str,
    body: Vec<u8>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let response = app
        .oneshot(
            Request::post(path)
                .header("authorization", format!("Bearer {TOKEN}"))
                .header(CONTENT_TYPE, content_type)
                .body(Body::from(body))
                .unwrap(),
        )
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

fn tiny_app() -> Router {
    tiny_app_with_limits(16, 64, std::time::Duration::from_millis(20))
}

fn tiny_app_with_limits(
    max_batch: usize,
    max_queue: usize,
    batch_wait: std::time::Duration,
) -> Router {
    router(tiny_app_state_with_limits(max_batch, max_queue, batch_wait))
}

fn tiny_app_state_with_limits(
    max_batch: usize,
    max_queue: usize,
    batch_wait: std::time::Duration,
) -> Arc<App> {
    let catalog =
        stube_ml_proto::catalog::Catalog::parse(include_str!("models/test-models.lock")).unwrap();
    let entries: Vec<_> = catalog
        .models
        .iter()
        .filter(|model| model.task == Task::ImageText)
        .collect();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/models");
    let models = stube_ml::models::verify(&root, &entries);
    let (inference, errors) =
        InferenceSet::load_with_limits(&entries, &root, max_batch, max_queue, batch_wait);
    assert!(errors.is_empty(), "{errors:?}");
    Arc::new(App {
        models,
        inference: Some(Arc::new(inference)),
        token: Token::from_bytes(TOKEN.as_bytes().to_vec()),
        metrics: Metrics::new(),
        version: "0.1.0".to_owned(),
    })
}

fn tiny_face_app(include_face: bool) -> Router {
    router(tiny_face_app_state(include_face))
}

fn tiny_face_app_state(include_face: bool) -> Arc<App> {
    tiny_face_app_state_with_limits(include_face, 16, 64, std::time::Duration::from_millis(20))
}

fn tiny_face_app_state_with_limits(
    include_face: bool,
    max_batch: usize,
    max_queue: usize,
    batch_wait: std::time::Duration,
) -> Arc<App> {
    let catalog =
        stube_ml_proto::catalog::Catalog::parse(include_str!("models/test-models.lock")).unwrap();
    let entries: Vec<_> = catalog
        .models
        .iter()
        .filter(|model| include_face || model.task == Task::ImageText)
        .collect();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/models");
    let models = stube_ml::models::verify(&root, &entries);
    let (inference, errors) =
        InferenceSet::load_with_limits(&entries, &root, max_batch, max_queue, batch_wait);
    assert!(errors.is_empty(), "{errors:?}");
    for entry in &entries {
        if inference.is_loaded(&entry.key) {
            models.set_state(&entry.key, ModelState::Ready);
        }
    }
    Arc::new(App {
        models,
        inference: Some(Arc::new(inference)),
        token: Token::from_bytes(TOKEN.as_bytes().to_vec()),
        metrics: Metrics::new(),
        version: "0.1.0".to_owned(),
    })
}

fn png(color: [u8; 3]) -> Vec<u8> {
    use image::ImageEncoder as _;
    let pixels = image::RgbImage::from_pixel(32, 32, image::Rgb(color));
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(&pixels, 32, 32, image::ExtendedColorType::Rgb8)
        .unwrap();
    bytes
}

fn multipart(model: &str, images: &[Vec<u8>]) -> (String, Vec<u8>) {
    let boundary = "stube-test-boundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{model}\r\n"
        )
        .as_bytes(),
    );
    for image in images {
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"image.png\"\r\nContent-Type: image/png\r\n\r\n").as_bytes());
        body.extend_from_slice(image);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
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
async fn ready_is_503_when_model_has_not_loaded_once() {
    let (status, _, body) = get(app(ModelState::Unloaded), "/readyz", None).await;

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
async fn inference_routes_need_token() {
    let response = tiny_app()
        .oneshot(
            Request::post("/v1/text-embeddings")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"model":"test-tiny-clip@1","texts":["red"]}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()["www-authenticate"], "Bearer");
}

#[tokio::test]
async fn faces_response_has_box_landmarks_and_embedding() {
    use image::ImageEncoder as _;

    let mut image = image::RgbImage::from_pixel(32, 32, image::Rgb([0, 0, 0]));
    for (x0, x1) in [(0, 8), (16, 24)] {
        for y in 0..8 {
            for x in x0..x1 {
                image.put_pixel(x, y, image::Rgb([0, 0, 255]));
            }
        }
    }
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(&image, 32, 32, image::ExtendedColorType::Rgb8)
        .unwrap();
    let (content_type, body) = multipart("test-tiny-face@1", &[bytes]);
    let (status, _, body) = post(tiny_face_app(true), "/v1/faces", &content_type, body).await;
    let response = json(&body);

    assert_eq!(status, StatusCode::OK);
    assert_eq!(response["results"][0]["width"], 32);
    let faces = response["results"][0]["faces"].as_array().unwrap();
    assert_eq!(faces.len(), 2);
    for face in faces {
        assert_eq!(face["box"].as_array().unwrap().len(), 4);
        assert_eq!(face["landmarks"].as_array().unwrap().len(), 5);
        assert_eq!(face["embedding"].as_array().unwrap().len(), 16);
        assert!(face["score"].as_f64().unwrap() >= 0.9);
        assert!((0.0..=1.0).contains(&face["quality"].as_f64().unwrap()));
        let embedding: Vec<f32> = serde_json::from_value(face["embedding"].clone()).unwrap();
        let norm = embedding
            .iter()
            .map(|value| value * value)
            .sum::<f32>()
            .sqrt();
        assert!((norm - 1.0).abs() < 1e-3);
    }
}

#[tokio::test]
async fn face_model_required_for_faces_route() {
    let image = png([0, 0, 255]);
    let (content_type, body) = multipart("test-tiny-face@1", &[image]);
    let (status, _, body) = post(tiny_face_app(false), "/v1/faces", &content_type, body).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        json(&body)["type"],
        "urn:stube:problem:ml-worker:model-unavailable"
    );
}

#[tokio::test]
async fn full_face_queue_is_503_with_retry_after() {
    let app = router(tiny_face_app_state_with_limits(
        true,
        16,
        1,
        std::time::Duration::from_millis(250),
    ));
    let (content_type, body) = multipart("test-tiny-face@1", &[png([255, 0, 0])]);
    let first_app = app.clone();
    let first =
        tokio::spawn(async move { post(first_app, "/v1/faces", &content_type, body).await });
    tokio::time::sleep(std::time::Duration::from_millis(15)).await;

    let (content_type, body) = multipart("test-tiny-face@1", &[png([0, 0, 255])]);
    let (status, headers, body) = post(app, "/v1/faces", &content_type, body).await;
    let first_result = first.await.unwrap();

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(headers["retry-after"], "5");
    assert_eq!(
        json(&body)["type"],
        "urn:stube:problem:ml-worker:overloaded"
    );
    assert_eq!(first_result.0, StatusCode::OK);
}

#[tokio::test]
async fn image_batch_returns_one_result_per_image() {
    let (content_type, body) = multipart("test-tiny-clip@1", &[png([255, 0, 0]), png([0, 0, 255])]);
    let (status, _, body) = post(tiny_app(), "/v1/image-embeddings", &content_type, body).await;
    let response = json(&body);

    assert_eq!(status, StatusCode::OK);
    assert_eq!(response["results"].as_array().unwrap().len(), 2);
    for result in response["results"].as_array().unwrap() {
        let values: Vec<f32> = serde_json::from_value(result["embedding"].clone()).unwrap();
        assert_eq!(values.len(), 16);
        assert!(values.iter().all(|value| value.is_finite()));
        let norm = values.iter().map(|value| value * value).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-3);
    }
}

#[tokio::test]
async fn configured_max_batch_is_enforced_and_reported() {
    let (content_type, body) = multipart("test-tiny-clip@1", &[png([255, 0, 0]), png([0, 0, 255])]);
    let (status, _, body) = post(
        tiny_app_with_limits(1, 64, std::time::Duration::from_millis(20)),
        "/v1/image-embeddings",
        &content_type,
        body,
    )
    .await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(json(&body)["max_batch"], 1);
}

#[tokio::test]
async fn full_queue_is_503_with_retry_after() {
    let app = tiny_app_with_limits(16, 1, std::time::Duration::from_millis(250));
    let (content_type, body) = multipart("test-tiny-clip@1", &[png([255, 0, 0])]);
    let first_app = app.clone();
    let first =
        tokio::spawn(
            async move { post(first_app, "/v1/image-embeddings", &content_type, body).await },
        );
    tokio::time::sleep(std::time::Duration::from_millis(15)).await;

    let (content_type, body) = multipart("test-tiny-clip@1", &[png([0, 0, 255])]);
    let (status, headers, body) = post(app, "/v1/image-embeddings", &content_type, body).await;
    let first_result = first.await.unwrap();

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(headers["retry-after"], "5");
    assert_eq!(
        json(&body)["type"],
        "urn:stube:problem:ml-worker:overloaded"
    );
    assert_eq!(first_result.0, StatusCode::OK);
}

#[tokio::test]
async fn unloaded_model_reloads_on_next_request() {
    let app = tiny_face_app_state(true);
    let text_key: ModelKey = "test-tiny-clip@1".parse().unwrap();
    let key: ModelKey = "test-tiny-face@1".parse().unwrap();
    let unloaded = app
        .inference
        .as_ref()
        .unwrap()
        .unload_idle(std::time::Instant::now() + std::time::Duration::from_secs(16 * 60));
    assert_eq!(unloaded.len(), 2, "unloaded inference models: {unloaded:?}");
    assert!(
        unloaded.contains(&text_key),
        "visual tower was not unloaded"
    );
    assert!(unloaded.contains(&key), "face model was not unloaded");
    app.models.set_state(&text_key, ModelState::Unloaded);
    app.models.set_state(&key, ModelState::Unloaded);
    assert!(app.models.ready().is_ok());

    let text_request = TextEmbeddingsRequest {
        model: text_key.clone(),
        texts: vec!["warm text query".to_owned()],
    };
    let (status, _, _) = post(
        router(Arc::clone(&app)),
        "/v1/text-embeddings",
        "application/json",
        serde_json::to_vec(&text_request).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, body) = get(router(Arc::clone(&app)), "/v1/models", Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    let response = json(&body);
    let statuses = response["models"].as_array().unwrap();
    let text_model = statuses
        .iter()
        .find(|model| model["key"] == text_key.to_string())
        .unwrap();
    assert_eq!(text_model["state"], "unloaded");

    let (content_type, body) = multipart("test-tiny-face@1", &[png([255, 0, 0])]);
    let (status, _, body) = post(router(Arc::clone(&app)), "/v1/faces", &content_type, body).await;

    assert_eq!(status, StatusCode::OK);
    assert!(json(&body)["results"][0]["faces"].is_array());
    assert_eq!(app.models.state(&key), ModelState::Ready);
}

#[tokio::test]
async fn corrupt_image_fails_alone() {
    let (content_type, body) = multipart(
        "test-tiny-clip@1",
        &[png([255, 0, 0]), b"\x89PNG\r\n\x1a\n".to_vec()],
    );
    let (status, _, body) = post(tiny_app(), "/v1/image-embeddings", &content_type, body).await;
    let response = json(&body);

    assert_eq!(status, StatusCode::OK);
    assert!(response["results"][0]["embedding"].is_array());
    assert_eq!(response["results"][1]["error"], "image-invalid");
}

#[tokio::test]
async fn unknown_model_is_404_problem() {
    let (content_type, body) = multipart("not-installed@1", &[png([255, 0, 0])]);
    let (status, _, body) = post(tiny_app(), "/v1/image-embeddings", &content_type, body).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        json(&body)["type"],
        "urn:stube:problem:ml-worker:model-unavailable"
    );
}

#[tokio::test]
async fn too_many_images_is_413() {
    let images = vec![png([255, 0, 0]); 17];
    let (content_type, body) = multipart("test-tiny-clip@1", &images);
    let (status, _, body) = post(tiny_app(), "/v1/image-embeddings", &content_type, body).await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        json(&body)["type"],
        "urn:stube:problem:ml-worker:batch-too-large"
    );
    assert_eq!(json(&body)["max_batch"], 16);
}

#[tokio::test]
async fn text_embeddings_share_space_with_images() {
    let router = tiny_app();
    let (content_type, body) = multipart("test-tiny-clip@1", &[png([255, 0, 0]), png([0, 0, 255])]);
    let (image_status, _, image_body) =
        post(router.clone(), "/v1/image-embeddings", &content_type, body).await;
    let images = json(&image_body)["results"].as_array().unwrap().clone();
    let request = serde_json::to_vec(&TextEmbeddingsRequest {
        model: "test-tiny-clip@1".parse().unwrap(),
        texts: vec!["red".to_owned(), "blue".to_owned()],
    })
    .unwrap();
    let (text_status, _, text_body) =
        post(router, "/v1/text-embeddings", "application/json", request).await;
    let texts = json(&text_body)["embeddings"].as_array().unwrap().clone();

    assert_eq!(image_status, StatusCode::OK);
    assert_eq!(text_status, StatusCode::OK);
    assert_eq!(texts.len(), 2);
    assert_eq!(images.len(), 2);
    let image_embedding: Vec<f32> = serde_json::from_value(images[0]["embedding"].clone()).unwrap();
    let blue_embedding: Vec<f32> = serde_json::from_value(images[1]["embedding"].clone()).unwrap();
    let red_text: Vec<f32> = serde_json::from_value(texts[0].clone()).unwrap();
    let blue_text: Vec<f32> = serde_json::from_value(texts[1].clone()).unwrap();
    assert_eq!(image_embedding.len(), red_text.len());
    let red_image_score: f32 = image_embedding
        .iter()
        .zip(&red_text)
        .map(|(left, right)| left * right)
        .sum();
    let blue_image_score: f32 = blue_embedding
        .iter()
        .zip(&red_text)
        .map(|(left, right)| left * right)
        .sum();
    let blue_text_on_red_image: f32 = image_embedding
        .iter()
        .zip(&blue_text)
        .map(|(left, right)| left * right)
        .sum();
    let blue_text_score: f32 = blue_embedding
        .iter()
        .zip(blue_text)
        .map(|(left, right)| left * right)
        .sum();
    assert!(
        red_image_score > blue_image_score,
        "red text should rank the red image first: red={red_image_score}, blue={blue_image_score}"
    );
    assert!(
        blue_text_score > blue_text_on_red_image,
        "blue text should rank the blue image first: blue={blue_text_score}, red={blue_text_on_red_image}"
    );
}

#[tokio::test]
async fn empty_text_is_400_with_pointer() {
    let body = br#"{"model":"test-tiny-clip@1","texts":[""]}"#.to_vec();
    let (status, _, body) = post(tiny_app(), "/v1/text-embeddings", "application/json", body).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        json(&body)["type"],
        "urn:stube:problem:ml-worker:validation"
    );
    assert_eq!(json(&body)["errors"][0]["pointer"], "/texts/0");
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

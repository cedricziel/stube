//! The worker's HTTP surface (photo-intelligence design D3): health and readiness
//! without a token, `/v1` behind the bearer, and `OpenMetrics` without content.

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Multipart, Request, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use stube_ml_proto::catalog::{ModelKey, Task};
use stube_ml_proto::wire::{
    Health, ImageEmbeddings, ImageError as WireImageError, ImageResult, Models, Problem, Ready,
    TextEmbeddings, TextEmbeddingsRequest, WorkerProblem,
};

use crate::auth::Token;
use crate::inference::{InferenceError, InferenceSet};
use crate::metrics::Metrics;
use crate::state::ModelSet;

/// The worker's shared state.
#[derive(Debug)]
pub struct App {
    /// The configured models.
    pub models: ModelSet,
    /// Loaded image-text inference sessions.
    pub inference: Option<InferenceSet>,
    /// The bearer token.
    pub token: Token,
    /// The metrics.
    pub metrics: Metrics,
    /// The worker's version.
    pub version: String,
}

/// The router serving `app`.
pub fn router(app: Arc<App>) -> Router {
    let v1 = Router::new()
        .route("/v1/info", get(info))
        .route("/v1/models", get(models))
        .route(
            "/v1/image-embeddings",
            post(image_embeddings).layer(DefaultBodyLimit::max(600 * 1024 * 1024)),
        )
        .route("/v1/text-embeddings", post(text_embeddings))
        .route_layer(axum::middleware::from_fn_with_state(
            Arc::clone(&app),
            crate::auth::require_bearer,
        ));
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(metrics))
        .merge(v1)
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&app),
            count_requests,
        ))
        .with_state(app)
}

/// `GET /healthz`.
async fn healthz() -> Json<Health> {
    Json(Health::live())
}

/// `GET /readyz`.
async fn readyz(State(app): State<Arc<App>>) -> Response {
    match app.models.ready() {
        Ok(()) => Json(Ready::new()).into_response(),
        Err(problem) => problem_response(problem.wire(), StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// `GET /v1/info`.
async fn info(State(app): State<Arc<App>>) -> Json<stube_ml_proto::wire::Info> {
    Json(app.models.info(&app.version))
}

/// `GET /v1/models`.
async fn models(State(app): State<Arc<App>>) -> Json<Models> {
    Json(app.models.models())
}

async fn image_embeddings(State(app): State<Arc<App>>, mut multipart: Multipart) -> Response {
    let mut model_key = None;
    let mut images = Vec::new();
    loop {
        let Ok(next) = multipart.next_field().await else {
            return validation_problem("/", "malformed multipart body");
        };
        let Some(field) = next else { break };
        match field.name() {
            Some("model") => {
                let Ok(value) = field.text().await else {
                    return validation_problem("/model", "model must be text");
                };
                if model_key.replace(value.parse::<ModelKey>()).is_some() {
                    return validation_problem("/model", "model must appear once");
                }
            }
            Some("image") => {
                match field.bytes().await {
                    Ok(bytes) => images.push(bytes),
                    Err(_) => images.push(axum::body::Bytes::new()),
                }
                if images.len() > MAX_BATCH {
                    let mut body =
                        problem(WorkerProblem::BatchTooLarge, StatusCode::PAYLOAD_TOO_LARGE);
                    body.max_batch = Some(MAX_BATCH);
                    return problem_response(body, StatusCode::PAYLOAD_TOO_LARGE);
                }
            }
            Some(_) => return validation_problem("/", "unexpected multipart field"),
            None => return validation_problem("/", "multipart field has no name"),
        }
    }
    let Some(Ok(key)) = model_key else {
        return validation_problem("/model", "model must be a catalog key");
    };
    if images.is_empty() {
        return validation_problem("/image", "at least one image is required");
    }
    let Some(entry) = app
        .models
        .entries()
        .iter()
        .find(|entry| entry.key == key && entry.task == Task::ImageText)
    else {
        return model_unavailable();
    };
    if app.models.state(&entry.key) != stube_ml_proto::wire::ModelState::Ready {
        return model_unavailable();
    }
    let Some(inference) = &app.inference else {
        return model_unavailable();
    };
    let mut results = Vec::with_capacity(images.len());
    for bytes in images {
        let result = match inference.image(&key, &bytes) {
            Ok(embedding) => ImageResult::Embedding { embedding },
            Err(InferenceError::Image(
                crate::preprocess::ImageError::TooLarge
                | crate::preprocess::ImageError::TooManyBytes,
            )) => ImageResult::Failed {
                error: WireImageError::TooLarge,
            },
            Err(InferenceError::Image(crate::preprocess::ImageError::Invalid)) => {
                ImageResult::Failed {
                    error: WireImageError::Invalid,
                }
            }
            Err(InferenceError::Image(
                crate::preprocess::ImageError::InvalidConfig
                | crate::preprocess::ImageError::Unsupported,
            )) => ImageResult::Failed {
                error: WireImageError::Unsupported,
            },
            Err(_) => {
                return problem_response(
                    problem(WorkerProblem::Internal, StatusCode::INTERNAL_SERVER_ERROR),
                    StatusCode::INTERNAL_SERVER_ERROR,
                );
            }
        };
        results.push(result);
    }
    Json(ImageEmbeddings {
        model: key,
        results,
    })
    .into_response()
}

async fn text_embeddings(
    State(app): State<Arc<App>>,
    Json(request): Json<TextEmbeddingsRequest>,
) -> Response {
    if request.texts.is_empty() || request.texts.len() > 32 {
        let index = request.texts.len().min(32);
        return validation_problem(
            &format!("/texts/{index}"),
            "texts must contain 1 to 32 entries",
        );
    }
    if let Some((index, _)) = request
        .texts
        .iter()
        .enumerate()
        .find(|(_, text)| text.is_empty() || text.chars().count() > 1_000)
    {
        return validation_problem(
            &format!("/texts/{index}"),
            "text must contain 1 to 1000 characters",
        );
    }
    let Some(entry) = app
        .models
        .entries()
        .iter()
        .find(|entry| entry.key == request.model && entry.task == Task::ImageText)
    else {
        return model_unavailable();
    };
    if app.models.state(&entry.key) != stube_ml_proto::wire::ModelState::Ready {
        return model_unavailable();
    }
    let Some(inference) = &app.inference else {
        return model_unavailable();
    };
    match inference.texts(&request.model, &request.texts) {
        Ok(embeddings) => Json(TextEmbeddings {
            model: request.model,
            embeddings,
        })
        .into_response(),
        Err(InferenceError::Unavailable) => model_unavailable(),
        Err(_) => problem_response(
            problem(WorkerProblem::Internal, StatusCode::INTERNAL_SERVER_ERROR),
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
    }
}

const MAX_BATCH: usize = 16;

fn validation_problem(pointer: &str, detail: &str) -> Response {
    let mut response = (
        StatusCode::BAD_REQUEST,
        Json(json!({
            "type": "urn:stube:problem:ml-worker:validation",
            "title": "validation",
            "status": 400,
            "detail": detail,
            "errors": [{"pointer": pointer, "detail": detail}]
        })),
    )
        .into_response();
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/problem+json"),
    );
    response
}

fn model_unavailable() -> Response {
    problem_response(
        problem(WorkerProblem::ModelUnavailable, StatusCode::NOT_FOUND),
        StatusCode::NOT_FOUND,
    )
}

/// `GET /metrics`.
async fn metrics(State(app): State<Arc<App>>) -> Response {
    (
        StatusCode::OK,
        [(
            CONTENT_TYPE,
            HeaderValue::from_static("application/openmetrics-text; version=1.0.0; charset=utf-8"),
        )],
        app.metrics.encode(),
    )
        .into_response()
}

/// Counts every request by endpoint and outcome.
async fn count_requests(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    let endpoint = endpoint(request.uri().path());
    let response = next.run(request).await;
    let outcome = if response.status().is_success() {
        "ok"
    } else {
        "error"
    };
    app.metrics.request(endpoint, "", outcome);
    response
}

/// The metric label of `path`.
fn endpoint(path: &str) -> &'static str {
    match path {
        "/healthz" => "healthz",
        "/readyz" => "readyz",
        "/metrics" => "metrics",
        "/v1/info" => "info",
        "/v1/models" => "models",
        "/v1/image-embeddings" => "image-embeddings",
        "/v1/text-embeddings" => "text-embeddings",
        "/v1/faces" => "faces",
        _ => "other",
    }
}

/// `problem` as an RFC 9457 response with the worker's type.
pub fn problem_response(problem: Problem, status: StatusCode) -> Response {
    let mut response = (status, Json(problem)).into_response();
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/problem+json"),
    );
    response
}

/// A problem of `kind` answering `status`.
#[must_use]
pub fn problem(kind: WorkerProblem, status: StatusCode) -> Problem {
    Problem {
        type_uri: kind.type_uri(),
        title: kind.slug().replace('-', " "),
        status: status.as_u16(),
        detail: None,
        models: None,
        max_batch: None,
    }
}

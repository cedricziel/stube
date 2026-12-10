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
    FaceResult, Faces, Health, ImageEmbeddings, ImageError as WireImageError, ImageResult, Models,
    Problem, Ready, TextEmbeddings, TextEmbeddingsRequest, WorkerProblem,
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
    pub inference: Option<Arc<InferenceSet>>,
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
        .route(
            "/v1/faces",
            post(faces).layer(DefaultBodyLimit::max(600 * 1024 * 1024)),
        )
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

async fn image_embeddings(State(app): State<Arc<App>>, multipart: Multipart) -> Response {
    let Some(inference) = &app.inference else {
        return model_unavailable();
    };
    let form = match parse_image_form(multipart, inference.max_batch()).await {
        Ok(form) => form,
        Err(response) => return response,
    };
    let Some(key) = form.model.and_then(|model| model.parse::<ModelKey>().ok()) else {
        return validation_problem("/model", "model must be a catalog key");
    };
    let images = form.images;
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
    let state = app.models.state(&entry.key);
    if !matches!(
        state,
        stube_ml_proto::wire::ModelState::Ready | stube_ml_proto::wire::ModelState::Unloaded
    ) {
        return model_state_problem(state);
    }
    let mut indexed = Vec::with_capacity(images.len());
    let mut valid = Vec::new();
    for bytes in images {
        if let Some(bytes) = bytes {
            indexed.push(None);
            valid.push(bytes);
        } else {
            indexed.push(Some(ImageResult::Failed {
                error: WireImageError::TooLarge,
            }));
        }
    }
    if !valid.is_empty() {
        let output = inference.images(&key, valid).await;
        sync_model_states(&app);
        let outputs = match output {
            Ok(outputs) => outputs,
            Err(crate::batch::BatchError::Overloaded) => return overloaded_problem(),
            Err(crate::batch::BatchError::BatchTooLarge) => {
                let mut body = problem(WorkerProblem::BatchTooLarge, StatusCode::PAYLOAD_TOO_LARGE);
                body.max_batch = Some(inference.max_batch());
                return problem_response(body, StatusCode::PAYLOAD_TOO_LARGE);
            }
            Err(crate::batch::BatchError::MemoryLimit) => return memory_limit_problem(),
            Err(crate::batch::BatchError::Closed) => return model_unavailable(),
        };
        let mut outputs = outputs.into_iter();
        for result in indexed.iter_mut().filter(|result| result.is_none()) {
            let Some(output) = outputs.next() else {
                return internal_problem_response();
            };
            let Some(mapped) = map_image_result(output) else {
                return internal_problem_response();
            };
            *result = Some(mapped);
        }
        if outputs.next().is_some() {
            return internal_problem_response();
        }
    }
    let Some(results) = indexed.into_iter().collect::<Option<Vec<_>>>() else {
        return internal_problem_response();
    };
    Json(ImageEmbeddings {
        model: key,
        results,
    })
    .into_response()
}

fn map_image_result(output: Result<Vec<f32>, InferenceError>) -> Option<ImageResult> {
    match output {
        Ok(embedding) => Some(ImageResult::Embedding { embedding }),
        Err(InferenceError::Image(
            crate::preprocess::ImageError::TooLarge | crate::preprocess::ImageError::TooManyBytes,
        )) => Some(ImageResult::Failed {
            error: WireImageError::TooLarge,
        }),
        Err(InferenceError::Image(crate::preprocess::ImageError::Invalid)) => {
            Some(ImageResult::Failed {
                error: WireImageError::Invalid,
            })
        }
        Err(InferenceError::Image(
            crate::preprocess::ImageError::InvalidConfig
            | crate::preprocess::ImageError::Unsupported,
        )) => Some(ImageResult::Failed {
            error: WireImageError::Unsupported,
        }),
        Err(_) => None,
    }
}

fn internal_problem_response() -> Response {
    problem_response(
        problem(WorkerProblem::Internal, StatusCode::INTERNAL_SERVER_ERROR),
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

struct ImageForm {
    model: Option<String>,
    images: Vec<Option<axum::body::Bytes>>,
}

async fn parse_image_form(
    mut multipart: Multipart,
    max_batch: usize,
) -> Result<ImageForm, Response> {
    let mut model = None;
    let mut images = Vec::new();
    loop {
        let Ok(next) = multipart.next_field().await else {
            return Err(validation_problem("/", "malformed multipart body"));
        };
        let Some(mut field) = next else { break };
        match field.name() {
            Some("model") => {
                if model.is_some() {
                    return Err(validation_problem("/model", "model must appear once"));
                }
                model = Some(read_model_field(&mut field).await?);
            }
            Some("image") => {
                if images.len() == max_batch {
                    let mut body =
                        problem(WorkerProblem::BatchTooLarge, StatusCode::PAYLOAD_TOO_LARGE);
                    body.max_batch = Some(max_batch);
                    return Err(problem_response(body, StatusCode::PAYLOAD_TOO_LARGE));
                }
                images.push(read_image_field(&mut field).await?);
            }
            Some(_) => return Err(validation_problem("/", "unexpected multipart field")),
            None => return Err(validation_problem("/", "multipart field has no name")),
        }
    }
    Ok(ImageForm { model, images })
}

async fn read_model_field(
    field: &mut axum::extract::multipart::Field<'_>,
) -> Result<String, Response> {
    let mut value = Vec::new();
    loop {
        let chunk = match field.chunk().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(_) => return Err(validation_problem("/model", "model must be text")),
        };
        if value.len() + chunk.len() > MAX_MODEL_FIELD_BYTES {
            return Err(validation_problem("/model", "model key is too long"));
        }
        value.extend_from_slice(&chunk);
    }
    String::from_utf8(value).map_err(|_| validation_problem("/model", "model must be text"))
}

async fn read_image_field(
    field: &mut axum::extract::multipart::Field<'_>,
) -> Result<Option<axum::body::Bytes>, Response> {
    let mut bytes = Vec::new();
    let mut too_large = false;
    loop {
        let chunk = match field.chunk().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(_) => {
                return Err(validation_problem("/image", "multipart image is malformed"));
            }
        };
        if too_large {
            continue;
        }
        if bytes.len() + chunk.len() > crate::preprocess::MAX_IMAGE_BYTES {
            bytes.clear();
            too_large = true;
        } else {
            bytes.extend_from_slice(&chunk);
        }
    }
    Ok((!too_large).then(|| axum::body::Bytes::from(bytes)))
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
    let Some(inference) = &app.inference else {
        return model_unavailable();
    };
    let state = app.models.state(&entry.key);
    if !matches!(
        state,
        stube_ml_proto::wire::ModelState::Ready | stube_ml_proto::wire::ModelState::Unloaded
    ) {
        return model_state_problem(state);
    }
    let result = inference.texts(&request.model, &request.texts).await;
    sync_model_states(&app);
    match result {
        Ok(results) => match results.into_iter().collect::<Result<Vec<_>, _>>() {
            Ok(embeddings) => Json(TextEmbeddings {
                model: request.model,
                embeddings,
            })
            .into_response(),
            Err(_) => problem_response(
                problem(WorkerProblem::Internal, StatusCode::INTERNAL_SERVER_ERROR),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
        },
        Err(crate::batch::BatchError::Overloaded) => overloaded_problem(),
        Err(crate::batch::BatchError::BatchTooLarge) => {
            validation_problem("/texts", "texts must contain 1 to 32 entries")
        }
        Err(crate::batch::BatchError::MemoryLimit) => memory_limit_problem(),
        Err(crate::batch::BatchError::Closed) => model_unavailable(),
    }
}

async fn faces(State(app): State<Arc<App>>, multipart: Multipart) -> Response {
    let Some(inference) = &app.inference else {
        return model_unavailable();
    };
    let form = match parse_image_form(multipart, inference.max_batch()).await {
        Ok(form) => form,
        Err(response) => return response,
    };
    let Some(key) = form.model.and_then(|model| model.parse::<ModelKey>().ok()) else {
        return validation_problem("/model", "model must be a catalog key");
    };
    if form.images.is_empty() {
        return validation_problem("/image", "at least one image is required");
    }
    let Some(entry) = app
        .models
        .entries()
        .iter()
        .find(|entry| entry.key == key && entry.task == Task::Face)
    else {
        return model_unavailable();
    };
    let state = app.models.state(&entry.key);
    if !matches!(
        state,
        stube_ml_proto::wire::ModelState::Ready | stube_ml_proto::wire::ModelState::Unloaded
    ) {
        return model_state_problem(state);
    }
    let mut results = Vec::with_capacity(form.images.len());
    let mut images = Vec::with_capacity(form.images.len());
    let mut positions = Vec::with_capacity(form.images.len());
    for (position, bytes) in form.images.into_iter().enumerate() {
        if let Some(bytes) = bytes {
            positions.push(position);
            images.push(bytes);
        } else {
            results.push((
                position,
                FaceResult::Failed {
                    error: WireImageError::TooLarge,
                },
            ));
        }
    }
    if !images.is_empty() {
        let inference_results = inference.face_images(&key, images).await;
        sync_model_states(&app);
        let inference_results = match inference_results {
            Ok(results) => results,
            Err(crate::batch::BatchError::Overloaded) => return overloaded_problem(),
            Err(crate::batch::BatchError::BatchTooLarge) => {
                return validation_problem("/images", "images exceed the model batch limit");
            }
            Err(crate::batch::BatchError::MemoryLimit) => return memory_limit_problem(),
            Err(crate::batch::BatchError::Closed) => return model_unavailable(),
        };
        for (position, inference_result) in positions.into_iter().zip(inference_results) {
            let result = match inference_result {
                Ok((width, height, faces)) => FaceResult::Faces {
                    width,
                    height,
                    faces,
                },
                Err(crate::faces::FaceError::Image(
                    crate::preprocess::ImageError::TooLarge
                    | crate::preprocess::ImageError::TooManyBytes,
                )) => FaceResult::Failed {
                    error: WireImageError::TooLarge,
                },
                Err(crate::faces::FaceError::Image(crate::preprocess::ImageError::Invalid)) => {
                    FaceResult::Failed {
                        error: WireImageError::Invalid,
                    }
                }
                Err(crate::faces::FaceError::Image(
                    crate::preprocess::ImageError::Unsupported
                    | crate::preprocess::ImageError::InvalidConfig,
                )) => FaceResult::Failed {
                    error: WireImageError::Unsupported,
                },
                Err(crate::faces::FaceError::Unavailable) => return model_unavailable(),
                Err(crate::faces::FaceError::MemoryLimit) => return memory_limit_problem(),
                Err(crate::faces::FaceError::Runtime(_)) => {
                    return problem_response(
                        problem(WorkerProblem::Internal, StatusCode::INTERNAL_SERVER_ERROR),
                        StatusCode::INTERNAL_SERVER_ERROR,
                    );
                }
            };
            results.push((position, result));
        }
    }
    results.sort_by_key(|(position, _)| *position);
    Json(Faces {
        model: key,
        results: results.into_iter().map(|(_, result)| result).collect(),
    })
    .into_response()
}

const MAX_MODEL_FIELD_BYTES: usize = 256;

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

fn memory_limit_problem() -> Response {
    problem_response(
        problem(WorkerProblem::MemoryLimit, StatusCode::SERVICE_UNAVAILABLE),
        StatusCode::SERVICE_UNAVAILABLE,
    )
}

fn model_state_problem(state: stube_ml_proto::wire::ModelState) -> Response {
    let kind = match state {
        stube_ml_proto::wire::ModelState::ChecksumMismatch => WorkerProblem::ChecksumMismatch,
        stube_ml_proto::wire::ModelState::Loading => WorkerProblem::ModelsLoading,
        stube_ml_proto::wire::ModelState::Missing
        | stube_ml_proto::wire::ModelState::Ready
        | stube_ml_proto::wire::ModelState::Unloaded => WorkerProblem::ModelUnavailable,
    };
    let status = if kind == WorkerProblem::ModelUnavailable {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    problem_response(problem(kind, status), status)
}

fn sync_model_states(app: &App) {
    let Some(inference) = &app.inference else {
        return;
    };
    for entry in app.models.entries() {
        let loaded = inference.is_loaded(&entry.key);
        let state = app.models.state(&entry.key);
        if loaded {
            app.models
                .set_state(&entry.key, stube_ml_proto::wire::ModelState::Ready);
        } else if matches!(
            state,
            stube_ml_proto::wire::ModelState::Ready | stube_ml_proto::wire::ModelState::Unloaded
        ) {
            app.models
                .set_state(&entry.key, stube_ml_proto::wire::ModelState::Unloaded);
        }
        app.metrics.loaded(entry.key.id(), loaded);
    }
}

fn overloaded_problem() -> Response {
    let mut response = problem_response(
        problem(WorkerProblem::Overloaded, StatusCode::SERVICE_UNAVAILABLE),
        StatusCode::SERVICE_UNAVAILABLE,
    );
    response.headers_mut().insert(
        axum::http::header::RETRY_AFTER,
        HeaderValue::from_static("5"),
    );
    response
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

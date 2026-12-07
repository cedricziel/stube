//! The worker's HTTP surface (photo-intelligence design D3): health and readiness
//! without a token, `/v1` behind the bearer, and `OpenMetrics` without content.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use stube_ml_proto::wire::{Health, Models, Problem, Ready, WorkerProblem};

use crate::auth::Token;
use crate::metrics::Metrics;
use crate::state::ModelSet;

/// The worker's shared state.
#[derive(Debug)]
pub struct App {
    /// The configured models.
    pub models: ModelSet,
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

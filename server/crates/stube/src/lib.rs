//! HTTP surface of the Stube server.

use std::sync::Arc;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};
use stube_core::Registry;

/// Builds the HTTP router serving the given modules.
pub fn app(registry: Registry) -> Router {
    Router::new()
        .route("/healthz", get(|| async { Json(json!({"status": "ok"})) }))
        .route("/.well-known/stube", get(discovery))
        .with_state(Arc::new(registry))
}

async fn discovery(State(registry): State<Arc<Registry>>) -> Json<Value> {
    Json(json!({
        "name": "stube",
        "version": env!("CARGO_PKG_VERSION"),
        "modules": registry.manifests(),
    }))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use stube_core::{Manifest, Module};
    use tower::ServiceExt;

    use super::*;

    struct Files;

    impl Module for Files {
        fn manifest(&self) -> Manifest {
            Manifest {
                id: "files",
                version: "0.1.0",
            }
        }
    }

    async fn get(app: Router, uri: &str) -> (StatusCode, Value) {
        let response = app
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    #[tokio::test]
    async fn discovery_document_lists_enabled_modules() {
        let mut registry = Registry::default();
        registry.register(Box::new(Files)).unwrap();

        let (status, body) = get(app(registry), "/.well-known/stube").await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body["modules"],
            json!([{"id": "files", "version": "0.1.0"}])
        );
        assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    }

    #[tokio::test]
    async fn health_endpoint_reports_ok() {
        let (status, _) = get(app(Registry::default()), "/healthz").await;

        assert_eq!(status, StatusCode::OK);
    }
}

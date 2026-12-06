//! HTTP surface of the Stube server.

pub mod config;
pub mod core_module;

use std::any::Any;
use std::sync::Arc;

use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};
use stube_sdk::{CoreProblem, Problem, Registry};
use tower_http::catch_panic::CatchPanicLayer;

/// Builds the HTTP router serving the given modules.
pub fn app(registry: Registry) -> Router {
    let router = Router::new()
        .route("/healthz", get(|| async { Json(json!({"status": "ok"})) }))
        .route("/.well-known/stube", get(discovery))
        .with_state(Arc::new(registry));
    with_problem_handling(router)
}

/// Turns unmatched routes, unsupported methods and panics into problem responses.
/// Apply it last: axum's method fallback and layers cover only routes already added.
fn with_problem_handling(router: Router) -> Router {
    router
        .fallback(|| async { Problem::core(CoreProblem::NotFound) })
        .method_not_allowed_fallback(|| async { Problem::core(CoreProblem::MethodNotAllowed) })
        .layer(CatchPanicLayer::custom(internal_problem_for_panic))
}

/// The panic message never reaches the client; [`install_panic_hook`] keeps it out of
/// the log until secrets can be redacted from it (task 14.3).
fn internal_problem_for_panic(_panic: Box<dyn Any + Send + 'static>) -> Response {
    tracing::error!("request handler panicked");
    Problem::core(CoreProblem::Internal).into_response()
}

/// Replaces the default panic hook, which prints the panic message (possibly holding a
/// secret) to stderr, with one that logs only the location.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let location = info.location().map(ToString::to_string);
        tracing::error!(location, "panic");
    }));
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
    use axum::http::header::{ALLOW, CONTENT_TYPE};
    use axum::http::{HeaderMap, Request, StatusCode};
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use stube_sdk::{Manifest, Module};
    use tower::ServiceExt;

    use super::*;

    struct Files;

    impl Module for Files {
        fn manifest(&self) -> Manifest {
            Manifest::new("files", "0.1.0").contract("^1")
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

    async fn send(app: Router, request: Request<Body>) -> (StatusCode, HeaderMap, String) {
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, headers, String::from_utf8(body.to_vec()).unwrap())
    }

    fn problem_type(headers: &HeaderMap, body: &str) -> Value {
        assert_eq!(headers[CONTENT_TYPE], "application/problem+json");
        serde_json::from_str::<Value>(body).unwrap()["type"].clone()
    }

    #[tokio::test]
    async fn unknown_path_returns_not_found_problem() {
        let request = Request::get("/api/v1/does-not-exist")
            .body(Body::empty())
            .unwrap();

        let (status, headers, body) = send(app(Registry::default()), request).await;

        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(problem_type(&headers, &body), "urn:stube:problem:not-found");
    }

    #[tokio::test]
    async fn wrong_method_returns_405_with_allow() {
        let request = Request::delete("/healthz").body(Body::empty()).unwrap();

        let (status, headers, body) = send(app(Registry::default()), request).await;

        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            problem_type(&headers, &body),
            "urn:stube:problem:method-not-allowed"
        );
        assert_eq!(headers[ALLOW], "GET,HEAD");
    }

    #[tokio::test]
    async fn panic_returns_internal_problem_without_message() {
        async fn boom() -> StatusCode {
            panic!("query failed")
        }
        let router = Router::new().route("/boom", axum::routing::get(boom));
        let request = Request::get("/boom").body(Body::empty()).unwrap();

        let (status, headers, body) = send(with_problem_handling(router), request).await;

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(problem_type(&headers, &body), "urn:stube:problem:internal");
        assert!(!body.contains("query failed"), "{body}");
    }

    #[test]
    fn core_module_contributions_pass_the_same_validators() {
        use stube_sdk::contributions::collect;
        use stube_sdk::{ModulesConfig, Validators, WellKnownClaim};

        use crate::core_module::CoreModule;

        let core = CoreModule::new()
            .with_part("identity", |c| {
                c.add(WellKnownClaim::new("caldav", "/dav/core/"));
                Ok(())
            })
            .with_part("authz", |c| {
                c.add(WellKnownClaim::new("caldav", "/dav/core/"))
                    .add(WellKnownClaim::new("openid-configuration", "/dav/core/"));
                Ok(())
            });
        let mut registry = Registry::default();
        registry.register_core(Box::new(core)).unwrap();
        registry.register(Box::new(Files)).unwrap();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        assert_eq!(order.ids().collect::<Vec<_>>(), ["core", "files"]);

        let errors = collect(&order, &Validators::new()).unwrap_err();

        let items: Vec<_> = errors
            .iter()
            .map(|e| (e.modules.clone(), e.item.as_str()))
            .collect();
        assert_eq!(
            items,
            [
                (vec!["core", "core"], "caldav"),
                (vec!["core"], "openid-configuration"),
            ]
        );
    }

    #[tokio::test]
    async fn health_endpoint_reports_ok() {
        let (status, _) = get(app(Registry::default()), "/healthz").await;

        assert_eq!(status, StatusCode::OK);
    }
}

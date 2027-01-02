//! HTTP surface of the Stube server.

mod actions;
pub mod activity;
pub mod admin;
pub mod authz_purge;
pub mod blob_purge;
mod comparisons;
pub mod config;
pub mod core_module;
mod ctx;
mod dates;
pub mod discovery;
pub mod exports;
pub mod household_jobs;
pub mod household_modules;
pub mod household_purge;
pub mod household_purge_job;
mod instance_audit;
pub mod instance_settings;
mod mcp_dispatch;
pub mod metrics;
pub mod module_packages;
pub mod module_purge;
pub mod objects;
mod scratch;
pub mod search;
pub mod server;
mod server_folders;
pub mod settings;
pub mod startup;
pub mod system;
pub mod telemetry;
mod thumbnails;
mod update_record;
mod verifiers;
pub mod wasm_modules;
pub mod worker;

use std::any::Any;

use axum::http::StatusCode;
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use stube_sdk::{CoreProblem, Problem};

use crate::discovery::Discovery;
use tower_http::catch_panic::CatchPanicLayer;

/// Builds the HTTP router serving `discovery` and `extra_routes` (core-crate routes, or
/// routes standing in for the gateway's), with unmatched paths `404 not-found`.
pub fn app(discovery: Discovery, extra_routes: Router) -> Router {
    app_with_readiness(
        discovery,
        extra_routes.fallback(|| async { Problem::core(CoreProblem::NotFound) }),
        startup::Readiness::ready(),
        &metrics::Metrics::new(),
        &stube_gateway::CorsConfig::default(),
    )
}

/// The route serving the instance's `OpenAPI` document at `GET /api/openapi.json`,
/// anonymously and outside the gateway's authenticated routes (design §13).
pub fn openapi_route(document: String) -> Router {
    Router::new().route(
        "/api/openapi.json",
        get(move || {
            let document = document.clone();
            async move { ([(CONTENT_TYPE, "application/json")], document) }
        }),
    )
}

/// Like [`app`], answering `not-ready` until `readiness` says startup completed.
/// `routes` brings its own fallback: the gateway's, which answers every path no other
/// route claims. The gateway's outer layers (api-gateway design §3) wrap everything:
/// request id, trace span, CORS, compression, error rendering with panics caught.
pub fn app_with_readiness(
    discovery: Discovery,
    routes: Router,
    readiness: startup::Readiness,
    metrics: &std::sync::Arc<metrics::Metrics>,
    cors_policy: &stube_gateway::CorsConfig,
) -> Router {
    let core = Router::new()
        .route("/healthz", get(healthz))
        .route("/.well-known/stube", get(move || async move { discovery }))
        .merge(routes)
        .method_not_allowed_fallback(|| async { Problem::core(CoreProblem::MethodNotAllowed) });
    // The trace id step outside error rendering, so the `internal` problems it renders
    // carry one too.
    let handled = stube_gateway::with_error_rendering(core)
        .layer(middleware::map_response(add_trace_id))
        .layer(middleware::from_fn(stube_identity::pages::unknown_address));
    let gated = metrics.record_requests(startup::with_readiness_gate(handled, readiness));
    let encoded = stube_gateway::with_cors(stube_gateway::with_compression(gated), cors_policy);
    // Request spans around everything else, so panics, fallbacks, CORS answers and
    // requests turned away during startup all run inside them; the request id outermost,
    // so the span records it.
    stube_gateway::with_request_id(telemetry::with_request_spans(encoded))
}

/// Liveness: answers while the process runs, whatever the database does.
pub(crate) async fn healthz() -> Json<serde_json::Value> {
    Json(json!({"status": "ok"}))
}

/// Adds the request's `trace_id` to every `internal` problem, so a user can quote it and
/// an operator can find the log entry for the failure.
async fn add_trace_id(response: Response) -> Response {
    let is_problem = response
        .headers()
        .get(CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes() == stube_sdk::problem::PROBLEM_JSON.as_bytes());
    if response.status() != StatusCode::INTERNAL_SERVER_ERROR || !is_problem {
        return response;
    }
    let Some(trace_id) = telemetry::current_trace_id() else {
        return response;
    };
    let (mut parts, body) = response.into_parts();
    // Problem bodies are small; anything else is left alone.
    let Ok(bytes) = axum::body::to_bytes(body, 64 * 1024).await else {
        return Problem::core(CoreProblem::Internal).into_response();
    };
    let body = match serde_json::from_slice::<serde_json::Value>(&bytes) {
        Ok(serde_json::Value::Object(mut problem)) => {
            problem.insert("trace_id".into(), trace_id.into());
            serde_json::to_vec(&problem).unwrap_or_else(|_| bytes.to_vec())
        }
        _ => bytes.to_vec(),
    };
    parts.headers.remove(CONTENT_LENGTH);
    Response::from_parts(parts, axum::body::Body::from(body))
}

/// Turns unmatched routes, unsupported methods and panics into problem responses.
/// Apply it last: axum's method fallback and layers cover only routes already added.
pub(crate) fn with_problem_handling(router: Router) -> Router {
    router
        .fallback(|| async { Problem::core(CoreProblem::NotFound) })
        .method_not_allowed_fallback(|| async { Problem::core(CoreProblem::MethodNotAllowed) })
        .layer(CatchPanicLayer::custom(internal_problem_for_panic))
}

/// The panic message never reaches the client; [`install_panic_hook`] logs it with
/// secrets redacted.
fn internal_problem_for_panic(_panic: Box<dyn Any + Send + 'static>) -> Response {
    Problem::core(CoreProblem::Internal).into_response()
}

/// Completes on SIGINT or SIGTERM, which the server and `stube worker` both stop on.
pub async fn shutdown_signal() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let Ok(mut term) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        else {
            let _ = ctrl_c.await;
            return;
        };
        tokio::select! {
            _ = ctrl_c => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = ctrl_c.await;
    }
}

/// Replaces the default panic hook, which prints the panic message to stderr, with one
/// that logs it through the subscriber: secrets are redacted and the line carries the
/// request's trace id.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let location = info.location().map(ToString::to_string);
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("panic");
        tracing::error!(location, "{message}");
    }));
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::header::{ALLOW, CONTENT_TYPE};
    use axum::http::{HeaderMap, Request, StatusCode};
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use stube_sdk::{Manifest, Module, Registry};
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
    async fn a_browser_on_an_unknown_address_gets_a_page_and_a_client_the_problem() {
        let app = app_with_routes(
            Vec::new(),
            &stube_sdk::ModulesConfig::default(),
            Router::new(),
        );
        let ask = |uri: &'static str, accept: &'static str| {
            let app = app.clone();
            async move {
                let request = Request::get(uri).header("accept", accept);
                let response = app
                    .oneshot(request.body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                let (parts, body) = response.into_parts();
                let body = body.collect().await.unwrap().to_bytes();
                (parts, String::from_utf8(body.to_vec()).unwrap())
            }
        };
        let browser = "text/html,application/xhtml+xml,*/*;q=0.8";

        let (page, body) = ask("/nothing-here", browser).await;
        assert_eq!(page.status, StatusCode::NOT_FOUND);
        assert_eq!(page.headers[CONTENT_TYPE], "text/html; charset=utf-8");
        assert!(page.headers.contains_key("content-security-policy"));
        assert!(body.contains("This page doesn’t exist."), "{body}");
        assert!(body.contains(r#"href="/">Open Stube</a>"#), "{body}");

        for (uri, accept) in [
            ("/nothing-here", "*/*"),
            ("/nothing-here", "application/json"),
            ("/api/v1/nothing-here", browser),
        ] {
            let (answer, _) = ask(uri, accept).await;
            assert_eq!(answer.status, StatusCode::NOT_FOUND, "{uri} {accept}");
            assert_eq!(
                answer.headers[CONTENT_TYPE], "application/problem+json",
                "{uri} {accept}"
            );
        }
        // WebDAV keeps its own empty answer.
        let (dav, body) = ask("/dav/nothing-here", browser).await;
        assert_eq!(dav.status, StatusCode::NOT_FOUND);
        assert!(body.is_empty(), "{body}");
    }

    struct Calendar;

    impl Module for Calendar {
        fn manifest(&self) -> Manifest {
            Manifest::new("calendar", "0.2.0")
                .contract("^1")
                .protocols(&["caldav", "webdav-sync"])
        }
    }

    /// A registry that provides the capabilities the core pseudo-module declares.
    fn registry() -> Registry {
        let mut registry = Registry::default();
        registry.provide(stube_sdk::Capability::Db);
        registry.provide(stube_sdk::Capability::Authz);
        registry.provide(stube_sdk::Capability::Events);
        registry.provide(stube_sdk::Capability::Jobs);
        registry.provide(stube_sdk::Capability::Mcp);
        registry.provide(stube_sdk::Capability::Scratch);
        registry
    }

    fn public_url() -> url::Url {
        "https://home.example.org".parse().unwrap()
    }

    /// The app for `modules` with `config`, the core pseudo-module first, plus `routes`.
    fn app_with_routes(
        modules: Vec<Box<dyn Module>>,
        config: &stube_sdk::ModulesConfig,
        routes: Router,
    ) -> Router {
        let mut registry = registry();
        registry
            .register_core(Box::new(core_module::CoreModule::new()))
            .unwrap();
        for module in modules {
            registry.register(module).unwrap();
        }
        let order = registry.resolve(config).unwrap();
        app(
            Discovery::builder(public_url(), &order).build().unwrap(),
            routes,
        )
    }

    /// The app for `modules` with `config`, the core pseudo-module first.
    fn app_with(modules: Vec<Box<dyn Module>>, config: &stube_sdk::ModulesConfig) -> Router {
        app_with_routes(modules, config, Router::new())
    }

    fn default_app() -> Router {
        app_with(Vec::new(), &stube_sdk::ModulesConfig::default())
    }

    /// The compiled-in modules must resolve against the capabilities this binary
    /// provides; a module declaring one it does not provide would abort startup.
    #[cfg(feature = "photos")]
    #[test]
    fn compiled_in_photos_resolves_with_the_core() {
        let (registry, _) = server::registry_with_core(
            vec![Box::new(stube_photos::Photos::with_intelligence(
                stube_photos::reading::Reading::build,
            ))],
            stube_blobs::BlobsConfig::default().max_upload_size.0,
            None,
        )
        .unwrap();

        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();

        assert_eq!(order.ids().collect::<Vec<_>>(), ["core", "photos"]);
    }

    #[tokio::test]
    async fn discovery_document_lists_enabled_modules() {
        let app = app_with(vec![Box::new(Files)], &stube_sdk::ModulesConfig::default());

        let (status, body) = get(app, "/.well-known/stube").await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body["modules"],
            json!([{"id": "files", "version": "0.1.0", "api": "/api/files/v1", "protocols": []}])
        );
        assert_eq!(body["name"], "stube");
        assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    }

    #[tokio::test]
    async fn discovery_includes_public_url_and_links() {
        let (_, body) = get(default_app(), "/.well-known/stube").await;
        assert_eq!(body["public_url"], "https://home.example.org");
        assert_eq!(
            body["links"],
            json!({"openapi": "https://home.example.org/api/openapi.json"})
        );

        let mut registry = registry();
        registry.register(Box::new(Files)).unwrap();
        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();
        let builder = Discovery::builder(public_url(), &order);
        let openid: url::Url = "https://home.example.org/.well-known/openid-configuration"
            .parse()
            .unwrap();
        let app = app(
            builder
                .link("openid-configuration", &openid)
                .unwrap()
                .capability("mcp", json!({"endpoint": "/mcp"}))
                .unwrap()
                .build()
                .unwrap(),
            Router::new(),
        );
        let (_, body) = get(app, "/.well-known/stube").await;
        assert_eq!(body["links"]["openid-configuration"], openid.as_str());
        assert_eq!(body["mcp"], json!({"endpoint": "/mcp"}));
    }

    #[tokio::test]
    async fn discovery_links_openapi() {
        let (status, body) = get(default_app(), "/.well-known/stube").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body["links"]["openapi"],
            "https://home.example.org/api/openapi.json"
        );
    }

    #[tokio::test]
    async fn openapi_json_is_served_anonymously_as_3_1() {
        let document = server::openapi_document(Vec::new(), env!("CARGO_PKG_VERSION")).unwrap();
        let app = app_with_routes(
            Vec::new(),
            &stube_sdk::ModulesConfig::default(),
            openapi_route(document),
        );

        let (status, headers, body) = send(
            app,
            Request::get("/api/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[CONTENT_TYPE], "application/json");
        let document: Value = serde_json::from_str(&body).unwrap();
        assert!(
            document["openapi"].as_str().unwrap().starts_with("3.1."),
            "{}",
            document["openapi"]
        );
        assert_eq!(document["info"]["version"], env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn cli_document_has_version_0_0_0_dev() {
        let document = server::openapi_document(Vec::new(), "0.0.0-dev").unwrap();

        let document: Value = serde_json::from_str(&document).unwrap();
        assert_eq!(document["info"]["version"], "0.0.0-dev");
    }

    #[test]
    fn cli_equals_served_with_all_enabled_except_version() {
        let cli = server::openapi_document(Vec::new(), "0.0.0-dev").unwrap();
        let served = server::openapi_document(Vec::new(), env!("CARGO_PKG_VERSION")).unwrap();

        let mut served: Value = serde_json::from_str(&served).unwrap();
        served["info"]["version"] = json!("0.0.0-dev");
        assert_eq!(serde_json::from_str::<Value>(&cli).unwrap(), served);
    }

    #[test]
    fn generation_is_byte_identical_twice() {
        let first = server::openapi_document(Vec::new(), "0.0.0-dev").unwrap();
        let second = server::openapi_document(Vec::new(), "0.0.0-dev").unwrap();

        assert_eq!(first, second);
    }

    #[tokio::test]
    async fn discovery_lists_module_protocols() {
        let app = app_with(
            vec![Box::new(Files), Box::new(Calendar)],
            &stube_sdk::ModulesConfig::default(),
        );

        let (_, body) = get(app, "/.well-known/stube").await;

        assert_eq!(
            body["modules"],
            json!([
                {"id": "calendar", "version": "0.2.0", "api": "/api/calendar/v1", "protocols": ["caldav", "webdav-sync"]},
                {"id": "files", "version": "0.1.0", "api": "/api/files/v1", "protocols": []},
            ])
        );
    }

    #[tokio::test]
    async fn discovery_omits_disabled_modules() {
        let app = app_with(
            vec![Box::new(Files), Box::new(Calendar)],
            &stube_sdk::ModulesConfig::default().disable("calendar"),
        );

        let (_, body) = get(app, "/.well-known/stube").await;

        let ids: Vec<_> = body["modules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].clone())
            .collect();
        assert_eq!(ids, [json!("files")]);
    }

    #[tokio::test]
    async fn discovery_is_cacheable_and_identical_for_all_callers() {
        let app = app_with(vec![Box::new(Files)], &stube_sdk::ModulesConfig::default());
        let anonymous = Request::get("/.well-known/stube")
            .body(Body::empty())
            .unwrap();
        let signed_in = Request::get("/.well-known/stube")
            .header("authorization", "Bearer some-token")
            .header("cookie", "session=abc")
            .body(Body::empty())
            .unwrap();

        let (status_a, headers_a, body_a) = send(app.clone(), anonymous).await;
        let (status_b, headers_b, body_b) = send(app, signed_in).await;

        assert_eq!((status_a, status_b), (StatusCode::OK, StatusCode::OK));
        assert_eq!(body_a, body_b);
        for headers in [headers_a, headers_b] {
            assert_eq!(headers["cache-control"], "public, max-age=300");
            assert_eq!(headers[CONTENT_TYPE], "application/json");
        }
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

        let (status, headers, body) = send(default_app(), request).await;

        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(problem_type(&headers, &body), "urn:stube:problem:not-found");
    }

    #[tokio::test]
    async fn wrong_method_returns_405_with_allow() {
        let request = Request::delete("/healthz").body(Body::empty()).unwrap();

        let (status, headers, body) = send(default_app(), request).await;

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
        let mut registry = registry();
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
    async fn healthz_ok_while_database_down() {
        // A server that is still starting (the database has not answered yet).
        let readiness = startup::Readiness::new();
        let gated = startup::with_readiness_gate(default_app(), readiness);

        let (status, body) = get(gated.clone(), "/healthz").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"status": "ok"}));
        let (status, body) = get(gated, "/.well-known/stube").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["type"], "urn:stube:problem:not-ready");
    }

    #[tokio::test]
    async fn health_endpoint_reports_ok() {
        let (status, _) = get(default_app(), "/healthz").await;

        assert_eq!(status, StatusCode::OK);
    }
}

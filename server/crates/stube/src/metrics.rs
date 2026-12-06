//! Prometheus metrics (design D13): build info, HTTP request durations by method, route
//! template and status, and database pool gauges, served on the admin listener only.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Instant;

use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderValue, Method};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use prometheus_client::encoding::EncodeLabelSet;
use prometheus_client::metrics::family::Family;
use prometheus_client::metrics::gauge::Gauge;
use prometheus_client::metrics::histogram::{Histogram, exponential_buckets};
use prometheus_client::metrics::info::Info;
use stube_sdk::{CoreProblem, Problem, SharedMetrics};

use crate::startup::Health;

/// The owner of the core's metric names.
const CORE: &str = "core";

#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
struct HttpLabels {
    method: Cow<'static, str>,
    /// The matched route template, or `unmatched`; never a raw path.
    route: String,
    status: u16,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
struct PoolLabels {
    state: &'static str,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
struct BuildLabels {
    version: &'static str,
}

type DurationFamily = Family<HttpLabels, Histogram, fn() -> Histogram>;

/// The method as a label. Methods outside the standard set share `OTHER`, so clients
/// cannot create label series at will.
fn static_method(method: &Method) -> Cow<'static, str> {
    match *method {
        Method::GET => Cow::Borrowed("GET"),
        Method::POST => Cow::Borrowed("POST"),
        Method::PUT => Cow::Borrowed("PUT"),
        Method::PATCH => Cow::Borrowed("PATCH"),
        Method::DELETE => Cow::Borrowed("DELETE"),
        Method::HEAD => Cow::Borrowed("HEAD"),
        Method::OPTIONS => Cow::Borrowed("OPTIONS"),
        _ => Cow::Borrowed("OTHER"),
    }
}

/// The server's metrics; module metrics share its registry.
#[derive(Debug)]
pub struct Metrics {
    shared: Arc<SharedMetrics>,
    http: DurationFamily,
    pool: Family<PoolLabels, Gauge>,
}

impl Metrics {
    /// The registry with the core metrics registered.
    #[must_use]
    pub fn new() -> Arc<Self> {
        let shared = Arc::new(SharedMetrics::default());
        shared.register(
            CORE,
            "stube_build",
            "The running Stube version",
            Info::new(BuildLabels {
                version: env!("CARGO_PKG_VERSION"),
            }),
        );
        let http: DurationFamily =
            Family::new_with_constructor(|| Histogram::new(exponential_buckets(0.005, 2.0, 12)));
        shared.register(
            CORE,
            "stube_http_server_request_duration_seconds",
            "HTTP request duration by method, route template and status",
            http.clone(),
        );
        let pool = Family::<PoolLabels, Gauge>::default();
        shared.register(
            CORE,
            "stube_db_pool_connections",
            "Database pool connections by state",
            pool.clone(),
        );
        Arc::new(Self { shared, http, pool })
    }

    /// The registry module metrics register in.
    #[must_use]
    pub fn shared(&self) -> Arc<SharedMetrics> {
        Arc::clone(&self.shared)
    }

    /// Records each request's duration with its method, route template and status.
    pub fn record_requests(self: &Arc<Self>, router: Router) -> Router {
        let metrics = Arc::clone(self);
        router.layer(middleware::from_fn(move |request: Request, next: Next| {
            let metrics = Arc::clone(&metrics);
            async move {
                let method = static_method(request.method());
                let route = request
                    .extensions()
                    .get::<MatchedPath>()
                    .map_or("unmatched", MatchedPath::as_str)
                    .to_owned();
                let started = Instant::now();
                let response = next.run(request).await;
                // The gateway matches behind a fallback and reports its template.
                let route = match response.extensions().get::<MatchedPath>() {
                    Some(matched) if route == "unmatched" => matched.as_str().to_owned(),
                    _ => route,
                };
                metrics
                    .http
                    .get_or_create(&HttpLabels {
                        method,
                        route,
                        status: response.status().as_u16(),
                    })
                    .observe(started.elapsed().as_secs_f64());
                response
            }
        }))
    }

    /// The admin listener's routes: `/metrics`, `/healthz` and `/readyz`.
    pub fn admin_routes(self: &Arc<Self>, health: &Arc<Health>) -> Router {
        let metrics = Arc::clone(self);
        let probe = Arc::clone(health);
        health
            .routes()
            .route("/healthz", get(crate::healthz))
            .route(
                "/metrics",
                get(move || {
                    let metrics = Arc::clone(&metrics);
                    let health = Arc::clone(&probe);
                    async move { metrics.scrape(&health) }
                }),
            )
    }

    fn scrape(&self, health: &Health) -> Response {
        if let Some(db) = health.db() {
            let pool = db.pool();
            let idle = i64::try_from(pool.num_idle()).unwrap_or(i64::MAX);
            let total = i64::from(pool.size());
            self.pool
                .get_or_create(&PoolLabels { state: "idle" })
                .set(idle);
            self.pool
                .get_or_create(&PoolLabels { state: "active" })
                .set(total.saturating_sub(idle));
        }
        match self.shared.encode() {
            Ok(text) => (
                [(
                    CONTENT_TYPE,
                    HeaderValue::from_static(
                        "application/openmetrics-text; version=1.0.0; charset=utf-8",
                    ),
                )],
                text,
            )
                .into_response(),
            Err(_) => Problem::core(CoreProblem::Internal).into_response(),
        }
    }
}

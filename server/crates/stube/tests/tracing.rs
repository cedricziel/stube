//! Request spans, W3C trace context and what they must never record (observability spec).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use opentelemetry_sdk::trace::{InMemorySpanExporter, SpanData};
use serde_json::Value;
use stube::config::{LogFormat, ObservabilityConfig};
use stube::core_module::CoreModule;
use stube::discovery::Discovery;
use stube::telemetry::Telemetry;
use stube_sdk::{ModulesConfig, Registry};
use tower::ServiceExt;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

/// Collects log output in memory.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    fn text(&self) -> String {
        String::from_utf8(
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        )
        .unwrap()
    }

    fn json_lines(&self) -> Vec<Value> {
        self.text()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }
}

impl io::Write for Captured {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'w> MakeWriter<'w> for Captured {
    type Writer = Self;

    fn make_writer(&'w self) -> Self::Writer {
        self.clone()
    }
}

struct Harness {
    logs: Captured,
    spans: InMemorySpanExporter,
    _guard: tracing::dispatcher::DefaultGuard,
    _telemetry: Telemetry,
}

impl Harness {
    /// A subscriber at `filter` for the current thread, with spans kept in memory.
    fn new(filter: &str) -> Self {
        let logs = Captured::default();
        let spans = InMemorySpanExporter::default();
        let mut config = ObservabilityConfig::default();
        config.log_format = LogFormat::Json;
        let (dispatch, telemetry) =
            Telemetry::with_exporter(&config, EnvFilter::new(filter), logs.clone(), spans.clone());
        let guard = tracing::dispatcher::set_default(&dispatch);
        Self {
            logs,
            spans,
            _guard: guard,
            _telemetry: telemetry,
        }
    }

    fn finished_spans(&self) -> Vec<SpanData> {
        self.spans.get_finished_spans().unwrap()
    }
}

fn app() -> Router {
    let mut registry = Registry::default();
    registry.register_core(Box::new(CoreModule::new())).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let discovery = Discovery::builder("http://127.0.0.1:8080".parse().unwrap(), &order)
        .build()
        .unwrap();
    stube::app(discovery)
}

async fn send(request: Request<Body>) -> StatusCode {
    let response = app().oneshot(request).await.unwrap();
    let status = response.status();
    let _ = response.into_body().collect().await.unwrap();
    status
}

fn request_span(spans: &[SpanData]) -> &SpanData {
    spans
        .iter()
        .find(|s| s.name.starts_with("GET "))
        .unwrap_or_else(|| panic!("no request span in {spans:?}"))
}

#[tokio::test(flavor = "current_thread")]
async fn continues_incoming_traceparent() {
    let harness = Harness::new("info");
    let request = Request::get("/healthz")
        .header(
            "traceparent",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
        )
        .body(Body::empty())
        .unwrap();

    assert_eq!(send(request).await, StatusCode::OK);

    let spans = harness.finished_spans();
    let span = request_span(&spans);
    assert_eq!(
        span.span_context.trace_id().to_string(),
        "4bf92f3577b34da6a3ce929d0e0e4736"
    );
    assert_eq!(span.parent_span_id.to_string(), "00f067aa0ba902b7");
    assert_eq!(span.name, "GET /healthz");
    let lines = harness.logs.json_lines();
    assert_ne!(lines.len(), 0);
    for line in lines {
        assert_eq!(
            line["trace_id"], "4bf92f3577b34da6a3ce929d0e0e4736",
            "{line}"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn generates_trace_id_without_traceparent() {
    let harness = Harness::new("info");

    assert_eq!(
        send(Request::get("/does-not-exist").body(Body::empty()).unwrap()).await,
        StatusCode::NOT_FOUND
    );

    let spans = harness.finished_spans();
    let span = spans
        .iter()
        .find(|s| s.name == "GET unmatched")
        .unwrap_or_else(|| panic!("{spans:?}"));
    let trace_id = span.span_context.trace_id().to_string();
    assert!(span.span_context.is_valid());
    let lines = harness.logs.json_lines();
    assert_ne!(lines.len(), 0);
    for line in lines {
        assert_eq!(line["trace_id"], trace_id.as_str(), "{line}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn never_records_authorization_cookie_or_query() {
    let harness = Harness::new("trace");
    let request = Request::get("/healthz?token=secret")
        .header("authorization", "Bearer abc.def.ghi")
        .header("cookie", "session=cookie-value")
        .body(Body::empty())
        .unwrap();

    assert_eq!(send(request).await, StatusCode::OK);

    let logs = harness.logs.text();
    let spans = format!("{:?}", harness.finished_spans());
    assert_ne!((logs.len(), spans.len()), (0, 0));
    for recorded in [&logs, &spans] {
        for secret in ["abc.def.ghi", "secret", "cookie-value"] {
            assert!(!recorded.contains(secret), "{secret} recorded: {recorded}");
        }
    }
}

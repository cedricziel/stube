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
use opentelemetry_proto::tonic::collector::trace::v1::trace_service_server::{
    TraceService, TraceServiceServer,
};
use opentelemetry_proto::tonic::collector::trace::v1::{
    ExportTraceServiceRequest, ExportTraceServiceResponse,
};
use opentelemetry_proto::tonic::common::v1::any_value;
use opentelemetry_sdk::trace::{InMemorySpanExporter, SpanData};
use serde_json::Value;
use stube::config::{LogFormat, ObservabilityConfig};
use stube::core_module::CoreModule;
use stube::discovery::Discovery;
use stube::telemetry::{Redactor, Telemetry};
use stube_sdk::{ModulesConfig, Registry};
use tower::ServiceExt;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::util::SubscriberInitExt as _;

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
        Self::with_secrets(filter, &[])
    }

    /// Like [`Harness::new`], redacting `secrets` from log lines.
    fn with_secrets(filter: &str, secrets: &[&str]) -> Self {
        let logs = Captured::default();
        let spans = InMemorySpanExporter::default();
        let mut config = ObservabilityConfig::default();
        config.log_format = LogFormat::Json;
        let (dispatch, telemetry) = Telemetry::with_exporter(
            &config,
            EnvFilter::new(filter),
            logs.clone(),
            Redactor::new(secrets.iter().map(ToString::to_string)),
            spans.clone(),
        );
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
    app_with(Router::new())
}

/// The app with extra routes, standing in for module routes.
fn app_with(routes: Router) -> Router {
    let mut registry = Registry::default();
    registry.provide(stube_sdk::Capability::Db);
    registry.provide(stube_sdk::Capability::Authz);
    registry.provide(stube_sdk::Capability::Events);
    registry.provide(stube_sdk::Capability::Jobs);
    registry.provide(stube_sdk::Capability::Scratch);
    registry.provide(stube_sdk::Capability::Mcp);
    registry.register_core(Box::new(CoreModule::new())).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let discovery = Discovery::builder("http://127.0.0.1:8080".parse().unwrap(), &order)
        .build()
        .unwrap();
    stube::app(discovery, routes)
}

async fn send(request: Request<Body>) -> StatusCode {
    send_to(app(), request).await.0
}

async fn send_to(app: Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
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

#[tokio::test(flavor = "current_thread")]
async fn internal_problem_trace_id_matches_log() {
    async fn fail() -> stube_sdk::Problem {
        stube_sdk::Problem::internal(&io::Error::other("query failed"))
    }
    let harness = Harness::new("info");
    let routes = Router::new().route("/fail", axum::routing::get(fail));

    let (status, body) = send_to(
        app_with(routes),
        Request::get("/fail").body(Body::empty()).unwrap(),
    )
    .await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body["type"], "urn:stube:problem:internal");
    assert!(!body.to_string().contains("query failed"), "{body}");
    let trace_id = body["trace_id"].as_str().unwrap();
    let logged = harness
        .logs
        .json_lines()
        .into_iter()
        .find(|line| line["message"] == "internal error")
        .unwrap();
    assert_eq!(logged["error"], "query failed");
    assert_eq!(logged["trace_id"], trace_id);
}

#[tokio::test(flavor = "current_thread")]
async fn panic_log_redacts_secrets_and_keeps_trace_id() {
    async fn boom() -> StatusCode {
        panic!("connection string postgres://u:p@db")
    }
    let harness = Harness::with_secrets("info", &["postgres://u:p@db"]);
    let routes = Router::new().route("/boom", axum::routing::get(boom));
    let hook = PanicHookGuard::install();

    let (status, body) = send_to(
        app_with(routes),
        Request::get("/boom").body(Body::empty()).unwrap(),
    )
    .await;

    drop(hook);
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body["type"], "urn:stube:problem:internal");
    assert!(!body.to_string().contains("connection string"), "{body}");
    let logs = harness.logs.text();
    assert!(!logs.contains("u:p"), "{logs}");
    assert!(!logs.contains("postgres://u:p@db"), "{logs}");
    let logged = harness
        .logs
        .json_lines()
        .into_iter()
        .find(|line| line["message"] == "connection string postgres://[redacted]@db")
        .unwrap_or_else(|| panic!("no redacted panic line in {logs}"));
    assert_eq!(logged["trace_id"], body["trace_id"]);
    assert!(logged["location"].as_str().unwrap().contains("tracing.rs"));
}

/// Installs the server's panic hook and restores the previous one when dropped, also when
/// an assertion fails first.
type PanicHook = Box<dyn Fn(&std::panic::PanicHookInfo<'_>) + Sync + Send>;

struct PanicHookGuard(Option<PanicHook>);

impl PanicHookGuard {
    fn install() -> Self {
        let previous = std::panic::take_hook();
        stube::install_panic_hook();
        Self(Some(previous))
    }
}

impl Drop for PanicHookGuard {
    fn drop(&mut self) {
        if let Some(previous) = self.0.take() {
            std::panic::set_hook(previous);
        }
    }
}

/// A fake OTLP collector that keeps every trace export request.
#[derive(Clone, Default)]
struct Collector(Arc<Mutex<Vec<ExportTraceServiceRequest>>>);

#[tonic::async_trait]
impl TraceService for Collector {
    async fn export(
        &self,
        request: tonic::Request<ExportTraceServiceRequest>,
    ) -> Result<tonic::Response<ExportTraceServiceResponse>, tonic::Status> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request.into_inner());
        Ok(tonic::Response::new(ExportTraceServiceResponse::default()))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn exports_spans_to_configured_collector() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let collector = Collector::default();
    tokio::spawn(
        tonic::transport::Server::builder()
            .add_service(TraceServiceServer::new(collector.clone()))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener)),
    );
    let mut config = ObservabilityConfig::default();
    config.otlp_endpoint = Some(format!("http://{address}").parse().unwrap());
    let (dispatch, telemetry) = Telemetry::subscriber(
        &config,
        EnvFilter::new("info"),
        Captured::default(),
        Redactor::default(),
    );
    assert!(telemetry.exports(), "{:?}", telemetry.export_error());
    // Leaked, like the server's global dispatcher: another test's `Dispatch::new` may
    // otherwise drop it under tracing's callsite lock, where the provider's drop logs and
    // deadlocks (tokio-rs/tracing#3644).
    std::mem::forget(dispatch.clone());

    {
        let _guard = tracing::dispatcher::set_default(&dispatch);
        assert_eq!(
            send(Request::get("/healthz").body(Body::empty()).unwrap()).await,
            StatusCode::OK
        );
    }
    // Flushes the batch to the collector.
    tokio::task::spawn_blocking(move || telemetry.shutdown())
        .await
        .unwrap();

    let requests = collector
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let resource_spans: Vec<_> = requests.iter().flat_map(|r| &r.resource_spans).collect();
    let service_names: Vec<_> = resource_spans
        .iter()
        .flat_map(|rs| rs.resource.iter().flat_map(|r| &r.attributes))
        .filter(|kv| kv.key == "service.name")
        .filter_map(|kv| match kv.value.as_ref()?.value.as_ref()? {
            any_value::Value::StringValue(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(service_names, ["stube"]);
    let span_names: Vec<_> = resource_spans
        .iter()
        .flat_map(|rs| &rs.scope_spans)
        .flat_map(|ss| &ss.spans)
        .map(|span| span.name.clone())
        .collect();
    assert!(
        span_names.iter().any(|n| n == "GET /healthz"),
        "{span_names:?}"
    );
}

/// A photo as a phone writes it, read the way the extraction job reads it, inside a span.
fn read_a_photo() {
    use stube_testkit::media::{TiffValue, jpeg_with_exif, tag, tiff};

    let jpeg = jpeg_with_exif(&tiff(
        vec![(tag::MODEL, TiffValue::Ascii("Pixel 8".into()))],
        vec![(
            tag::DATE_TIME_ORIGINAL,
            TiffValue::Ascii("2026:07:04 10:15:00".into()),
        )],
        vec![],
    ));
    tracing::info_span!("job").in_scope(|| {
        stube_photos::meta::exif::parse(&jpeg).unwrap();
    });
}

/// Every span, and every event below WARN, the parser put into the trace export.
fn parser_telemetry(spans: &[SpanData]) -> Vec<String> {
    let of_parser = |attributes: &[opentelemetry::KeyValue]| {
        attributes
            .iter()
            .any(|kv| kv.value.as_str().starts_with("nom_exif"))
    };
    let serious = |attributes: &[opentelemetry::KeyValue]| {
        attributes
            .iter()
            .any(|kv| kv.key.as_str() == "level" && matches!(&*kv.value.as_str(), "WARN" | "ERROR"))
    };
    spans
        .iter()
        .flat_map(|span| {
            span.events
                .iter()
                .filter(|event| of_parser(&event.attributes) && !serious(&event.attributes))
                .map(|event| event.name.to_string())
                .chain(of_parser(&span.attributes).then(|| span.name.to_string()))
        })
        .collect()
}

#[test]
fn a_parsed_photo_leaves_nothing_in_the_log_or_the_trace() {
    // `hive` sets a plain `info`, and `trace` is what someone debugging Stube sets.
    for filter in ["info", "trace"] {
        let harness = Harness::new(filter);

        read_a_photo();

        let noise: Vec<Value> = harness
            .logs
            .json_lines()
            .into_iter()
            .filter(|line| {
                line["target"]
                    .as_str()
                    .is_some_and(|target| target.starts_with("nom_exif"))
                    && line["level"] != "WARN"
                    && line["level"] != "ERROR"
            })
            .collect();
        assert_eq!(noise, Vec::<Value>::new(), "{filter}");
        assert_eq!(
            parser_telemetry(&harness.finished_spans()),
            Vec::<String>::new(),
            "{filter}"
        );
    }
}

#[test]
fn a_filter_that_names_the_parser_gets_its_lines() {
    let harness = Harness::new("info,nom_exif=info");

    read_a_photo();

    assert!(harness.logs.text().contains("nom_exif"));
    // The trace export does not follow the log filter.
    assert_eq!(
        parser_telemetry(&harness.finished_spans()),
        Vec::<String>::new()
    );
}

fn emit_synthetic_transport_records() {
    macro_rules! emit_transport {
        ($target:literal, $log_target:literal, $sentinel:literal) => {{
            tracing::trace!(
                target: $target,
                marker = concat!($sentinel, "-trace"),
                "synthetic transport event"
            );
            tracing::debug!(
                target: $target,
                marker = concat!($sentinel, "-debug"),
                "synthetic transport event"
            );
            let trace_span = tracing::trace_span!(
                target: $target,
                "synthetic-transport-trace-span",
                marker = concat!($sentinel, "-trace-span")
            );
            let entered = trace_span.enter();
            drop(entered);
            drop(trace_span);
            let debug_span = tracing::debug_span!(
                target: $target,
                "synthetic-transport-debug-span",
                marker = concat!($sentinel, "-debug-span")
            );
            let entered = debug_span.enter();
            drop(entered);
            drop(debug_span);
            log::trace!(target: $log_target, "{}{}", $sentinel, "-log-trace");
            log::debug!(target: $log_target, "{}{}", $sentinel, "-log-debug");
        }};
    }

    emit_transport!(
        "hyper_util::client::legacy::connect::http",
        "hyper_util::client::legacy::connect::http",
        "TRANSPORT_SENTINEL_HYPER_UTIL_91a7"
    );
    emit_transport!(
        "hyper::proto::h1::dispatch",
        "hyper::proto::h1::dispatch",
        "TRANSPORT_SENTINEL_HYPER_2c4e"
    );
    emit_transport!(
        "h2::codec::frames",
        "h2::codec::frames",
        "TRANSPORT_SENTINEL_H2_5b81"
    );
    emit_transport!(
        "reqwest::connect",
        "reqwest::connect",
        "TRANSPORT_SENTINEL_REQWEST_7d39"
    );
    emit_transport!(
        "rustls::client::hs",
        "rustls::client::hs",
        "TRANSPORT_SENTINEL_RUSTLS_3a8d"
    );
}

fn check_transport_cap_in_child() {
    const CONTROL_LOG: &str = "CONTROL_TRANSPORT_LOG_SENTINEL_4e2a";
    const CONTROL_SPAN: &str = "CONTROL_TRANSPORT_SPAN_SENTINEL_8f61";

    let logs = Captured::default();
    let spans = InMemorySpanExporter::default();
    let mut config = ObservabilityConfig::default();
    config.log_format = LogFormat::Json;
    let filter = EnvFilter::new(
        "warn,hyper_util=trace,hyper_util::client::legacy::connect::http=trace,\
         hyper=trace,hyper::proto::h1::dispatch=trace,\
         h2=trace,h2::codec::frames=trace,\
         reqwest=trace,reqwest::connect=trace,\
         rustls=trace,rustls::client::hs=trace,\
         stube_transport_control=trace",
    );
    let (dispatch, _telemetry) = Telemetry::with_exporter(
        &config,
        filter,
        logs.clone(),
        Redactor::default(),
        spans.clone(),
    );
    dispatch.try_init().unwrap();

    emit_synthetic_transport_records();
    log::debug!(target: "stube_transport_control::log", "{CONTROL_LOG}");
    let control = tracing::debug_span!(
        target: "stube_transport_control::span",
        "control-span",
        marker = CONTROL_SPAN
    );
    let entered = control.enter();
    drop(entered);
    drop(control);

    let log_text = logs.text();
    assert!(
        log_text.contains(CONTROL_LOG),
        "control log missing: {log_text}"
    );
    let span_text = format!("{:?}", spans.get_finished_spans().unwrap());
    assert!(
        span_text.contains(CONTROL_SPAN),
        "control span missing: {span_text}"
    );
    for sentinel in [
        "TRANSPORT_SENTINEL_HYPER_UTIL_91a7",
        "TRANSPORT_SENTINEL_HYPER_2c4e",
        "TRANSPORT_SENTINEL_H2_5b81",
        "TRANSPORT_SENTINEL_REQWEST_7d39",
        "TRANSPORT_SENTINEL_RUSTLS_3a8d",
    ] {
        assert!(
            !log_text.contains(sentinel),
            "{sentinel} in logs: {log_text}"
        );
        assert!(
            !span_text.contains(sentinel),
            "{sentinel} in exported telemetry: {span_text}"
        );
    }
}

#[test]
fn transport_library_records_are_capped_through_production_subscriber() {
    const CHILD: &str = "STUBE_TRACING_ISOLATED_PROCESS";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().expect("test exe"))
            .args([
                "transport_library_records_are_capped_through_production_subscriber",
                "--exact",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .expect("isolated subscriber child");
        assert!(
            output.status.success(),
            "child failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    check_transport_cap_in_child();
}

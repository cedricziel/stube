//! Logs and traces (design D13): one `tracing` subscriber writing text or JSON lines that
//! carry the current trace ID, and an always-on OpenTelemetry tracer provider so every
//! request has a trace ID even when nothing is exported.

use std::borrow::Cow;
use std::fmt as stdfmt;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::MatchedPath;
use axum::http::{HeaderMap, HeaderName, Request, Response};
use tower_http::trace::TraceLayer;

use opentelemetry::propagation::{Extractor, TextMapPropagator};
use opentelemetry::trace::{TraceContextExt, TracerProvider as _};
use opentelemetry_otlp::WithExportConfig as _;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::trace::{Sampler, SdkTracerProvider, SpanExporter, TracerProviderBuilder};
use serde_json::{Map, Value};
use stube_sdk::time;
use time::format_description::well_known::Rfc3339;
use tracing::dispatcher::WeakDispatch;
use tracing::field::{Field, Visit};
use tracing::{Dispatch, Event, Span, Subscriber};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use tracing_subscriber::filter::{FilterExt as _, LevelFilter, Targets};
use tracing_subscriber::fmt::format::{Format, Writer};
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, MakeWriter};
use tracing_subscriber::layer::{Layer as _, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::{SubscriberInitExt, TryInitError};
use tracing_subscriber::{EnvFilter, Registry};

use crate::config::{LogFormat, ObservabilityConfig};

/// The tracer provider behind the subscriber; flush it on shutdown.
#[derive(Debug)]
pub struct Telemetry {
    provider: SdkTracerProvider,
    export: Export,
}

/// Whether finished spans go to an OTLP collector.
#[derive(Debug)]
enum Export {
    /// No collector is configured.
    Off,
    /// Spans are exported.
    On,
    /// A collector is configured but its exporter could not be built.
    Failed(String),
}

impl Telemetry {
    /// The subscriber for `config`, writing log lines to `writer`, and its telemetry.
    /// Exports over OTLP only when `observability.otlp_endpoint` is set (the environment
    /// is read by [`Telemetry::install`] alone); exporting needs a Tokio runtime.
    /// `filter` is `RUST_LOG` when set, else `observability.log_filter`.
    pub fn subscriber<W>(
        config: &ObservabilityConfig,
        filter: EnvFilter,
        writer: W,
        redactor: Redactor,
    ) -> (Dispatch, Self)
    where
        W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
    {
        Self::with_otlp(
            config,
            filter,
            writer,
            redactor,
            config.otlp_endpoint.is_some(),
        )
    }

    /// The subscriber with a batch OTLP exporter when `export` is set; the exporter
    /// takes `observability.otlp_endpoint`, else reads the `OTEL_EXPORTER_OTLP_*`
    /// variables. Needs a Tokio runtime when exporting.
    fn with_otlp<W>(
        config: &ObservabilityConfig,
        filter: EnvFilter,
        writer: W,
        redactor: Redactor,
        export: bool,
    ) -> (Dispatch, Self)
    where
        W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
    {
        let mut builder = SdkTracerProvider::builder();
        let mut state = Export::Off;
        if export {
            let mut exporter = opentelemetry_otlp::SpanExporter::builder().with_tonic();
            if let Some(endpoint) = &config.otlp_endpoint {
                exporter = exporter.with_endpoint(endpoint.as_str());
            }
            match exporter.build() {
                Ok(exporter) => {
                    builder = builder.with_batch_exporter(exporter);
                    state = Export::On;
                }
                // Logging is not up yet; the caller reports it once it is.
                Err(error) => state = Export::Failed(error.to_string()),
            }
        }
        let (dispatch, mut telemetry) = Self::build(config, filter, writer, redactor, builder);
        telemetry.export = state;
        (dispatch, telemetry)
    }

    /// Like [`Telemetry::subscriber`], exporting every finished span to `exporter` as it
    /// ends, instead of to a configured OTLP collector.
    pub fn with_exporter<W, E>(
        config: &ObservabilityConfig,
        filter: EnvFilter,
        writer: W,
        redactor: Redactor,
        exporter: E,
    ) -> (Dispatch, Self)
    where
        W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
        E: SpanExporter + 'static,
    {
        let builder = SdkTracerProvider::builder().with_simple_exporter(exporter);
        Self::build(config, filter, writer, redactor, builder)
    }

    fn build<W>(
        config: &ObservabilityConfig,
        filter: EnvFilter,
        writer: W,
        redactor: Redactor,
        builder: TracerProviderBuilder,
    ) -> (Dispatch, Self)
    where
        W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
    {
        let provider = builder
            // The server decides: a client's "not sampled" flag must not hide its spans.
            .with_sampler(Sampler::AlwaysOn)
            // SDK defaults (`telemetry.sdk.*`, `OTEL_RESOURCE_ATTRIBUTES`) plus the name.
            .with_resource(
                Resource::builder()
                    .with_service_name(config.service_name.clone())
                    .build(),
            )
            .build();
        let tracer = provider.tracer("stube");
        let own_dispatch = Arc::new(OnceLock::new());
        let format = LogLine {
            json: matches!(config.log_format, LogFormat::Json),
            dispatch: Arc::clone(&own_dispatch),
            redactor,
        };
        // The log filter applies to log lines only: request spans exist (and carry trace
        // ids) at every log level.
        let log_parsers = if filter.to_string().contains(EXIF_PARSER) {
            LevelFilter::TRACE
        } else {
            LevelFilter::WARN
        };
        let subscriber = Registry::default()
            .with(
                tracing_opentelemetry::layer()
                    .with_tracer(tracer)
                    .with_filter(not_exporter_internals().and(record_caps(LevelFilter::WARN))),
            )
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .event_format(format)
                    .with_writer(writer)
                    .with_filter(record_caps(log_parsers).and(filter)),
            );
        let dispatch = Dispatch::new(subscriber);
        // Set once, right here; the formatter cannot use the thread's default dispatcher
        // while an event is being dispatched.
        let _ = own_dispatch.set(dispatch.downgrade());
        (
            dispatch,
            Self {
                provider,
                export: Export::Off,
            },
        )
    }

    /// Installs the subscriber for `config` as the process default, logging to stdout.
    ///
    /// # Errors
    ///
    /// A global subscriber or `log` logger is already installed.
    pub fn install(config: &ObservabilityConfig, redactor: Redactor) -> Result<Self, TryInitError> {
        let filter = EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| EnvFilter::new(&config.log_filter));
        let export = exports_traces(config, |name| std::env::var(name).ok());
        let (dispatch, telemetry) =
            Self::with_otlp(config, filter, std::io::stdout, redactor, export);
        // Also forwards records of crates that use the `log` crate.
        dispatch.try_init()?;
        Ok(telemetry)
    }

    /// Whether spans are exported to an OTLP collector (only when one is configured).
    #[must_use]
    pub const fn exports(&self) -> bool {
        matches!(self.export, Export::On)
    }

    /// Why the configured OTLP exporter could not be built; spans are then not exported.
    #[must_use]
    pub fn export_error(&self) -> Option<&str> {
        match &self.export {
            Export::Failed(error) => Some(error),
            Export::Off | Export::On => None,
        }
    }

    /// Flushes and stops the tracer provider.
    pub fn shutdown(self) {
        if let Err(error) = self.provider.shutdown() {
            tracing::warn!(%error, "tracer provider did not shut down cleanly");
        }
    }
}

/// The photo and video metadata parser. It logs every field it reads, capture times,
/// device models and whole `MakerNote`s, at INFO.
const EXIF_PARSER: &str = "nom_exif";

/// Global target cap applied to every record, in log lines and exported spans.
///
/// The metadata parser uses `level` (TRACE only when the filter names it). Transport
/// libraries are held at WARN so their trace and debug connection records, including
/// `rustls` names bridged in from the `log` facade, never put destination names, paths,
/// queries or bodies into logs or telemetry, even when `RUST_LOG` names the target. The
/// MCP service is held there too, because its trace records repeat whole tool answers.
fn record_caps(level: LevelFilter) -> Targets {
    Targets::new()
        .with_default(LevelFilter::TRACE)
        .with_target(EXIF_PARSER, level)
        .with_targets(QUIET_TARGETS.map(|target| (target, LevelFilter::WARN)))
}

/// Libraries whose trace and debug records repeat transport details or whole tool answers.
pub const QUIET_TARGETS: [&str; 6] = ["hyper_util", "hyper", "h2", "reqwest", "rustls", "rmcp"];

/// Spans and events of the export path itself (gRPC, HTTP/2, `OpenTelemetry`'s own
/// logs) are never traced: exporting them would make every export produce more to
/// export.
fn not_exporter_internals() -> Targets {
    Targets::new()
        .with_default(LevelFilter::TRACE)
        .with_targets(
            [
                "h2",
                "hyper",
                "hyper_util",
                "tonic",
                "tower",
                "opentelemetry",
                "opentelemetry_sdk",
                "opentelemetry_otlp",
            ]
            .map(|target| (target, LevelFilter::OFF)),
        )
}

/// Whether a collector is configured: `observability.otlp_endpoint`, or one of the
/// standard `OTEL_EXPORTER_OTLP_ENDPOINT` / `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`
/// variables. Otherwise nothing is exported and no telemetry connection is opened.
fn exports_traces(config: &ObservabilityConfig, env: impl Fn(&str) -> Option<String>) -> bool {
    config.otlp_endpoint.is_some()
        || [
            "OTEL_EXPORTER_OTLP_ENDPOINT",
            "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
        ]
        .iter()
        .any(|name| env(name).is_some_and(|v| !v.trim().is_empty()))
}

/// Wraps `router` so every request runs in a span that continues an incoming W3C
/// `traceparent`. The span records only the method, the matched route template (or
/// `unmatched`), the validated request id and the status: never other headers, the
/// query string or bodies.
pub fn with_request_spans(router: Router) -> Router {
    router.layer(
        TraceLayer::new_for_http()
            .make_span_with(request_span)
            .on_response(
                |response: &Response<Body>, latency: Duration, span: &Span| {
                    let status = response.status().as_u16();
                    span.record("http.response.status_code", status);
                    // The gateway matches behind a fallback and reports its template.
                    if let Some(matched) = response.extensions().get::<MatchedPath>() {
                        span.record("http.route", matched.as_str());
                    }
                    tracing::info!(
                        status,
                        latency_ms = latency.as_secs_f64() * 1000.0,
                        "request finished"
                    );
                },
            ),
    )
}

fn request_span(request: &Request<Body>) -> Span {
    let method = request.method().as_str();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("unmatched", MatchedPath::as_str);
    // Set by the gateway's request id layer, which runs outside this one; checked again
    // so a raw client value never reaches the logs.
    let request_id = request
        .headers()
        .get(&stube_gateway::X_REQUEST_ID)
        .filter(|value| stube_gateway::acceptable_request_id(value))
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let span = tracing::info_span!(
        "request",
        otel.name = %format_args!("{method} {route}"),
        otel.kind = "server",
        http.request.method = %method,
        http.route = %route,
        request_id = %request_id,
        http.response.status_code = tracing::field::Empty,
        otel.status_code = tracing::field::Empty,
    );
    let parent = TraceContextPropagator::new().extract(&HeaderExtractor(request.headers()));
    if let Err(error) = span.set_parent(parent) {
        tracing::debug!(%error, "could not continue the incoming trace");
    }
    span
}

/// Reads propagation headers; only the propagator's own fields are looked up.
struct HeaderExtractor<'a>(&'a HeaderMap);

impl Extractor for HeaderExtractor<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(|value| value.to_str().ok())
    }

    fn keys(&self) -> Vec<&str> {
        self.0.keys().map(HeaderName::as_str).collect()
    }
}

/// The trace ID of the current span, as 32 lowercase hex digits.
#[must_use]
pub fn current_trace_id() -> Option<String> {
    trace_id(&Span::current().context())
}

/// The trace ID of `cx`, if it holds a valid span context.
fn trace_id(cx: &opentelemetry::Context) -> Option<String> {
    let span = cx.span();
    let span_context = span.span_context();
    span_context
        .is_valid()
        .then(|| span_context.trace_id().to_string())
}

/// Formats one log line: the built-in text format plus `trace_id=…`, or a JSON object
/// with `timestamp`, `level`, `target`,
/// `message`, the event's fields and `trace_id`.
struct LogLine {
    json: bool,
    /// Scrubs secrets and URL credentials from every line.
    redactor: Redactor,
    /// The dispatcher this formatter belongs to, to read the span's OpenTelemetry
    /// context.
    dispatch: Arc<OnceLock<WeakDispatch>>,
}

impl<S, N> FormatEvent<S, N> for LogLine
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> stdfmt::Result {
        let dispatch = self.dispatch.get().and_then(WeakDispatch::upgrade);
        // The event's explicit parent, else the current span, as the dispatcher sees
        // them: this layer's own filter may hide the request span from `ctx`.
        let otel_context = dispatch.and_then(|dispatch| {
            let span = match event.parent() {
                Some(parent) => Some(parent.clone()),
                None if event.is_contextual() => dispatch.current_span().id().cloned(),
                None => None,
            }?;
            tracing_opentelemetry::get_otel_context(&span, &dispatch)
        });
        let trace_id = otel_context.and_then(|cx| trace_id(&cx));

        if !self.json {
            // The built-in format (spans and their fields included), plus the trace id.
            let mut line = String::new();
            Format::default().format_event(ctx, Writer::new(&mut line), event)?;
            let line = line.trim_end_matches('\n');
            return match trace_id {
                Some(trace_id) => {
                    writeln!(writer, "{} trace_id={trace_id}", self.redactor.scrub(line))
                }
                None => writeln!(writer, "{}", self.redactor.scrub(line)),
            };
        }

        let metadata = event.metadata();
        let mut fields = Fields::default();
        event.record(&mut fields);
        let mut line = Map::new();
        let timestamp = time::OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_default();
        line.insert("timestamp".into(), timestamp.into());
        line.insert("level".into(), metadata.level().as_str().into());
        line.insert("target".into(), metadata.target().into());
        line.insert("message".into(), fields.message.unwrap_or_default().into());
        for (key, value) in fields.values {
            // Event fields never replace the line's own members.
            let key = if RESERVED_KEYS.contains(&key.as_str()) {
                format!("fields.{key}")
            } else {
                key
            };
            line.insert(key, value);
        }
        if let Some(trace_id) = trace_id {
            line.insert("trace_id".into(), trace_id.into());
        }
        self.redactor.scrub_line(&mut line);
        writeln!(writer, "{}", Value::Object(line))
    }
}

/// Removes secrets from log lines: the userinfo of any `scheme://user:pass@` URL (so a
/// credential the configuration does not know is still removed), then every configured
/// secret value. Each becomes `[redacted]`.
#[derive(Debug, Clone, Default)]
pub struct Redactor {
    /// `(secret, replacement)`, longest secret first, so a secret containing another is
    /// replaced whole.
    secrets: Arc<[(String, String)]>,
}

/// What a scrubbed secret is replaced with.
const REDACTED: &str = "[redacted]";

impl Redactor {
    /// A redactor for these secret values (empty ones are ignored).
    #[must_use]
    pub fn new(secrets: impl IntoIterator<Item = String>) -> Self {
        let mut forms = Vec::new();
        for secret in secrets.into_iter().filter(|s| !s.is_empty()) {
            // Debug-formatted fields escape quotes, backslashes and control characters.
            let escaped = format!("{secret:?}");
            let escaped = &escaped[1..escaped.len() - 1];
            if escaped != secret {
                forms.push(escaped.to_owned());
            }
            forms.push(secret);
        }
        forms.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        forms.dedup();
        let secrets: Vec<(String, String)> = forms
            .into_iter()
            .map(|secret| {
                let replacement = url_replacement(&secret).unwrap_or_else(|| REDACTED.to_owned());
                (secret, replacement)
            })
            .collect();
        Self {
            secrets: secrets.into(),
        }
    }

    /// `text` without URL credentials or secret values; borrowed when there is nothing
    /// to remove, which is almost always.
    #[must_use]
    pub fn scrub<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let has_secret = self.secrets.iter().any(|(s, _)| text.contains(s.as_str()));
        if !has_secret && !text.contains("://") {
            return Cow::Borrowed(text);
        }
        // Whole secrets first: a URL-shaped secret must go entirely, query and all,
        // before its userinfo is cut out.
        let mut text = text.to_owned();
        for (secret, replacement) in self.secrets.iter() {
            if text.contains(secret.as_str()) {
                text = text.replace(secret.as_str(), replacement);
            }
        }
        Cow::Owned(strip_url_userinfo(&text))
    }

    /// Scrubs every string of a JSON log line except its own members (`timestamp`,
    /// `level`, `target`, `trace_id`), which carry no secrets.
    fn scrub_line(&self, line: &mut Map<String, Value>) {
        for (key, value) in line.iter_mut() {
            if !matches!(key.as_str(), "timestamp" | "level" | "target" | "trace_id") {
                self.scrub_json(value);
            }
        }
    }

    /// Scrubs every string in `value`.
    fn scrub_json(&self, value: &mut Value) {
        match value {
            Value::String(s) => {
                if let Cow::Owned(scrubbed) = self.scrub(s) {
                    *s = scrubbed;
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|v| self.scrub_json(v)),
            Value::Object(map) => map.values_mut().for_each(|v| self.scrub_json(v)),
            _ => {}
        }
    }
}

/// For a URL-shaped secret, what to log instead: the URL without userinfo and with its
/// query redacted (`postgres://[redacted]@db/stube?[redacted]`), keeping what helps
/// debugging. `None` for other secrets.
fn url_replacement(secret: &str) -> Option<String> {
    let (scheme, _) = secret.split_once("://")?;
    if scheme.is_empty()
        || !scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
    {
        return None;
    }
    let stripped = strip_url_userinfo(secret);
    Some(match stripped.split_once('?') {
        Some((base, _)) => format!("{base}?{REDACTED}"),
        None => stripped,
    })
}

/// Replaces the userinfo of every `scheme://userinfo@host` in `text`.
fn strip_url_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        out.push_str(before);
        // The authority ends at the first character that cannot be part of one.
        let authority_end = after
            .find(|c: char| c.is_whitespace() || "/?#\"'`,;<>(){}\\".contains(c))
            .unwrap_or(after.len());
        match after[..authority_end].rfind('@') {
            Some(userinfo_end) => {
                out.push_str(REDACTED);
                rest = &after[userinfo_end..];
            }
            None => rest = after,
        }
    }
    out.push_str(rest);
    out
}

/// Members of a JSON log line that event fields may not replace.
const RESERVED_KEYS: [&str; 5] = ["timestamp", "level", "target", "message", "trace_id"];

/// An event's message and other fields.
#[derive(Default)]
struct Fields {
    message: Option<String>,
    values: Vec<(String, Value)>,
}

impl Fields {
    fn insert(&mut self, field: &Field, value: Value) {
        if field.name() == "message" {
            self.message = Some(match value {
                Value::String(s) => s,
                other => other.to_string(),
            });
        } else {
            self.values.push((field.name().to_owned(), value));
        }
    }
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.insert(field, value.into());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field, value.into());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, value.into());
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        let number = serde_json::Number::from_f64(value).map_or(Value::Null, Value::Number);
        self.insert(field, number);
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field, value.into());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn stdfmt::Debug) {
        self.insert(field, format!("{value:?}").into());
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io;
    use std::sync::{Arc, Mutex, PoisonError};

    use super::*;

    /// Collects log output in memory.
    #[derive(Clone, Default)]
    pub(crate) struct Captured(Arc<Mutex<Vec<u8>>>);

    impl Captured {
        pub(crate) fn lines(&self) -> Vec<String> {
            let bytes = self
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            String::from_utf8(bytes)
                .unwrap()
                .lines()
                .map(str::to_owned)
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

    pub(crate) fn json_config() -> ObservabilityConfig {
        ObservabilityConfig {
            log_format: LogFormat::Json,
            ..ObservabilityConfig::default()
        }
    }

    #[test]
    fn json_log_line_has_trace_id() {
        let captured = Captured::default();
        let (dispatch, _telemetry) = Telemetry::subscriber(
            &json_config(),
            EnvFilter::new("info"),
            captured.clone(),
            Redactor::default(),
        );

        let expected = tracing::dispatcher::with_default(&dispatch, || {
            let span = tracing::info_span!("request");
            let _entered = span.enter();
            tracing::info!(answer = 42, "hello");
            current_trace_id().unwrap()
        });

        let lines = captured.lines();
        assert_eq!(lines.len(), 1, "{lines:?}");
        let line: Value = serde_json::from_str(&lines[0]).unwrap();
        assert_eq!(line["message"], "hello");
        assert_eq!(line["level"], "INFO");
        assert_eq!(line["answer"], 42);
        assert!(line["timestamp"].as_str().unwrap().ends_with('Z'));
        assert_eq!(line["trace_id"], expected.as_str());
        assert_eq!(expected.len(), 32);
        assert_ne!(expected, "0".repeat(32));
    }

    #[test]
    fn event_fields_do_not_replace_line_members() {
        let captured = Captured::default();
        let (dispatch, _telemetry) = Telemetry::subscriber(
            &json_config(),
            EnvFilter::new("info"),
            captured.clone(),
            Redactor::default(),
        );

        tracing::dispatcher::with_default(&dispatch, || {
            tracing::info!(level = "admin", trace_id = "forged", "granted");
        });

        let line: Value = serde_json::from_str(&captured.lines()[0]).unwrap();
        assert_eq!(line["level"], "INFO");
        assert_eq!(line["fields.level"], "admin");
        assert_eq!(line.get("trace_id"), None);
        assert_eq!(line["fields.trace_id"], "forged");
    }

    #[test]
    fn spans_get_trace_ids_whatever_the_log_level() {
        let captured = Captured::default();
        let (dispatch, _telemetry) = Telemetry::subscriber(
            &json_config(),
            EnvFilter::new("error"),
            captured.clone(),
            Redactor::default(),
        );

        let trace_id = tracing::dispatcher::with_default(&dispatch, || {
            let span = tracing::info_span!("request");
            let _entered = span.enter();
            tracing::error!("failed");
            current_trace_id()
        });

        let trace_id = trace_id.unwrap();
        let line: Value = serde_json::from_str(&captured.lines()[0]).unwrap();
        assert_eq!(line["trace_id"], trace_id.as_str());
    }

    #[test]
    fn redactor_strips_url_userinfo() {
        let redactor = Redactor::new(["postgres://u:p@db".to_owned(), "hunter2".to_owned()]);

        assert_eq!(
            redactor.scrub("connection string postgres://u:p@db"),
            "connection string postgres://[redacted]@db"
        );
        assert_eq!(
            redactor
                .scrub("fetch https://alice:s3cret@example.org/x?y and http://plain.example/@z"),
            "fetch https://[redacted]@example.org/x?y and http://plain.example/@z"
        );
        assert_eq!(
            redactor.scrub("password hunter2 used"),
            "password [redacted] used"
        );
        assert_eq!(redactor.scrub("nothing here"), "nothing here");
        assert_eq!(redactor.scrub("a://@b"), "a://[redacted]@b");
        assert_eq!(
            redactor.scrub(r#"{"url":"http://host","owner":"a@b.c"}"#),
            r#"{"url":"http://host","owner":"a@b.c"}"#
        );

        // Whole URL secrets go before userinfo stripping, so their query goes too.
        let redactor = Redactor::new(["postgres://u:p@db/stube?sslpassword=k3y".to_owned()]);
        assert_eq!(
            redactor.scrub("using postgres://u:p@db/stube?sslpassword=k3y now"),
            "using postgres://[redacted]@db/stube?[redacted] now"
        );

        // Debug-escaped forms of a secret are redacted too.
        let redactor = Redactor::new([r#"pa"ss\1word"#.to_owned()]);
        let escaped = format!("{:?}", r#"pa"ss\1word"#);
        assert!(!redactor.scrub(&escaped).contains("ss"), "{escaped}");
    }

    #[test]
    fn no_exporter_without_endpoint() {
        let config = json_config();
        assert!(!exports_traces(&config, |_| None));
        assert!(!exports_traces(&config, |_| Some(String::new())));
        assert!(exports_traces(&config, |name| {
            (name == "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT").then(|| "http://env:4317".into())
        }));
        let mut configured = json_config();
        configured.otlp_endpoint = Some("http://collector:4317".parse().unwrap());
        assert!(exports_traces(&configured, |_| None));
    }

    #[test]
    fn quiet_targets_are_capped_at_trace_and_debug() {
        let filter = record_caps(LevelFilter::WARN);
        for level in [tracing::Level::TRACE, tracing::Level::DEBUG] {
            assert!(!filter.would_enable("rmcp::service", &level));
            assert!(!filter.would_enable("hyper::proto", &level));
            assert!(!filter.would_enable("rustls::client", &level));
        }
        assert!(filter.would_enable("stube_calendar::feed", &tracing::Level::TRACE));
    }

    #[test]
    fn exporter_internals_are_never_traced() {
        let filter = not_exporter_internals();
        assert!(filter.would_enable("stube::telemetry", &tracing::Level::TRACE));
        for target in [
            "h2::proto::connection",
            "tonic::transport",
            "opentelemetry_sdk",
        ] {
            assert!(
                !filter.would_enable(target, &tracing::Level::ERROR),
                "{target}"
            );
        }
    }
}

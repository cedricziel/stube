//! Logs and traces (design D13): one `tracing` subscriber writing text or JSON lines that
//! carry the current trace ID, and an always-on OpenTelemetry tracer provider so every
//! request has a trace ID even when nothing is exported.

use std::fmt as stdfmt;
use std::sync::{Arc, OnceLock};

use opentelemetry::trace::{TraceContextExt, TracerProvider as _};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::trace::SdkTracerProvider;
use serde_json::{Map, Value};
use stube_sdk::time;
use time::format_description::well_known::Rfc3339;
use tracing::dispatcher::WeakDispatch;
use tracing::field::{Field, Visit};
use tracing::{Dispatch, Event, Subscriber};
use tracing_opentelemetry::OpenTelemetrySpanExt;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, MakeWriter};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{EnvFilter, Registry};

use crate::config::{LogFormat, ObservabilityConfig};

/// The tracer provider behind the subscriber; flush it on shutdown.
#[derive(Debug)]
pub struct Telemetry {
    provider: SdkTracerProvider,
}

impl Telemetry {
    /// The subscriber for `config`, writing log lines to `writer`, and its telemetry.
    /// `filter` is `RUST_LOG` when set, else `observability.log_filter`.
    pub fn subscriber<W>(
        config: &ObservabilityConfig,
        filter: EnvFilter,
        writer: W,
    ) -> (Dispatch, Self)
    where
        W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
    {
        let provider = SdkTracerProvider::builder()
            .with_resource(
                Resource::builder_empty()
                    .with_service_name(config.service_name.clone())
                    .build(),
            )
            .build();
        let tracer = provider.tracer("stube");
        let own_dispatch = Arc::new(OnceLock::new());
        let format = LogLine {
            json: matches!(config.log_format, LogFormat::Json),
            dispatch: Arc::clone(&own_dispatch),
        };
        let subscriber = Registry::default()
            .with(filter)
            .with(tracing_opentelemetry::layer().with_tracer(tracer))
            .with(
                tracing_subscriber::fmt::layer()
                    .event_format(format)
                    .with_writer(writer),
            );
        let dispatch = Dispatch::new(subscriber);
        // Set once, right here; the formatter cannot use the thread's default dispatcher
        // while an event is being dispatched.
        let _ = own_dispatch.set(dispatch.downgrade());
        (dispatch, Self { provider })
    }

    /// Installs the subscriber for `config` as the process default, logging to stdout.
    ///
    /// # Errors
    ///
    /// A global subscriber is already installed.
    pub fn install(
        config: &ObservabilityConfig,
    ) -> Result<Self, tracing::dispatcher::SetGlobalDefaultError> {
        let filter = EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| EnvFilter::new(&config.log_filter));
        let (dispatch, telemetry) = Self::subscriber(config, filter, std::io::stdout);
        tracing::dispatcher::set_global_default(dispatch)?;
        Ok(telemetry)
    }

    /// Flushes and stops the tracer provider.
    pub fn shutdown(self) {
        if let Err(error) = self.provider.shutdown() {
            tracing::warn!(%error, "tracer provider did not shut down cleanly");
        }
    }
}

/// The trace ID of the current span, as 32 lowercase hex digits.
#[must_use]
pub fn current_trace_id() -> Option<String> {
    let cx = tracing::Span::current().context();
    let span_context = cx.span().span_context().clone();
    span_context
        .is_valid()
        .then(|| span_context.trace_id().to_string())
}

/// Formats one log line: text, or a JSON object with `timestamp`, `level`, `target`,
/// `message`, the event's fields and `trace_id`.
struct LogLine {
    json: bool,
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
        let timestamp = time::OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_default();
        let metadata = event.metadata();
        let mut fields = Fields::default();
        event.record(&mut fields);
        let dispatch = self.dispatch.get().and_then(WeakDispatch::upgrade);
        let trace_id = ctx
            .lookup_current()
            .zip(dispatch)
            .and_then(|(span, dispatch)| {
                tracing_opentelemetry::get_otel_context(&span.id(), &dispatch)
                    .map(|cx| cx.span().span_context().clone())
                    .filter(opentelemetry::trace::SpanContext::is_valid)
                    .map(|sc| sc.trace_id().to_string())
            });

        if self.json {
            let mut line = Map::new();
            line.insert("timestamp".into(), timestamp.into());
            line.insert("level".into(), metadata.level().as_str().into());
            line.insert("target".into(), metadata.target().into());
            line.insert("message".into(), fields.message.unwrap_or_default().into());
            for (key, value) in fields.values {
                line.insert(key, value);
            }
            if let Some(trace_id) = trace_id {
                line.insert("trace_id".into(), trace_id.into());
            }
            writeln!(writer, "{}", Value::Object(line))
        } else {
            write!(
                writer,
                "{timestamp} {:>5} {}: {}",
                metadata.level(),
                metadata.target(),
                fields.message.unwrap_or_default()
            )?;
            for (key, value) in fields.values {
                write!(writer, " {key}={value}")?;
            }
            if let Some(trace_id) = trace_id {
                write!(writer, " trace_id={trace_id}")?;
            }
            writeln!(writer)
        }
    }
}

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
        let (dispatch, _telemetry) =
            Telemetry::subscriber(&json_config(), EnvFilter::new("info"), captured.clone());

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
}

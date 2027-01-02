//! Everything the server logs while a test runs.

use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone)]
pub(crate) struct Log(Arc<Mutex<Vec<u8>>>);

impl Log {
    /// Listens to every thread of the process, once in a test file. Its other tests may write
    /// here too, so the values to look for must be of one test only.
    pub(crate) fn start() -> Self {
        static BUFFER: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
        let buffer = BUFFER.get_or_init(|| {
            let buffer = Arc::new(Mutex::new(Vec::new()));
            let writer = Arc::clone(&buffer);
            // The same target caps as the server, so the finest level is read without
            // transport and MCP message records that repeat whole bodies.
            let quiet: Vec<_> = stube::telemetry::QUIET_TARGETS
                .iter()
                .map(|target| format!("{target}=warn"))
                .collect();
            let filter = tracing_subscriber::EnvFilter::new(format!("trace,{}", quiet.join(",")));
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_ansi(false)
                .with_span_events(
                    tracing_subscriber::fmt::format::FmtSpan::NEW
                        | tracing_subscriber::fmt::format::FmtSpan::CLOSE,
                )
                .with_writer(move || Log(Arc::clone(&writer)))
                .try_init();
            buffer
        });
        Self(Arc::clone(buffer))
    }

    pub(crate) fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }

    /// `values` in lower case.
    pub(crate) fn holds_none_of(&self, values: &[&str]) {
        tracing::info!("the end");
        let text = self.text();
        assert!(text.contains("the end"));
        let text = text.to_lowercase();
        for value in values {
            let line = text.lines().find(|line| line.contains(value));
            assert_eq!(line, None, "{value}");
        }
    }
}

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

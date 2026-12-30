//! Everything the server logs while a test runs.

use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub(crate) struct Log(Arc<Mutex<Vec<u8>>>);

impl Log {
    /// Listens to every thread of the process, once in a test file. Its other tests may write
    /// here too, so the values to look for must be of one test only.
    pub(crate) fn start() -> Self {
        let log = Self::default();
        let writer = log.clone();
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(move || writer.clone())
            .init();
        log
    }

    /// `values` in lower case.
    pub(crate) fn holds_none_of(&self, values: &[&str]) {
        tracing::info!("the end");
        let text = String::from_utf8(self.0.lock().unwrap().clone()).unwrap();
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

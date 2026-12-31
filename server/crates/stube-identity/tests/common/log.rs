//! What the server logs while a test runs.

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]

use std::io;
use std::sync::{Arc, Mutex};

/// Everything logged since [`Log::capture`]. A test that uses it is alone in its process,
/// because `tracing` keeps for a whole process which lines nobody wants.
#[derive(Debug, Clone, Default)]
pub struct Log(Arc<Mutex<Vec<u8>>>);

impl io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Log {
    /// Collects every line of this thread until the guard is dropped.
    #[must_use]
    pub fn capture(&self) -> tracing::subscriber::DefaultGuard {
        let writer = self.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::set_default(subscriber)
    }

    /// The lines so far.
    #[must_use]
    #[expect(
        clippy::missing_panics_doc,
        reason = "fixtures fail the test by panicking"
    )]
    pub fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

use std::time::{Duration, Instant};

/// How much text one answer may read, and for how long.
#[derive(Debug, Clone)]
pub struct Budget {
    end: Instant,
    bytes: usize,
}

impl Budget {
    /// Starts counting now.
    #[must_use]
    pub fn new(time: Duration, bytes: usize) -> Self {
        Self {
            end: Instant::now() + time,
            bytes,
        }
    }

    /// Whether there is room to read one more event. Once there is not, there never is:
    /// a smaller event after a large one must not make the answer look complete.
    pub fn take(&mut self, source: &str) -> bool {
        self.bytes = self.bytes.saturating_sub(source.len());
        self.bytes > 0 && !self.is_late()
    }

    pub(crate) fn is_late(&self) -> bool {
        Instant::now() >= self.end
    }
}

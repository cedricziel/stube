//! Says in the log when events wait for an open transaction. PostgreSQL counts transactions
//! for the whole server, so it can be one of another program.

use std::time::Duration;

use tokio::time::Instant;

/// How old the oldest waiting event is before the log says so.
pub(crate) const LIMIT: Duration = Duration::from_mins(1);

/// How long the log stays quiet after a warning while events still wait.
pub(crate) const REPEAT: Duration = Duration::from_mins(10);

/// What the log should say now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Note {
    Waiting,
    Resumed,
}

/// Remembers what the log said about waiting events.
#[derive(Debug, Default)]
pub(crate) struct HeldBack {
    over: bool,
    warned: Option<Instant>,
}

impl HeldBack {
    /// Takes the age of the oldest waiting event after a pass of the sequencer.
    ///
    /// One pass over the limit says nothing yet: an event gets its age when its transaction
    /// writes it, so one from a long transaction is old when it first appears.
    pub(crate) fn note(&mut self, lag: Duration, now: Instant) -> Option<Note> {
        if lag <= LIMIT {
            self.over = false;
            return self.warned.take().map(|_| Note::Resumed);
        }
        let first = !std::mem::replace(&mut self.over, true);
        let quiet = self.warned.is_some_and(|at| now - at < REPEAT);
        if first || quiet {
            return None;
        }
        self.warned = Some(now);
        Some(Note::Waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn warns_after_the_limit() {
        let (mut held, now) = (HeldBack::default(), Instant::now());
        assert_eq!(held.note(LIMIT, now), None);
        assert_eq!(held.note(LIMIT + SECOND, now), None);
        assert_eq!(held.note(LIMIT + SECOND, now), Some(Note::Waiting));
    }

    #[test]
    fn repeats_every_ten_minutes_and_says_when_it_is_over() {
        let (mut held, now) = (HeldBack::default(), Instant::now());
        let notes: Vec<(u64, Note)> = (0..1500)
            .filter_map(|s| {
                let at = Duration::from_secs(s);
                Some((s, held.note(LIMIT + SECOND + at, now + at)?))
            })
            .collect();
        let waiting = [1, 601, 1201].map(|s| (s, Note::Waiting));
        assert_eq!(notes, waiting);
        let end = now + Duration::from_mins(25);
        assert_eq!(held.note(Duration::ZERO, end), Some(Note::Resumed));
        assert_eq!(held.note(Duration::ZERO, end), None);
        // The next time is a new one.
        assert_eq!(held.note(LIMIT + SECOND, end), None);
        assert_eq!(held.note(LIMIT + SECOND, end), Some(Note::Waiting));
    }

    #[test]
    fn says_nothing_in_normal_running() {
        let (mut held, now) = (HeldBack::default(), Instant::now());
        for s in 0..1000 {
            let lag = if s % 10 == 0 { LIMIT * 3 } else { SECOND * 2 };
            assert_eq!(held.note(lag, now + Duration::from_secs(s)), None);
        }
    }
}

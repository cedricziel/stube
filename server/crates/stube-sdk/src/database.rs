//! A database with no room. PostgreSQL says so with SQLSTATE 53100, and a person reads the
//! same `insufficient-storage` as when the disk of the files is full.

use std::cell::Cell;
use std::error::Error;

use sqlx::postgres::PgDatabaseError;

const DISK_FULL: &str = "53100";

/// Marks a response that says which storage is full, which only a member may read.
#[derive(Debug, Clone, Copy)]
pub struct NamesFullStorage;

tokio::task_local! {
    static FULL: Cell<bool>;
}

/// Runs `work`, one request or tool call. Once [`note`] has seen a full database in it, an
/// `internal` problem made in it is `insufficient-storage` instead.
pub async fn watch<F: Future>(work: F) -> F::Output {
    FULL.scope(Cell::new(false), work).await
}

/// Remembers that `error`, or a cause of it, is PostgreSQL's `disk_full`. Call it where a
/// database error loses its cause before it becomes a problem.
pub fn note(error: &(dyn Error + 'static)) {
    let mut cause = Some(error);
    while let Some(current) = cause {
        // A transparent wrapper skips `sqlx::Error` in its chain, so the server's own error
        // is looked for too.
        let code = if let Some(sqlx::Error::Database(database)) = current.downcast_ref() {
            database.code()
        } else {
            current
                .downcast_ref::<PgDatabaseError>()
                .map(|database| database.code().into())
        };
        if code.is_some_and(|code| code == DISK_FULL) {
            // Outside `watch`, such as in a background job, nobody reads the answer.
            let _ = FULL.try_with(|full| full.set(true));
            return;
        }
        cause = current.source();
    }
}

/// Whether [`note`] has seen a full database in this request.
pub(crate) fn full() -> bool {
    FULL.try_with(Cell::get).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;
    use std::fmt;

    use sqlx::error::{DatabaseError, ErrorKind};

    use super::*;
    use crate::{CoreProblem, Problem};

    /// A database error with SQLSTATE `0`.
    #[derive(Debug)]
    struct State(&'static str);

    impl fmt::Display for State {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
    }

    impl Error for State {}

    impl DatabaseError for State {
        fn message(&self) -> &str {
            self.0
        }

        fn code(&self) -> Option<Cow<'_, str>> {
            Some(self.0.into())
        }

        fn as_error(&self) -> &(dyn Error + Send + Sync + 'static) {
            self
        }

        fn as_error_mut(&mut self) -> &mut (dyn Error + Send + Sync + 'static) {
            self
        }

        fn into_error(self: Box<Self>) -> Box<dyn Error + Send + Sync + 'static> {
            self
        }

        fn kind(&self) -> ErrorKind {
            ErrorKind::Other
        }
    }

    fn database(state: &'static str) -> sqlx::Error {
        sqlx::Error::Database(Box::new(State(state)))
    }

    #[derive(Debug, thiserror::Error)]
    #[error("could not save")]
    struct Wrapped(#[source] sqlx::Error);

    fn assert_full(problem: &Problem) {
        assert_eq!(
            problem.type_uri(),
            CoreProblem::InsufficientStorage.type_uri()
        );
        assert_eq!(problem.extensions()["scope"], "instance");
    }

    #[tokio::test]
    async fn a_full_database_is_insufficient_storage() {
        watch(async {
            assert_full(&Problem::internal(&database("53100")));
        })
        .await;
        watch(async {
            assert_full(&Problem::internal(&Wrapped(database("53100"))));
        })
        .await;
    }

    #[tokio::test]
    async fn a_cause_noted_before_it_was_lost_still_counts() {
        watch(async {
            note(&database("53100"));
            assert_full(&Problem::core(CoreProblem::Internal));
        })
        .await;
    }

    #[tokio::test]
    async fn any_other_failure_stays_internal_and_one_request_says_nothing_about_the_next() {
        watch(async {
            let other = Problem::internal(&database("53200"));
            assert_eq!(other.type_uri(), CoreProblem::Internal.type_uri());
        })
        .await;
        watch(async { note(&database("53100")) }).await;
        watch(async {
            let next = Problem::core(CoreProblem::Internal);
            assert_eq!(next.type_uri(), CoreProblem::Internal.type_uri());
        })
        .await;
    }
}

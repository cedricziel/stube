//! The two things photos are read for. Each has its own switch, model, job and state, and the
//! same code works through both.

use std::time::Duration;

use stube_sdk::db::sqlx::AssertSqlSafe;

use crate::intelligence::Wants;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Work {
    /// Finding photos by what they show.
    Search,
    /// Finding the faces in photos.
    Faces,
}

impl Work {
    pub(super) const ALL: [Self; 2] = [Self::Search, Self::Faces];

    /// Whether a household that wants `wants` lets its photos be read for this.
    pub(super) const fn is_wanted(self, wants: Wants) -> bool {
        match self {
            Self::Search => wants.embedding,
            Self::Faces => wants.faces,
        }
    }

    /// `statement` for this work: `{households}` and `{photos}` stand for its tables with a row
    /// for each household and photo, `{due}` for the condition that the photo `s` can be read
    /// now, because it waits and no running batch has claimed it.
    pub(super) fn sql(self, statement: &'static str) -> AssertSqlSafe<String> {
        let (households, photos) = match self {
            Self::Search => ("m_photos.ml_household_state", "m_photos.ml_asset_state"),
            Self::Faces => (
                "m_photos.ml_face_household_state",
                "m_photos.ml_face_asset_state",
            ),
        };
        let due = "s.needed AND s.next_attempt_at <= now() \
                   AND (s.claimed_until IS NULL OR s.claimed_until < now())";
        AssertSqlSafe(
            statement
                .replace("{households}", households)
                .replace("{photos}", photos)
                .replace("{due}", due),
        )
    }

    /// The job that reads.
    pub(super) const fn job(self) -> &'static str {
        match self {
            Self::Search => super::PROCESS,
            Self::Faces => super::DETECT,
        }
    }

    /// How long one job reads before it lets others go first. Both jobs share one place in the
    /// queue, and a new photo should be found by the search within minutes also while the faces
    /// of a large library are looked for.
    pub(super) const fn budget(self) -> Duration {
        match self {
            Self::Search => Duration::from_secs(240),
            Self::Faces => Duration::from_secs(60),
        }
    }
}

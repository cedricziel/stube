//! Music's client-visible library events (design D13).

use serde_json::{Value, json};
use stube_sdk::events::{EventError, EventId, EventType, NewEvent};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{GlobalId, ModuleCtx};

/// The change represented by a library event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// An object entered the visible library.
    Created,
    /// A visible object changed.
    Updated,
    /// An object left the visible library.
    Deleted,
}

impl Change {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Updated => "updated",
            Self::Deleted => "deleted",
        }
    }
}

/// A Music subject and the title-free metadata safe to publish about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    /// A track: album, artists and source file ids only.
    Track {
        /// The global track id.
        id: GlobalId,
        /// The track's row revision.
        revision: i64,
        /// The album, if assigned.
        album: Option<GlobalId>,
        /// The track's artists.
        artists: Vec<GlobalId>,
        /// The source file id.
        file: GlobalId,
    },
    /// An album: album artist ids only.
    Album {
        /// The global album id.
        id: GlobalId,
        /// The album's row revision.
        revision: i64,
        /// The album artists.
        artists: Vec<GlobalId>,
    },
    /// An artist. Its event data is empty.
    Artist {
        /// The global artist id.
        id: GlobalId,
        /// The artist's row revision.
        revision: i64,
    },
    /// A playlist: owner id only.
    Playlist {
        /// The global playlist id.
        id: GlobalId,
        /// The playlist's row revision.
        revision: i64,
        /// The playlist owner account id.
        owner: GlobalId,
    },
}

/// Music's declared event types, visible to clients with `view` on the subject.
#[must_use]
pub fn event_types() -> [EventType; 12] {
    [
        event_type("track", "created"),
        event_type("track", "updated"),
        event_type("track", "deleted"),
        event_type("album", "created"),
        event_type("album", "updated"),
        event_type("album", "deleted"),
        event_type("artist", "created"),
        event_type("artist", "updated"),
        event_type("artist", "deleted"),
        event_type("playlist", "created"),
        event_type("playlist", "updated"),
        event_type("playlist", "deleted"),
    ]
}

fn event_type(object: &str, change: &str) -> EventType {
    EventType::new(format!("dev.stube.music.{object}.{change}")).client_visible("view")
}

/// Publishes the event inside the caller's existing household transaction.
///
/// The host writes the event through that transaction, so it is durable only if the
/// library change commits. Payloads are restricted to ids and never contain titles or
/// child counts.
///
/// # Errors
///
/// Returns the capability or persistence error from the module's Events service.
pub async fn publish(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    change: Change,
    subject: Subject,
) -> Result<EventId, EventError> {
    let (object, id, revision, data): (&str, GlobalId, i64, Value) = match subject {
        Subject::Track {
            id,
            revision,
            album,
            artists,
            file,
        } => (
            "track",
            id,
            revision,
            json!({"album": album, "artists": artists, "file": file}),
        ),
        Subject::Album {
            id,
            revision,
            artists,
        } => ("album", id, revision, json!({"artists": artists})),
        Subject::Artist { id, revision } => ("artist", id, revision, json!({})),
        Subject::Playlist {
            id,
            revision,
            owner,
        } => ("playlist", id, revision, json!({"owner": owner})),
    };
    let type_ = format!("dev.stube.music.{object}.{}", change.as_str());
    let event = NewEvent::new(type_, id, data.to_string()).subject_version(revision);
    ctx.events()?.publish(tx, event).await
}

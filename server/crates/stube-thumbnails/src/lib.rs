//! The core's previews of pictures (change `shared-thumbnails`): one per file and content,
//! so the state of a preview depends only on its file and on what people who can see that
//! file did.

mod accounts;
mod decode;
mod job;
mod service;

pub use decode::DecoderSettings;
pub use job::{QUEUE, RENDER_GUEST_JOB, RENDER_JOB, ThumbnailsHandle, contribute};
pub use service::ModuleThumbnails;

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

const MIGRATIONS: [Migration; 2] = [
    Migration {
        version: 1,
        name: "thumbnails",
        sql: include_str!("../migrations/0001_thumbnails.sql"),
    },
    Migration {
        version: 2,
        name: "removal",
        sql: include_str!("../migrations/0002_removal.sql"),
    },
];

/// The migrations of `core/thumbnails`, applied after `core/db`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("thumbnails", &MIGRATIONS)
}

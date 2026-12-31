//! `core/notify`: each account's inbox, per household (notifications-and-outbound
//! design D4 and D13). Modules send through `ctx.notify()`; nothing leaves the server.

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

mod export;
pub mod http;
pub mod kinds;
mod language;
mod lifecycle;
pub mod preferences;
pub mod prefs;
mod send;
pub mod write;

pub use kinds::Catalog;
pub use lifecycle::purge_module;
pub use send::NotifyService;

const MIGRATIONS: [Migration; 2] = [
    Migration {
        version: 1,
        name: "notify",
        sql: include_str!("../migrations/0001_notify.sql"),
    },
    Migration {
        version: 2,
        name: "dismissed",
        sql: include_str!("../migrations/0002_dismissed.sql"),
    },
];

/// The migrations of `core/notify`, applied after `core/identity`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("notify", &MIGRATIONS)
}

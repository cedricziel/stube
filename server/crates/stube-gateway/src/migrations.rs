//! The gateway's tables (design §8, §11), tracked as `core/gateway` in schema `core`.

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

/// The migrations of `core/gateway`, applied after `core/db`.
const MIGRATIONS: [Migration; 3] = [
    Migration {
        version: 1,
        name: "idempotency_keys",
        sql: include_str!("../migrations/0001_idempotency_keys.sql"),
    },
    Migration {
        version: 2,
        name: "changes",
        sql: include_str!("../migrations/0002_changes.sql"),
    },
    Migration {
        version: 3,
        name: "instance_idempotency",
        sql: include_str!("../migrations/0003_instance_idempotency.sql"),
    },
];

/// The gateway tables' migrations, tracked as `core/gateway` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("gateway", &MIGRATIONS)
}

//! The idempotency store (design §8): `core.idempotency_keys`, its migration, the REST
//! request fingerprint and `PgIdempotency`.

mod fingerprint;
mod store;

pub use fingerprint::rest_fingerprint;
pub use store::PgIdempotency;

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

/// The migrations of `core/gateway`, applied after `core/db`.
const MIGRATIONS: [Migration; 1] = [Migration {
    version: 1,
    name: "idempotency_keys",
    sql: include_str!("../../migrations/0001_idempotency_keys.sql"),
}];

/// The gateway tables' migrations, tracked as `core/gateway` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("gateway", &MIGRATIONS)
}

#[cfg(test)]
mod tests;

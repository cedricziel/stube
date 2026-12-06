//! The idempotency store (design §8): `core.idempotency_keys`, its migration, the REST
//! request fingerprint, `PgIdempotency` and the layer that uses it.

mod fingerprint;
mod layer;
mod store;
mod sweep;

pub use fingerprint::rest_fingerprint;
pub(crate) use layer::with_idempotency;
pub use layer::{IDEMPOTENCY_KEY, IDEMPOTENCY_REPLAYED};
pub use store::PgIdempotency;
pub use sweep::{IdempotencySweeper, sweep_expired};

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

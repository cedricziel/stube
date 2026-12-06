//! PostgreSQL for the Stube core: the connection pool, migrations and
//! household isolation.

mod household;
pub mod households;
mod instance;
pub mod invariants;
pub mod migrate;
mod pool;
pub mod sealer;
#[cfg(feature = "testing")]
pub mod testing;

pub use household::ModuleTxSource;
pub use instance::InstanceTx;
pub use pool::{Db, DbError, DbSettings};

use stube_sdk::Migration;

/// The migrations of `core/db`, the tracking key of this crate.
pub(crate) const CORE_DB_KEY: &str = "core/db";

/// `core/db` migration 1: the household isolation helpers and
/// `core.households`. The one migration that may define policies.
pub(crate) const CORE_DB_0001: Migration = Migration {
    version: 1,
    name: "tenancy",
    sql: include_str!("../migrations/0001_tenancy.sql"),
};

static CORE_DB_MIGRATIONS: [Migration; 1] = [CORE_DB_0001];

/// The migrations of this crate, applied first at startup.
#[must_use]
pub fn core_migrations() -> migrate::MigrationSource {
    migrate::MigrationSource::core("db", &CORE_DB_MIGRATIONS)
}

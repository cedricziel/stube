//! PostgreSQL for the Stube core: the connection pool, migrations and
//! household isolation.

mod household;
pub mod household_modules;
pub mod households;
mod instance;
pub mod instance_settings;
pub mod invariants;
pub mod master_key;
pub mod migrate;
mod pool;
pub mod restores;
pub mod sealer;
pub mod settings;
#[cfg(feature = "testing")]
pub mod testing;
pub mod versions;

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

static CORE_DB_MIGRATIONS: [Migration; 8] = [
    CORE_DB_0001,
    Migration {
        version: 2,
        name: "sealing_keys",
        sql: include_str!("../migrations/0002_sealing_keys.sql"),
    },
    Migration {
        version: 3,
        name: "household_modules",
        sql: include_str!("../migrations/0003_household_modules.sql"),
    },
    Migration {
        version: 4,
        name: "settings",
        sql: include_str!("../migrations/0004_settings.sql"),
    },
    Migration {
        version: 5,
        name: "exports",
        sql: include_str!("../migrations/0005_exports.sql"),
    },
    Migration {
        version: 6,
        name: "module_instance_settings",
        sql: include_str!("../migrations/0006_module_instance_settings.sql"),
    },
    Migration {
        version: 7,
        name: "module_write_gate",
        sql: include_str!("../migrations/0007_module_write_gate.sql"),
    },
    Migration {
        version: 8,
        name: "version_floor",
        sql: include_str!("../migrations/0008_version_floor.sql"),
    },
];

/// The migrations of this crate, applied first at startup.
#[must_use]
pub fn core_migrations() -> migrate::MigrationSource {
    migrate::MigrationSource::core("db", &CORE_DB_MIGRATIONS)
}

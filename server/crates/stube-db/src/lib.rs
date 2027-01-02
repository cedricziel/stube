//! PostgreSQL for the Stube core: the connection pool, migrations and
//! household isolation.

pub mod backups;
mod household;
pub mod household_modules;
pub mod households;
mod instance;
pub mod instance_audit;
pub mod instance_settings;
pub mod invariants;
pub mod master_key;
pub mod migrate;
pub mod module_packages;
mod pool;
pub mod records;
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

/// `core/db` migration 10: the function through which the read-only backup login records
/// an attempt. It needs `SECURITY DEFINER`, so it is the one other migration exempt from
/// the schema-only check.
pub(crate) const CORE_DB_0010: Migration = Migration {
    version: 10,
    name: "backup_recorder",
    sql: include_str!("../migrations/0010_backup_recorder.sql"),
};

static CORE_DB_MIGRATIONS: [Migration; 18] = [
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
    Migration {
        version: 9,
        name: "backup_status",
        sql: include_str!("../migrations/0009_backup_status.sql"),
    },
    CORE_DB_0010,
    Migration {
        version: 11,
        name: "records",
        sql: include_str!("../migrations/0011_records.sql"),
    },
    Migration {
        version: 12,
        name: "instance_audit",
        sql: include_str!("../migrations/0012_instance_audit.sql"),
    },
    Migration {
        version: 13,
        name: "record_comparisons",
        sql: include_str!("../migrations/0013_record_comparisons.sql"),
    },
    Migration {
        version: 14,
        name: "record_comparison_consumer",
        sql: include_str!("../migrations/0014_record_comparison_consumer.sql"),
    },
    Migration {
        version: 15,
        name: "record_approvals",
        sql: include_str!("../migrations/0015_record_approvals.sql"),
    },
    Migration {
        version: 16,
        name: "module_packages",
        sql: include_str!("../migrations/0016_module_packages.sql"),
    },
    Migration {
        version: 17,
        name: "household_purge_started",
        sql: include_str!("../migrations/0017_household_purge_started.sql"),
    },
    Migration {
        version: 18,
        name: "household_tracked_since",
        sql: include_str!("../migrations/0018_household_tracked_since.sql"),
    },
];

/// The migrations of this crate, applied first at startup.
#[must_use]
pub fn core_migrations() -> migrate::MigrationSource {
    migrate::MigrationSource::core("db", &CORE_DB_MIGRATIONS)
}

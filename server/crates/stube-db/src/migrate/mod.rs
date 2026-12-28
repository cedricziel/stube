//! The migration runner: one tracking row per applied migration, applied
//! in source order under a database-wide advisory lock.

mod schema_only;

use std::collections::HashMap;

use sha2::{Digest, Sha256};
use sqlx::postgres::PgConnection;
use sqlx::{AssertSqlSafe, Connection, Executor};
use stube_sdk::Migration;

use crate::Db;

/// Versions are stored in an `integer` column.
const MAX_VERSION: u32 = i32::MAX.unsigned_abs();

/// `pg_advisory_lock` key held while migrating ("STUBE").
const LOCK_KEY: i64 = 0x0053_5455_4245;

const BOOTSTRAP: &str = "\
CREATE SCHEMA IF NOT EXISTS core;
CREATE TABLE IF NOT EXISTS core.schema_migrations (
  source text NOT NULL,
  version integer NOT NULL,
  name text NOT NULL,
  checksum bytea NOT NULL,
  applied_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (source, version));";

/// The migrations of one core component or module, applied into one schema.
#[derive(Debug, Clone)]
pub struct MigrationSource {
    key: String,
    schema: String,
    migrations: &'static [Migration],
}

impl MigrationSource {
    /// Migrations of a core crate (`core/<component>`), into schema `core`.
    #[must_use]
    pub fn core(component: &str, migrations: &'static [Migration]) -> Self {
        Self {
            key: format!("core/{component}"),
            schema: "core".into(),
            migrations,
        }
    }

    /// Migrations of a module, into schema `m_<id>` (hyphens become
    /// underscores), which is also the tracking key.
    #[must_use]
    pub fn module(id: &str, migrations: &'static [Migration]) -> Self {
        let schema = format!("m_{}", id.replace('-', "_"));
        Self {
            key: schema.clone(),
            schema,
            migrations,
        }
    }

    /// The source's tracking key and its newest version.
    #[must_use]
    pub fn latest(&self) -> (&str, u32) {
        let version = self.migrations.last().map_or(0, |last| last.version);
        (&self.key, version)
    }

    /// The embedded migration with the recorded `version`; versions are
    /// positions after [`Self::validate`].
    fn embedded(&self, version: i32) -> Option<&'static Migration> {
        let index = usize::try_from(version).ok()?.checked_sub(1)?;
        self.migrations.get(index)
    }

    /// Checks that versions run 1, 2, … without gaps and that the schema is
    /// a plain lowercase identifier.
    fn validate(&self) -> Result<(), MigrateError> {
        if !is_plain_schema(&self.schema) {
            return Err(MigrateError::InvalidSchema {
                schema: self.schema.clone(),
            });
        }
        if self.migrations.len() > MAX_VERSION as usize {
            return Err(MigrateError::VersionGap {
                source_key: self.key.clone(),
                expected: MAX_VERSION,
                found: u32::MAX,
            });
        }
        for (expected, migration) in (1..).zip(self.migrations) {
            if migration.version != expected {
                return Err(MigrateError::VersionGap {
                    source_key: self.key.clone(),
                    expected,
                    found: migration.version,
                });
            }
            // `core/db` migration 1 defines the helpers and policies, and migration 10
            // the one `SECURITY DEFINER` function. Each is trusted by source, version
            // and exact text, so an edited copy or another source with the same SQL is
            // still checked.
            let trusted = self.key == crate::CORE_DB_KEY
                && [crate::CORE_DB_0001, crate::CORE_DB_0010].contains(migration);
            if !trusted {
                schema_only::check(&self.schema, migration.sql).map_err(|reason| {
                    MigrateError::NotSchemaOnly {
                        source_key: self.key.clone(),
                        version: migration.version,
                        reason,
                    }
                })?;
            }
        }
        Ok(())
    }
}

/// A migration failure; startup stops.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum MigrateError {
    /// A schema name is not a plain lowercase identifier.
    #[error("migration schema `{schema}` is not a plain lowercase identifier")]
    InvalidSchema {
        /// The schema.
        schema: String,
    },
    /// Embedded versions do not run 1, 2, … without gaps.
    #[error("migrations of {source_key}: expected version {expected}, found {found}")]
    VersionGap {
        /// The source's tracking key.
        source_key: String,
        /// The version that should come next.
        expected: u32,
        /// The version found instead.
        found: u32,
    },
    /// A migration does more than change its own schema.
    #[error("migration {source_key} version {version} is refused: {reason}")]
    NotSchemaOnly {
        /// The source's tracking key.
        source_key: String,
        /// The migration version.
        version: u32,
        /// The statement kind or construct that is not allowed.
        reason: String,
    },
    /// An applied migration's SQL was edited after it ran.
    #[error("migration {source_key} version {version} was changed after it was applied")]
    ChecksumMismatch {
        /// The source's tracking key.
        source_key: String,
        /// The migration version.
        version: u32,
    },
    /// The database records a migration this binary does not have.
    #[error(
        "the database has migration {source_key} version {version}, which this binary does not \
         know; it was migrated by a newer version of Stube"
    )]
    UnknownVersion {
        /// The source's tracking key.
        source_key: String,
        /// The recorded version.
        version: i64,
    },
    /// The database has not applied a migration this binary carries: a process that does
    /// not migrate, such as `stube worker`, refuses to run ahead of the schema.
    #[error(
        "the database is missing migration {source_key} version {version}; start the server \
         once to apply it"
    )]
    Pending {
        /// The source's tracking key.
        source_key: String,
        /// The version that is not applied.
        version: u32,
    },
    /// A migration's SQL failed; its changes were rolled back.
    #[error("migration {source_key} version {version} ({name}) failed: {reason}")]
    Failed {
        /// The source's tracking key (`core/<component>` or `m_<module>`).
        source_key: String,
        /// The migration version.
        version: u32,
        /// The migration name.
        name: &'static str,
        /// The database error.
        reason: String,
    },
    /// A bookkeeping query failed.
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// What a run applied.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct MigrateReport {
    /// `(tracking key, version)` of every migration applied, in order.
    pub applied: Vec<(String, u32)>,
}

/// The schema of module `id`: `m_<id>` with hyphens as underscores, or
/// `None` unless that is a plain lowercase identifier PostgreSQL keeps whole.
pub(crate) fn module_schema(id: &str) -> Option<String> {
    let schema = format!("m_{}", id.replace('-', "_"));
    is_plain_schema(&schema).then_some(schema)
}

fn is_plain_schema(schema: &str) -> bool {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    !schema.is_empty() && schema.len() <= 63 && schema.chars().all(plain)
}

/// Applies every pending migration of `sources`, in order.
///
/// Concurrent runners serialize on an advisory lock, so each migration runs
/// once. Each migration runs in its own transaction with its schema first on
/// the `search_path` and is recorded in that transaction.
///
/// # Errors
///
/// See [`MigrateError`]; versions are checked before the database is touched.
pub async fn migrate(db: &Db, sources: &[MigrationSource]) -> Result<MigrateReport, MigrateError> {
    for source in sources {
        source.validate()?;
    }
    // A dedicated connection: closing it releases the session-level lock,
    // even when the run fails half-way.
    let options = db.pool().connect_options();
    let connect = PgConnection::connect_with(&options);
    let mut conn = tokio::time::timeout(db.pool().options().get_acquire_timeout(), connect)
        .await
        .map_err(|_| sqlx::Error::PoolTimedOut)??;
    // Waiting for another runner's lock and long DDL (index builds) must not
    // hit the pool's statement timeout.
    sqlx::query("SELECT set_config('statement_timeout', '0', false)")
        .execute(&mut conn)
        .await?;
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(LOCK_KEY)
        .execute(&mut conn)
        .await?;
    let result = migrate_locked(&mut conn, sources).await;
    let _ = conn.close().await;
    result
}

/// Fails when the database has not applied every migration of `sources`, without
/// applying anything: a process that does not migrate, such as `stube worker`, refuses to
/// run ahead of the schema (Migration Plan). An edited or unknown recorded migration is
/// refused as well, exactly as [`migrate`] would.
///
/// # Errors
///
/// [`MigrateError::Pending`] for the first migration the database misses,
/// [`MigrateError::UnknownVersion`] or [`MigrateError::ChecksumMismatch`] for a database
/// this binary does not match, or a failure reading the records.
pub async fn require_current(db: &Db, sources: &[MigrationSource]) -> Result<(), MigrateError> {
    for source in sources {
        source.validate()?;
    }
    let mut conn = db.pool().acquire().await?;
    let bootstrapped: bool =
        sqlx::query_scalar("SELECT to_regclass('core.schema_migrations') IS NOT NULL")
            .fetch_one(&mut *conn)
            .await?;
    for source in sources {
        let recorded = if bootstrapped {
            check_recorded(&mut conn, source).await?
        } else {
            HashMap::new()
        };
        let missing = source
            .migrations
            .iter()
            .find(|migration| !recorded.contains_key(&db_version(migration)))
            .map(|migration| migration.version);
        if let Some(version) = missing {
            return Err(MigrateError::Pending {
                source_key: source.key.clone(),
                version,
            });
        }
    }
    Ok(())
}

async fn migrate_locked(
    conn: &mut PgConnection,
    sources: &[MigrationSource],
) -> Result<MigrateReport, MigrateError> {
    conn.execute(BOOTSTRAP).await?;
    // Check every source before applying anything, so a refused start
    // leaves the database as it was.
    let mut recorded = Vec::with_capacity(sources.len());
    for source in sources {
        recorded.push(check_recorded(conn, source).await?);
    }
    let mut report = MigrateReport::default();
    for (source, recorded) in sources.iter().zip(&recorded) {
        conn.execute(AssertSqlSafe(format!(
            "CREATE SCHEMA IF NOT EXISTS {}",
            source.schema
        )))
        .await?;
        for migration in source.migrations {
            if !recorded.contains_key(&db_version(migration)) {
                apply(conn, source, migration).await?;
                report.applied.push((source.key.clone(), migration.version));
            }
        }
    }
    Ok(report)
}

/// The recorded versions of `source`, after checking that each is embedded
/// unchanged.
async fn check_recorded(
    conn: &mut PgConnection,
    source: &MigrationSource,
) -> Result<HashMap<i32, Vec<u8>>, MigrateError> {
    let recorded: HashMap<i32, Vec<u8>> =
        sqlx::query_as("SELECT version, checksum FROM core.schema_migrations WHERE source = $1")
            .bind(&source.key)
            .fetch_all(&mut *conn)
            .await?
            .into_iter()
            .collect();
    for (&version, checksum) in &recorded {
        let Some(migration) = source.embedded(version) else {
            return Err(MigrateError::UnknownVersion {
                source_key: source.key.clone(),
                version: i64::from(version),
            });
        };
        if checksum.as_slice() != checksum_of(migration).as_slice() {
            return Err(MigrateError::ChecksumMismatch {
                source_key: source.key.clone(),
                version: migration.version,
            });
        }
    }
    Ok(recorded)
}

async fn apply(
    conn: &mut PgConnection,
    source: &MigrationSource,
    migration: &Migration,
) -> Result<(), MigrateError> {
    let failed = |e: sqlx::Error| MigrateError::Failed {
        source_key: source.key.clone(),
        version: migration.version,
        name: migration.name,
        reason: e.to_string(),
    };
    let mut tx = conn.begin().await?;
    sqlx::query("SELECT set_config('search_path', $1, true)")
        .bind(format!("{}, public", source.schema))
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql(migration.sql)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    sqlx::query(
        "INSERT INTO core.schema_migrations (source, version, name, checksum) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(&source.key)
    .bind(db_version(migration))
    .bind(migration.name)
    .bind(checksum_of(migration).as_slice())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

fn checksum_of(migration: &Migration) -> Vec<u8> {
    Sha256::digest(migration.sql).to_vec()
}

/// The stored version; [`MigrationSource::validate`] keeps versions within
/// `1..=MAX_VERSION`, so the conversion is exact.
fn db_version(migration: &Migration) -> i32 {
    i32::try_from(migration.version).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests;

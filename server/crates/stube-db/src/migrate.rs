//! The migration runner: one tracking row per applied migration, applied
//! in source order under a cluster-wide advisory lock.

use sha2::{Digest, Sha256};
use sqlx::postgres::PgConnection;
use sqlx::{AssertSqlSafe, Connection, Executor};
use stube_sdk::Migration;

use crate::Db;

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

    /// Checks that versions run 1, 2, … without gaps and that the schema is
    /// a plain lowercase identifier.
    fn validate(&self) -> Result<(), MigrateError> {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        if self.schema.is_empty() || self.schema.len() > 63 || !self.schema.chars().all(plain) {
            return Err(MigrateError::InvalidSchema {
                schema: self.schema.clone(),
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
        version: u32,
    },
    /// A migration's SQL failed; its changes were rolled back.
    #[error("migration {schema} version {version} ({name}) failed: {reason}")]
    Failed {
        /// The schema.
        schema: String,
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
    /// `(schema, version)` of every migration applied, in order.
    pub applied: Vec<(String, u32)>,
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
    let mut conn = db.pool().acquire().await?;
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(LOCK_KEY)
        .execute(&mut *conn)
        .await?;
    let result = migrate_locked(&mut conn, sources).await;
    let unlocked = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(LOCK_KEY)
        .execute(&mut *conn)
        .await;
    if unlocked.is_err() {
        // Never return a connection that may still hold the lock.
        let _ = conn.detach().close().await;
    }
    result
}

async fn migrate_locked(
    conn: &mut PgConnection,
    sources: &[MigrationSource],
) -> Result<MigrateReport, MigrateError> {
    conn.execute(BOOTSTRAP).await?;
    let mut report = MigrateReport::default();
    for source in sources {
        conn.execute(AssertSqlSafe(format!(
            "CREATE SCHEMA IF NOT EXISTS {}",
            source.schema
        )))
        .await?;
        let recorded: Vec<(i32, Vec<u8>)> = sqlx::query_as(
            "SELECT version, checksum FROM core.schema_migrations WHERE source = $1",
        )
        .bind(&source.key)
        .fetch_all(&mut *conn)
        .await?;
        for (version, checksum) in &recorded {
            let version = u32::try_from(*version).unwrap_or(0);
            let embedded = source.migrations.iter().find(|m| m.version == version);
            let Some(migration) = embedded else {
                return Err(MigrateError::UnknownVersion {
                    source_key: source.key.clone(),
                    version,
                });
            };
            if checksum.as_slice() != Sha256::digest(migration.sql).as_slice() {
                return Err(MigrateError::ChecksumMismatch {
                    source_key: source.key.clone(),
                    version,
                });
            }
        }
        for migration in source.migrations {
            let applied = recorded
                .iter()
                .any(|(v, _)| u32::try_from(*v).is_ok_and(|v| v == migration.version));
            if !applied {
                apply(conn, source, migration).await?;
                report
                    .applied
                    .push((source.schema.clone(), migration.version));
            }
        }
    }
    Ok(report)
}

async fn apply(
    conn: &mut PgConnection,
    source: &MigrationSource,
    migration: &Migration,
) -> Result<(), MigrateError> {
    let failed = |e: sqlx::Error| MigrateError::Failed {
        schema: source.schema.clone(),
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
    .bind(i32::try_from(migration.version).unwrap_or(i32::MAX))
    .bind(migration.name)
    .bind(Sha256::digest(migration.sql).as_slice())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn m(version: u32) -> Migration {
        Migration {
            version,
            name: "m",
            sql: "",
        }
    }

    #[test]
    fn gap_in_versions_is_rejected() {
        static GAP: [Migration; 2] = [m(1), m(3)];
        static FROM_ZERO: [Migration; 1] = [m(0)];
        static OK: [Migration; 2] = [m(1), m(2)];
        let err = MigrationSource::module("files", &GAP)
            .validate()
            .unwrap_err();
        assert!(
            matches!(
                err,
                MigrateError::VersionGap {
                    expected: 2,
                    found: 3,
                    ..
                }
            ),
            "{err}"
        );
        assert!(
            MigrationSource::module("files", &FROM_ZERO)
                .validate()
                .is_err()
        );
        MigrationSource::module("photo-tags", &OK)
            .validate()
            .unwrap();
    }
}

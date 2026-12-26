//! What became of the last backup. `stube backup` records it through
//! `core.record_backup_outcome`; the server only reads it.

use sqlx::{Executor, PgConnection, Row};
use time::OffsetDateTime;

/// The recorded state of this instance's backups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// When the last attempt ended.
    pub last_attempt_at: OffsetDateTime,
    /// When the last attempt that made a complete set ended.
    pub last_success_at: Option<OffsetDateTime>,
    /// `ok`, `full` or `failed`.
    pub last_outcome: String,
}

/// The status; `None` for an instance that never ran a backup. Needs instance scope.
///
/// # Errors
///
/// The database's error.
pub async fn status(conn: &mut PgConnection) -> Result<Option<Status>, sqlx::Error> {
    sqlx::query("SELECT last_attempt_at, last_success_at, last_outcome FROM core.backup_status")
        .fetch_optional(conn)
        .await?
        .map(|row| {
            Ok(Status {
                last_attempt_at: row.try_get(0)?,
                last_success_at: row.try_get(1)?,
                last_outcome: row.try_get(2)?,
            })
        })
        .transpose()
}

/// Readies a restored database: its row describes the past of another instance, so it
/// goes, and the grant that a restore without privileges loses comes back. Runs as the
/// restore's administrator, which row security does not bind. Does nothing before the migration that adds the table.
///
/// # Errors
///
/// The database's error.
pub async fn forget(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    conn.execute(
        "DO $$ BEGIN
           IF to_regprocedure('core.record_backup_outcome(text)') IS NULL THEN RETURN; END IF;
           DELETE FROM core.backup_status;
           REVOKE ALL ON FUNCTION core.record_backup_outcome(text) FROM PUBLIC;
           IF EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'stube_backup') THEN
             GRANT EXECUTE ON FUNCTION core.record_backup_outcome(text) TO stube_backup;
           END IF;
         END $$",
    )
    .await?;
    Ok(())
}

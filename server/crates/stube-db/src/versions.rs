//! Version numbers that clients send back as a precondition. A counter is raised with
//! `core.next_version(n)`, not `n + 1`, so that after a restore no number the old server
//! gave is given again.

use sqlx::PgConnection;

use crate::{Db, DbError};

/// The row of `core.module_instance_settings` that holds the floor; like
/// [`crate::restores::DOCUMENT`], no module can claim it.
const DOCUMENT: &str = "core/version_floor";

/// Records the time of a restore, in microseconds, as the floor: far above any number a
/// counter reached by counting, and above the floor of an earlier restore even when the
/// clock is behind.
///
/// # Errors
///
/// The database's error.
pub async fn record_floor(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO core.module_instance_settings AS s (module_id, value, updated_by) \
         VALUES ($1, to_jsonb((extract(epoch FROM clock_timestamp()) * 1000000)::bigint), \
             '00000000-0000-0000-0000-000000000000') \
         ON CONFLICT (module_id) DO UPDATE \
         SET value = to_jsonb(greatest((EXCLUDED.value)::text::bigint, \
                                       (s.value)::text::bigint + 4294967296)), \
             updated_at = now()",
    )
    .bind(DOCUMENT)
    .execute(conn)
    .await?;
    Ok(())
}

/// Raises the floor to the recorded one; never lowers it. A process runs this before it
/// serves or runs a job.
///
/// # Errors
///
/// The database's error.
pub async fn raise_floor(db: &Db) -> Result<(), DbError> {
    let mut tx = db.instance_tx().await?;
    sqlx::query(
        "SELECT setval('core.version_floor', (d.value)::text::bigint) \
         FROM core.module_instance_settings d, core.version_floor f \
         WHERE d.module_id = $1 AND (d.value)::text::bigint > f.last_value",
    )
    .bind(DOCUMENT)
    .execute(tx.conn())
    .await?;
    tx.commit().await
}

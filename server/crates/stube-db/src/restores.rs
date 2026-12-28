//! The restores an instance went through, so that a client can tell that what it sent
//! after a backup was taken may be gone.

use serde_json::Value;
use sqlx::PgConnection;

/// The row of `core.module_instance_settings` that holds the list. No module id contains
/// a `/`, so no settings schema can claim it.
pub const DOCUMENT: &str = "core/restores";

/// Appends a restore of the backup taken at `backup_taken_at` (RFC 3339), under a new
/// id. The row lives in the settings table because every backup's schema has it.
///
/// # Errors
///
/// The database's error.
pub async fn record(conn: &mut PgConnection, backup_taken_at: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO core.module_instance_settings AS s (module_id, value, updated_by) \
         VALUES ($1, jsonb_build_array(jsonb_build_object( \
             'id', gen_random_uuid(), 'backup_taken_at', $2::text)), \
             '00000000-0000-0000-0000-000000000000') \
         ON CONFLICT (module_id) DO UPDATE \
         SET value = s.value || EXCLUDED.value, updated_at = now()",
    )
    .bind(DOCUMENT)
    .bind(backup_taken_at)
    .execute(conn)
    .await?;
    Ok(())
}

/// The restores, oldest first; `None` for an instance that was never restored. Needs
/// instance scope.
///
/// # Errors
///
/// The database's error.
pub async fn list(conn: &mut PgConnection) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar("SELECT value FROM core.module_instance_settings WHERE module_id = $1")
        .bind(DOCUMENT)
        .fetch_optional(conn)
        .await
}

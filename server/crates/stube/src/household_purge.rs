//! Emptying a deleted household's rows (household-deletion design D3).

use stube_db::{Db, DbError};
use stube_sdk::HouseholdId;
use stube_sdk::db::sqlx;

/// Why starting or running a purge failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PurgeError {
    /// The database failed outside a table.
    #[error(transparent)]
    Db(#[from] DbError),
    /// The household does not exist or is not deleted.
    #[error("the household does not exist or is not deleted")]
    NotDeleted,
    /// The purge of its data has not started.
    #[error("the purge of the household has not started")]
    NotStarted,
    /// Deleting the table's rows failed.
    #[error("deleting rows of {table} failed: {reason}")]
    Table {
        /// The table.
        table: String,
        /// The cause, without any value of a row.
        reason: String,
    },
}

impl From<sqlx::Error> for PurgeError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

/// Marks `household` as being purged, so it can no longer be restored.
///
/// # Errors
///
/// [`PurgeError::NotDeleted`] unless the household exists and is deleted, or
/// [`PurgeError::Db`] when the database fails.
pub async fn start(db: &Db, household: HouseholdId) -> Result<(), PurgeError> {
    let mut tx = db.instance_tx().await?;
    let marked = sqlx::query(
        "UPDATE core.households SET purge_started_at = coalesce(purge_started_at, now()) \
         WHERE id = $1 AND deleted_at IS NOT NULL",
    )
    .bind(household)
    .execute(tx.conn())
    .await?;
    tx.commit().await?;
    if marked.rows_affected() == 0 {
        return Err(PurgeError::NotDeleted);
    }
    Ok(())
}

/// Deletes the row of `household` itself, after everything that refers to it.
///
/// # Errors
///
/// [`PurgeError::NotStarted`] before [`start`], or [`PurgeError::Table`] while rows
/// still refer to it.
pub async fn delete_household_row(db: &Db, household: HouseholdId) -> Result<(), PurgeError> {
    require_started(db, household).await?;
    let mut tx = db.instance_tx().await?;
    sqlx::query("DELETE FROM core.households WHERE id = $1 AND purge_started_at IS NOT NULL")
        .bind(household)
        .execute(tx.conn())
        .await
        .map_err(|error| failed("core.households", &error))?;
    tx.commit().await?;
    Ok(())
}

async fn require_started(db: &Db, household: HouseholdId) -> Result<(), PurgeError> {
    let mut tx = db.instance_tx().await?;
    let started: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.households \
           WHERE id = $1 AND deleted_at IS NOT NULL AND purge_started_at IS NOT NULL)",
    )
    .bind(household)
    .fetch_one(tx.conn())
    .await?;
    tx.commit().await?;
    if started {
        Ok(())
    } else {
        Err(PurgeError::NotStarted)
    }
}

fn failed(table: &str, error: &sqlx::Error) -> PurgeError {
    PurgeError::Table {
        table: table.to_owned(),
        reason: reason(error),
    }
}

/// The cause for the log. A database's message can quote a row, so only its code and
/// constraint are named.
fn reason(error: &sqlx::Error) -> String {
    match error.as_database_error() {
        Some(error) => format!(
            "SQLSTATE {} {}",
            error.code().unwrap_or_default(),
            error.constraint().unwrap_or_default()
        )
        .trim_end()
        .to_owned(),
        None => error.to_string(),
    }
}

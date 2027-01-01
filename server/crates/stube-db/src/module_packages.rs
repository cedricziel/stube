//! `core.module_packages`: the versions of modules that an instance administrator asked for,
//! with their files (module-installation design D1 and D2).

use serde_json::Value;
use sha2::{Digest as _, Sha256};
use stube_sdk::AccountId;
use uuid::Uuid;

use crate::{Db, DbError, InstanceTx};

/// Where a version is on its way to running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum State {
    /// Its files are downloaded.
    Fetching,
    /// Its component is compiled and asked for its actions.
    Checking,
    /// It cannot be installed.
    Failed,
    /// It waits for an approval.
    Ready,
    /// It runs from the next start on.
    Approved,
    /// It was approved before.
    Retired,
}

/// What somebody asked for.
#[derive(Debug, sqlx::FromRow)]
pub struct Asked {
    /// `owner/name`.
    pub repository: String,
    /// The exact version.
    pub version: String,
    /// Where it is.
    pub state: State,
}

/// A version that passed every check.
#[derive(Debug)]
pub struct Checked<'a> {
    /// GitHub's ID of the repository.
    pub repository_id: i64,
    /// The module's ID.
    pub module_id: &'a str,
    /// The module's name.
    pub module_name: &'a str,
    /// `module.toml`.
    pub manifest: &'a [u8],
    /// `module.wasm`.
    pub component: &'a [u8],
    /// [`digest`] of both.
    pub sha256: [u8; 32],
    /// What the module's actions do, for the review.
    pub actions: Value,
}

/// The SHA-256 that stands for both files of a version.
#[must_use]
pub fn digest(manifest: &[u8], component: &[u8]) -> [u8; 32] {
    Sha256::new()
        .chain_update(Sha256::digest(manifest))
        .chain_update(Sha256::digest(component))
        .finalize()
        .into()
}

/// Notes in `tx` that `account` asked for a version, which `job` fetches.
///
/// # Errors
///
/// The database failed.
pub async fn request(
    tx: &mut InstanceTx,
    id: Uuid,
    repository: &str,
    version: &str,
    job: Uuid,
    account: AccountId,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO core.module_packages (id, repository, version, job_id, requested_by) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(repository)
    .bind(version)
    .bind(job)
    .bind(account)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// What was asked for under `id`; `None` once it was discarded.
///
/// # Errors
///
/// [`DbError`] when the database fails.
pub async fn asked(db: &Db, id: Uuid) -> Result<Option<Asked>, DbError> {
    let mut tx = db.instance_tx().await?;
    let found =
        sqlx::query_as("SELECT repository, version, state FROM core.module_packages WHERE id = $1")
            .bind(id)
            .fetch_optional(tx.conn())
            .await?;
    tx.commit().await?;
    Ok(found)
}

/// Moves `id` from fetching to checking; `false` if it is not fetching any more.
///
/// # Errors
///
/// [`DbError`] when the database fails.
pub async fn checking(db: &Db, id: Uuid) -> Result<bool, DbError> {
    let mut tx = db.instance_tx().await?;
    let moved = sqlx::query(
        "UPDATE core.module_packages SET state = 'checking' WHERE id = $1 AND state = 'fetching'",
    )
    .bind(id)
    .execute(tx.conn())
    .await?;
    tx.commit().await?;
    Ok(moved.rows_affected() == 1)
}

/// Ends the way of `id` with the code `failure`; `false` if it was neither fetching nor
/// checking.
///
/// # Errors
///
/// [`DbError`] when the database fails.
pub async fn fail(db: &Db, id: Uuid, failure: &str, detail: Option<&str>) -> Result<bool, DbError> {
    let mut tx = db.instance_tx().await?;
    let moved = sqlx::query(
        "UPDATE core.module_packages \
         SET state = 'failed', failure = $2, failure_detail = $3 \
         WHERE id = $1 AND state IN ('fetching', 'checking')",
    )
    .bind(id)
    .bind(failure)
    .bind(detail)
    .execute(tx.conn())
    .await?;
    tx.commit().await?;
    Ok(moved.rows_affected() == 1)
}

/// Keeps the files of `id` after its check; `false` if it is not being checked any more.
///
/// # Errors
///
/// [`DbError`] when the database fails.
pub async fn ready(db: &Db, id: Uuid, checked: &Checked<'_>) -> Result<bool, DbError> {
    let mut tx = db.instance_tx().await?;
    let moved = sqlx::query(
        "UPDATE core.module_packages \
         SET state = 'ready', repository_id = $2, module_id = $3, module_name = $4, \
             manifest = $5, component = $6, sha256 = $7, actions = $8 \
         WHERE id = $1 AND state = 'checking'",
    )
    .bind(id)
    .bind(checked.repository_id)
    .bind(checked.module_id)
    .bind(checked.module_name)
    .bind(checked.manifest)
    .bind(checked.component)
    .bind(checked.sha256.as_slice())
    .bind(&checked.actions)
    .execute(tx.conn())
    .await?;
    tx.commit().await?;
    Ok(moved.rows_affected() == 1)
}

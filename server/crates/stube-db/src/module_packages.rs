//! `core.module_packages`: the versions of modules that an instance administrator asked for,
//! with their files (module-installation design D1 and D2).

use serde_json::Value;
use sha2::{Digest as _, Sha256};
use sqlx::types::time::OffsetDateTime;
use stube_sdk::AccountId;
use uuid::Uuid;

use crate::{Db, DbError, InstanceTx};

/// Where a version is on its way to running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type, serde::Serialize)]
#[serde(rename_all = "lowercase")]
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

/// One version, without its files.
#[derive(Debug, sqlx::FromRow)]
pub struct Entry {
    /// The version's `UUIDv7`, in the order of the requests.
    pub id: Uuid,
    /// `owner/name`.
    pub repository: String,
    /// The exact version.
    pub version: String,
    /// Where it is.
    pub state: State,
    /// Why it failed.
    pub failure: Option<String>,
    /// What does not fit.
    pub failure_detail: Option<String>,
    /// The module's ID.
    pub module_id: Option<String>,
    /// The module's name.
    pub module_name: Option<String>,
    /// [`digest`] in hexadecimal.
    pub sha256: Option<String>,
    /// What the module's actions do.
    pub actions: Option<Value>,
    /// When somebody asked for it.
    pub requested_at: OffsetDateTime,
    /// Its job ended although it is still fetching or checking.
    pub abandoned: bool,
}

/// The versions, newest first; only `id` if it is given. Needs the tables of the jobs.
///
/// # Errors
///
/// The database failed.
pub async fn list(tx: &mut InstanceTx, id: Option<Uuid>) -> Result<Vec<Entry>, sqlx::Error> {
    sqlx::query_as(
        "SELECT p.id, p.repository, p.version, p.state, p.failure, p.failure_detail, \
                p.module_id, p.module_name, encode(p.sha256, 'hex') AS sha256, p.actions, \
                p.requested_at, \
                p.state IN ('fetching', 'checking') \
                  AND coalesce(j.state::text NOT IN ('scheduled', 'pending', 'running'), true) \
                  AS abandoned \
         FROM core.module_packages p LEFT JOIN core.jobs j ON j.id = p.job_id \
         WHERE $1::uuid IS NULL OR p.id = $1 ORDER BY p.id DESC",
    )
    .bind(id)
    .fetch_all(tx.conn())
    .await
}

/// How many versions were never approved. Requests wait for each other until `tx` ends, so
/// that they cannot pass a limit together.
///
/// # Errors
///
/// The database failed.
pub async fn lock_and_count_waiting(tx: &mut InstanceTx) -> Result<i64, sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('core.module_packages'))")
        .execute(tx.conn())
        .await?;
    sqlx::query_scalar("SELECT count(*) FROM core.module_packages WHERE approved_at IS NULL")
        .fetch_one(tx.conn())
        .await
}

/// What became of a request to discard a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Discarded {
    /// The version and its files are gone.
    Done,
    /// There is no such version.
    Unknown,
    /// It was approved, so it stays.
    Approved,
}

/// Deletes `id` if it was never approved. A job that still fetches it finds nothing to fill.
///
/// # Errors
///
/// The database failed.
pub async fn discard(tx: &mut InstanceTx, id: Uuid) -> Result<Discarded, sqlx::Error> {
    let approved: Option<bool> = sqlx::query_scalar(
        "SELECT approved_at IS NOT NULL FROM core.module_packages WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await?;
    match approved {
        None => return Ok(Discarded::Unknown),
        Some(true) => return Ok(Discarded::Approved),
        Some(false) => {}
    }
    sqlx::query("DELETE FROM core.module_packages WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await?;
    Ok(Discarded::Done)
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

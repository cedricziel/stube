//! `core.module_packages`: the versions of modules that an instance administrator asked for,
//! with their files (module-installation design D1 and D2).

use std::str::FromStr as _;
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use sqlx::Connection as _;
use sqlx::postgres::{PgConnectOptions, PgConnection};
use sqlx::types::time::OffsetDateTime;
use stube_sdk::{AccountId, CORE_ID, InstanceAuditEntry};
use uuid::Uuid;

use crate::{Db, DbError, InstanceTx, instance_audit};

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
    /// A household chose whether it uses a module with this ID, and no version of it was ever
    /// approved: its records can be from a module of somebody else.
    pub used_before: bool,
    /// No version of its module was approved later. It stays when another one is approved.
    pub last_approved: bool,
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
                  AS abandoned, \
                EXISTS (SELECT 1 FROM core.household_modules h WHERE h.module_id = p.module_id) \
                  AND NOT EXISTS (SELECT 1 FROM core.module_packages a \
                    WHERE a.module_id = p.module_id AND a.approved_at IS NOT NULL) \
                  AS used_before, \
                p.approved_at IS NOT NULL AND NOT EXISTS (SELECT 1 FROM core.module_packages a \
                  WHERE a.module_id = p.module_id AND a.approved_at > p.approved_at) \
                  AS last_approved \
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

/// What became of an approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approval {
    /// The version runs from the next start on.
    Done,
    /// There is no such version.
    Unknown,
    /// It is neither ready nor retired, or its files are not the ones that were shown.
    Changed,
    /// Versions from another repository were approved for the module.
    OtherPublisher,
}

/// Whether a version of `module` from another repository than `repository` was ever approved.
///
/// # Errors
///
/// The database failed.
pub async fn other_publisher(
    tx: &mut InstanceTx,
    module: &str,
    repository: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.module_packages \
         WHERE module_id = $1 AND approved_at IS NOT NULL AND repository_id <> $2)",
    )
    .bind(module)
    .bind(repository)
    .fetch_one(tx.conn())
    .await
}

/// Lets nobody else approve or stop a version of `module` until `tx` ends.
async fn lock(tx: &mut InstanceTx, module: &str) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('core.module_packages:' || $1, 0))")
        .bind(module)
        .execute(tx.conn())
        .await?;
    Ok(())
}

async fn note(
    tx: &mut InstanceTx,
    action: &'static str,
    id: Uuid,
    details: &Value,
    account: AccountId,
) -> Result<(), sqlx::Error> {
    let entry = InstanceAuditEntry::new(action, id.to_string(), details)
        .map_err(|_| sqlx::Error::Encode("the audit entry is no JSON object".into()))?;
    instance_audit::record(tx.conn(), CORE_ID, account, &entry).await
}

/// Approves `id` for `account` if its [`digest`] is still `sha256`, in place of the version
/// that is approved now, and notes it in the audit log. Approvals of one module wait for each
/// other until `tx` ends; roll it back unless the answer is [`Approval::Done`]. Only the
/// version approved before it stays too, to go back.
///
/// The first approval of a module turns it off in every household: nobody knows who published
/// the code that it was turned on for.
///
/// # Errors
///
/// The database failed.
pub async fn approve(
    tx: &mut InstanceTx,
    id: Uuid,
    sha256: &str,
    account: AccountId,
) -> Result<Approval, sqlx::Error> {
    let module: Option<Option<String>> =
        sqlx::query_scalar("SELECT module_id FROM core.module_packages WHERE id = $1")
            .bind(id)
            .fetch_optional(tx.conn())
            .await?;
    let module = match module {
        None => return Ok(Approval::Unknown),
        Some(None) => return Ok(Approval::Changed),
        Some(Some(module)) => module,
    };
    lock(tx, &module).await?;
    let shown: Option<(i64, String, String)> = sqlx::query_as(
        "SELECT repository_id, repository, version FROM core.module_packages \
         WHERE id = $1 AND state IN ('ready', 'retired') AND encode(sha256, 'hex') = $2 \
         FOR UPDATE",
    )
    .bind(id)
    .bind(sha256)
    .fetch_optional(tx.conn())
    .await?;
    let Some((publisher, repository, version)) = shown else {
        return Ok(Approval::Changed);
    };
    if other_publisher(tx, &module, publisher).await? {
        return Ok(Approval::OtherPublisher);
    }
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.module_packages \
         WHERE module_id = $1 AND approved_at IS NOT NULL)",
    )
    .bind(&module)
    .fetch_one(tx.conn())
    .await?;
    let turned_off = if known {
        0
    } else {
        turn_off(tx, &module, account).await?
    };
    sqlx::query(
        "UPDATE core.module_packages SET state = 'retired' \
         WHERE module_id = $1 AND state = 'approved'",
    )
    .bind(&module)
    .execute(tx.conn())
    .await?;
    // Later than every approval before, also after the clock went back: the order decides
    // which versions stay.
    sqlx::query(
        "UPDATE core.module_packages \
         SET state = 'approved', approved_by = $2, approved_at = greatest(now(), \
             (SELECT max(approved_at) + interval '1 microsecond' \
              FROM core.module_packages WHERE module_id = $3)) \
         WHERE id = $1",
    )
    .bind(id)
    .bind(account)
    .bind(&module)
    .execute(tx.conn())
    .await?;
    sqlx::query(
        "DELETE FROM core.module_packages WHERE id IN ( \
           SELECT id FROM core.module_packages \
           WHERE module_id = $1 AND approved_at IS NOT NULL \
           ORDER BY approved_at DESC OFFSET 2)",
    )
    .bind(&module)
    .execute(tx.conn())
    .await?;
    let details = json!({
        "module": module,
        "repository": repository,
        "version": version,
        "sha256": sha256,
        "households_turned_off": turned_off,
    });
    note(tx, "module.approved", id, &details, account).await?;
    Ok(Approval::Done)
}

/// What became of a request to stop a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// It does not run from the next start on. Its files and the module's records stay.
    Done,
    /// There is no such version.
    Unknown,
    /// It is not the approved one.
    NotApproved,
}

/// Takes the approval of `id` back for `account` and notes it in the audit log.
///
/// # Errors
///
/// The database failed.
pub async fn stop(
    tx: &mut InstanceTx,
    id: Uuid,
    account: AccountId,
) -> Result<Stopped, sqlx::Error> {
    let found: Option<(Option<String>, String, String)> = sqlx::query_as(
        "SELECT module_id, repository, version FROM core.module_packages WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await?;
    let (module, repository, version) = match found {
        None => return Ok(Stopped::Unknown),
        Some((None, ..)) => return Ok(Stopped::NotApproved),
        Some((Some(module), repository, version)) => (module, repository, version),
    };
    lock(tx, &module).await?;
    let stopped = sqlx::query(
        "UPDATE core.module_packages SET state = 'retired' WHERE id = $1 AND state = 'approved'",
    )
    .bind(id)
    .execute(tx.conn())
    .await?;
    if stopped.rows_affected() == 0 {
        return Ok(Stopped::NotApproved);
    }
    let details = json!({ "module": module, "repository": repository, "version": version });
    note(tx, "module.stopped", id, &details, account).await?;
    Ok(Stopped::Done)
}

/// Turns `module` off in every household that has it on, and returns how many. Instance scope
/// only reads their choices, so `tx` acts in one household after the other.
async fn turn_off(
    tx: &mut InstanceTx,
    module: &str,
    account: AccountId,
) -> Result<usize, sqlx::Error> {
    const SCOPE: &str = "SELECT set_config('stube.household_id', $1, true), \
                                set_config('stube.scope', $2, true)";
    let households: Vec<Uuid> = sqlx::query_scalar(
        "SELECT household_id FROM core.household_modules \
         WHERE module_id = $1 AND enabled ORDER BY household_id",
    )
    .bind(module)
    .fetch_all(tx.conn())
    .await?;
    for household in &households {
        sqlx::query(SCOPE)
            .bind(household.to_string())
            .bind("")
            .execute(tx.conn())
            .await?;
        sqlx::query(
            "UPDATE core.household_modules \
             SET enabled = false, updated_at = now(), updated_by = $2 WHERE module_id = $1",
        )
        .bind(module)
        .bind(account)
        .execute(tx.conn())
        .await?;
    }
    sqlx::query(SCOPE)
        .bind("")
        .bind("instance")
        .execute(tx.conn())
        .await?;
    Ok(households.len())
}

/// An approved version with its files.
#[derive(Debug, sqlx::FromRow)]
pub struct Approved {
    /// The version.
    pub id: Uuid,
    /// The module's ID.
    pub module_id: String,
    /// `module.toml`.
    pub manifest: Vec<u8>,
    /// `module.wasm`.
    pub component: Vec<u8>,
    /// [`digest`] of both when they were checked.
    pub sha256: Vec<u8>,
}

/// What an administrator installed.
#[derive(Debug, Default)]
pub struct Installed {
    /// The IDs of the modules that ever had an approved version.
    pub known: Vec<String>,
    /// The versions that are approved now.
    pub approved: Vec<Approved>,
}

/// Reads what is installed over a connection of its own, for a process that has to know its
/// modules before it starts anything. Without `files`, only the IDs are read. Before the
/// first migration nothing is installed.
///
/// # Errors
///
/// [`DbError`] when `url` is not valid, or the database does not answer within `patience` or
/// fails.
pub async fn installed(url: &str, patience: Duration, files: bool) -> Result<Installed, DbError> {
    let options = PgConnectOptions::from_str(url)
        .map_err(|_| DbError::InvalidUrl)?
        .options([("statement_timeout", "30s")]);
    let connecting = PgConnection::connect_with(&options);
    let mut conn = tokio::time::timeout(patience, connecting)
        .await
        .map_err(|_| sqlx::Error::PoolTimedOut)??;
    let mut tx = conn.begin().await?;
    sqlx::query("SELECT set_config('stube.scope', 'instance', true)")
        .execute(&mut *tx)
        .await?;
    let migrated: bool =
        sqlx::query_scalar("SELECT to_regclass('core.module_packages') IS NOT NULL")
            .fetch_one(&mut *tx)
            .await?;
    if !migrated {
        return Ok(Installed::default());
    }
    let known = sqlx::query_scalar(
        "SELECT DISTINCT module_id FROM core.module_packages WHERE approved_at IS NOT NULL",
    )
    .fetch_all(&mut *tx)
    .await?;
    let approved = if files {
        sqlx::query_as(
            "SELECT id, module_id, manifest, component, sha256 FROM core.module_packages \
             WHERE state = 'approved' ORDER BY module_id",
        )
        .fetch_all(&mut *tx)
        .await?
    } else {
        Vec::new()
    };
    tx.commit().await?;
    conn.close().await?;
    Ok(Installed { known, approved })
}

/// Whether any version is approved.
///
/// # Errors
///
/// [`DbError`] when the database fails.
pub async fn any_approved(db: &Db) -> Result<bool, DbError> {
    let mut tx = db.instance_tx().await?;
    let any = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.module_packages WHERE state = 'approved')",
    )
    .fetch_one(tx.conn())
    .await?;
    tx.commit().await?;
    Ok(any)
}

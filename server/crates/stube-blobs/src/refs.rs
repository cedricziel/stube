//! References and their release (design decision 6), in the caller's transaction.
//!
//! Every grant is checked at a constant cost, so a failed attach reveals nothing about
//! who else holds the blob: `Claim` is one key lookup, `Via` one authorization check
//! plus one key lookup, `Receipt` an in-memory comparison. Any failure is `NotFound`.
//! A new reference charges the acting account, which must have room for it.

use sqlx::Acquire;
use stube_sdk::authz::{AuthzError, ObjectRef};
use stube_sdk::scope::{Actor, HouseholdTx, TxScope};
use stube_sdk::{
    AccountId, BlobError, BlobHash, GlobalId, Grant, Principal, PutReceipt, QuotaScope,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::handle::ModuleBlobs;
use crate::store::charge;
use crate::usage::{backend, within_quota};

/// Hints longer than this many characters are cut, as `core.blob_refs` allows no more.
const MAX_HINT: usize = 1024;

/// Attaches `hash` to `owner`, an object of `blobs`' module (see
/// [`stube_sdk::Blobs::reference`]).
pub(crate) async fn reference(
    blobs: &ModuleBlobs,
    tx: &mut HouseholdTx,
    p: &Principal,
    hash: &BlobHash,
    owner: &GlobalId,
    grant: Grant<'_>,
    hint: Option<&str>,
) -> Result<(), BlobError> {
    let household = tx.household();
    let account = p.account_id();
    let unreferenced = lock_blob(tx, hash).await?;
    // The grant is checked whatever the row said, so an unknown hash costs the same
    // queries as one another member holds.
    let granted = match grant {
        Grant::Receipt(receipt) => {
            receipt.module() == blobs.module()
                && receipt.household() == household
                && receipt.hash() == hash
        }
        Grant::Claim => match account {
            Some(account) => sqlx::query_scalar::<_, i32>(
                "SELECT 1 FROM core.blob_claims \
                 WHERE household_id = $1 AND hash = $2 AND account_id = $3 \
                   AND expires_at > now()",
            )
            .bind(household.uuid())
            .bind(hash.as_bytes().as_slice())
            .bind(account.uuid())
            .fetch_optional(tx.conn())
            .await
            .map_err(backend)?
            .is_some(),
            None => false,
        },
        Grant::Via(via) => {
            let object = ObjectRef::from(via);
            let view = match blobs.authz().check(tx, p, "view", &object).await {
                Ok(view) => view,
                // An undeclared type or permission fails closed, like a denial.
                Err(AuthzError::Undeclared { .. }) => false,
                Err(error) => return Err(BlobError::Backend(error.to_string())),
            };
            view && references(tx, hash, via).await?
        }
        _ => false,
    };
    let Some(unreferenced) = unreferenced.filter(|_| granted) else {
        return Err(BlobError::NotFound);
    };
    attach(blobs, tx, hash, owner, account, hint, unreferenced).await
}

/// [`reference`] for a job or event scope of the transaction's household (files design
/// D24): only a receipt from this handle's module and household attaches, and the
/// reference records no account, so the household pays.
pub(crate) async fn reference_scoped(
    blobs: &ModuleBlobs,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    hash: &BlobHash,
    owner: &GlobalId,
    receipt: &PutReceipt,
    hint: Option<&str>,
) -> Result<(), BlobError> {
    if scope.household() != tx.household()
        || !matches!(scope.actor(), Actor::Job(_) | Actor::Event(_))
    {
        return Err(BlobError::NotFound);
    }
    let household = tx.household();
    let unreferenced = lock_blob(tx, hash).await?;
    let granted = receipt.module() == blobs.module()
        && receipt.household() == household
        && receipt.hash() == hash;
    let Some(unreferenced) = unreferenced.filter(|_| granted) else {
        return Err(BlobError::NotFound);
    };
    attach(blobs, tx, hash, owner, None, hint, unreferenced).await
}

/// [`reference_scoped`] using a reference from another object as proof.
pub(crate) async fn reference_from_scoped(
    blobs: &ModuleBlobs,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    hash: &BlobHash,
    source: &GlobalId,
    owner: &GlobalId,
    hint: Option<&str>,
) -> Result<(), BlobError> {
    if scope.household() != tx.household()
        || !matches!(scope.actor(), Actor::Job(_) | Actor::Event(_))
    {
        return Err(BlobError::NotFound);
    }
    let Some(unreferenced) = lock_blob(tx, hash).await? else {
        return Err(BlobError::NotFound);
    };
    if !references(tx, hash, source).await? {
        return Err(BlobError::NotFound);
    }
    attach(blobs, tx, hash, owner, None, hint, unreferenced).await
}

/// Keeps what `source` holds at the actor's cost (see [`stube_sdk::Blobs::keep`]).
pub(crate) async fn keep(
    blobs: &ModuleBlobs,
    tx: &mut HouseholdTx,
    p: &Principal,
    hash: &BlobHash,
    source: &GlobalId,
    owner: &GlobalId,
) -> Result<stube_sdk::BlobMeta, BlobError> {
    let unreferenced = lock_blob(tx, hash).await?;
    let view = match blobs
        .authz()
        .check(tx, p, "view", &ObjectRef::from(source))
        .await
    {
        Ok(view) => view,
        Err(AuthzError::Undeclared { .. }) => false,
        Err(error) => return Err(BlobError::Backend(error.to_string())),
    };
    if p.household_id() != Some(tx.household()) || !view || !references(tx, hash, source).await? {
        return Err(BlobError::NotFound);
    }
    let unreferenced = unreferenced.ok_or(BlobError::NotFound)?;
    let payer = p.account_id();
    write_ref(blobs, tx, hash, owner, payer, false, None, unreferenced).await?;
    Ok(crate::store::BlobStore::metadata_in(tx, hash).await?.0)
}

/// Retention must not let an editor renew a claim from someone else's private copy.
pub(crate) async fn retain(
    blobs: &ModuleBlobs,
    tx: &mut HouseholdTx,
    p: &Principal,
    hash: &BlobHash,
    source: &GlobalId,
    owner: &GlobalId,
    account: AccountId,
) -> Result<stube_sdk::BlobMeta, BlobError> {
    let source_object = ObjectRef::from(source);
    let authz = blobs.authz();
    let denied = |error| match error {
        AuthzError::Undeclared { .. } => BlobError::NotFound,
        other => BlobError::Backend(other.to_string()),
    };
    let unreferenced = lock_blob(tx, hash).await?;
    if p.household_id() != Some(tx.household())
        || !authz
            .check(tx, p, "view", &source_object)
            .await
            .map_err(denied)?
    {
        return Err(BlobError::NotFound);
    }
    for permission in ["own", "view"] {
        if authz
            .check_batch_as(
                tx,
                account,
                permission,
                std::slice::from_ref(&source_object),
            )
            .await
            .map_err(denied)?
            != [true]
        {
            return Err(BlobError::NotFound);
        }
    }
    // Ordinary attach preserves an existing reference's payer. A private
    // target must be fresh so no prior account can retain claim rights.
    if !references(tx, hash, source).await? || references(tx, hash, owner).await? {
        return Err(BlobError::NotFound);
    }
    attach(
        blobs,
        tx,
        hash,
        owner,
        Some(account),
        None,
        unreferenced.ok_or(BlobError::NotFound)?,
    )
    .await?;
    Ok(crate::store::BlobStore::metadata_in(tx, hash).await?.0)
}

/// Locks the rows of `hashes` in hash order (see [`stube_sdk::Blobs::lock`]). `FOR UPDATE`,
/// as [`release`] takes: a weaker lock would have to grow there, and two transactions that
/// both hold it would wait for each other.
pub(crate) async fn lock(tx: &mut HouseholdTx, hashes: &[BlobHash]) -> Result<(), BlobError> {
    let hashes: Vec<&[u8]> = hashes.iter().map(|h| h.as_bytes().as_slice()).collect();
    sqlx::query(
        "SELECT FROM core.blobs WHERE household_id = $1 AND hash = ANY($2) \
         ORDER BY hash FOR UPDATE",
    )
    .bind(tx.household().uuid())
    .bind(hashes)
    .execute(tx.conn())
    .await
    .map_err(backend)?;
    Ok(())
}

/// Locks the blob row first, so neither GC nor a release can pull it away while the
/// grant is checked. `NO KEY UPDATE` rather than `SHARE`: two attaches that both
/// un-mark the row would otherwise deadlock upgrading their shared locks. `None` when
/// no `present` row exists.
async fn lock_blob(tx: &mut HouseholdTx, hash: &BlobHash) -> Result<Option<bool>, BlobError> {
    sqlx::query_scalar(
        "SELECT unreferenced_since IS NOT NULL FROM core.blobs \
         WHERE household_id = $1 AND hash = $2 AND state = 'present' FOR NO KEY UPDATE",
    )
    .bind(tx.household().uuid())
    .bind(hash.as_bytes().as_slice())
    .fetch_optional(tx.conn())
    .await
    .map_err(backend)
}

/// [`write_ref`] for the usual reference, which its account also holds.
async fn attach(
    blobs: &ModuleBlobs,
    tx: &mut HouseholdTx,
    hash: &BlobHash,
    owner: &GlobalId,
    account: Option<AccountId>,
    hint: Option<&str>,
    unreferenced: bool,
) -> Result<(), BlobError> {
    write_ref(blobs, tx, hash, owner, account, true, hint, unreferenced).await
}

/// Writes the reference, and the charge when an account pays for it. Without
/// `holds`, paying gives the account no claim on the bytes.
#[expect(clippy::too_many_arguments, reason = "the columns of one row")]
async fn write_ref(
    blobs: &ModuleBlobs,
    tx: &mut HouseholdTx,
    hash: &BlobHash,
    owner: &GlobalId,
    account: Option<AccountId>,
    holds: bool,
    hint: Option<&str>,
    unreferenced: bool,
) -> Result<(), BlobError> {
    let household = tx.household();

    // A savepoint, so an account over its quota leaves the caller's transaction as it was.
    let mut savepoint = tx.conn().begin().await.map_err(backend)?;
    // Repeating a reference updates only its hint: the account that made it keeps
    // paying until it is released. `updated_at` is the time of the write, not `now()`
    // (the transaction's start): a module purge releases the references up to its cutoff.
    let inserted: bool = sqlx::query_scalar(
        "INSERT INTO core.blob_refs \
         (household_id, hash, owner_module, owner_type, owner_id, account_id, hint, holds, \
          updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, clock_timestamp()) \
         ON CONFLICT (household_id, hash, owner_module, owner_type, owner_id) \
         DO UPDATE SET hint = excluded.hint, updated_at = clock_timestamp() \
         RETURNING xmax = 0",
    )
    .bind(household.uuid())
    .bind(hash.as_bytes().as_slice())
    .bind(owner.module())
    .bind(owner.type_name())
    .bind(owner.uuid())
    .bind(account.map(|a| a.uuid()))
    .bind(hint.map(clean_hint))
    .bind(holds)
    .fetch_one(&mut *savepoint)
    .await
    .map_err(backend)?;
    if let Some(account) = account.filter(|_| inserted) {
        let new = charge(&mut savepoint, household, account, hash).await?;
        if new && !within_quota(&mut savepoint, household, account, blobs.quotas()).await? {
            savepoint.rollback().await.map_err(backend)?;
            return Err(BlobError::InsufficientStorage {
                scope: QuotaScope::Account,
            });
        }
    }
    if unreferenced {
        sqlx::query(
            "UPDATE core.blobs SET unreferenced_since = NULL \
             WHERE household_id = $1 AND hash = $2",
        )
        .bind(household.uuid())
        .bind(hash.as_bytes().as_slice())
        .execute(&mut *savepoint)
        .await
        .map_err(backend)?;
    }
    savepoint.commit().await.map_err(backend)
}

/// `hint` as `core.blob_refs` can store it: NUL, which `text` refuses, becomes `_`, and
/// the hint is cut to [`MAX_HINT`] characters.
fn clean_hint(hint: &str) -> String {
    hint.chars()
        .take(MAX_HINT)
        .map(|c| if c == '\0' { '_' } else { c })
        .collect()
}

/// Whether `via` references `hash`: one primary-key lookup.
pub(crate) async fn references(
    tx: &mut HouseholdTx,
    hash: &BlobHash,
    via: &GlobalId,
) -> Result<bool, BlobError> {
    let household = tx.household();
    Ok(sqlx::query_scalar::<_, i32>(
        "SELECT 1 FROM core.blob_refs \
         WHERE household_id = $1 AND hash = $2 \
           AND owner_module = $3 AND owner_type = $4 AND owner_id = $5",
    )
    .bind(household.uuid())
    .bind(hash.as_bytes().as_slice())
    .bind(via.module())
    .bind(via.type_name())
    .bind(via.uuid())
    .fetch_optional(tx.conn())
    .await
    .map_err(backend)?
    .is_some())
}

/// Removes `owner`'s reference to `hash`, or all of its references (see
/// [`stube_sdk::Blobs::release`]).
pub(crate) async fn release(
    tx: &mut HouseholdTx,
    owner: &GlobalId,
    hash: Option<&BlobHash>,
) -> Result<u64, BlobError> {
    let household = tx.household().uuid();
    let only: Option<&[u8]> = hash.map(|h| h.as_bytes().as_slice());

    // Lock the blob rows first, in hash order, so concurrent releases of the same blobs
    // serialize without deadlocking; the second then sees the first's deletions.
    let hashes: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT b.hash FROM core.blobs b \
         WHERE b.household_id = $1 AND b.hash IN ( \
           SELECT r.hash FROM core.blob_refs r \
            WHERE r.household_id = $1 AND r.owner_module = $2 AND r.owner_type = $3 \
              AND r.owner_id = $4 AND ($5::bytea IS NULL OR r.hash = $5)) \
         ORDER BY b.hash FOR UPDATE OF b",
    )
    .bind(household)
    .bind(owner.module())
    .bind(owner.type_name())
    .bind(owner.uuid())
    .bind(only)
    .fetch_all(tx.conn())
    .await
    .map_err(backend)?;
    if hashes.is_empty() {
        return Ok(0);
    }

    let removed: Vec<(Vec<u8>, Option<Uuid>)> = sqlx::query_as(
        "DELETE FROM core.blob_refs \
         WHERE household_id = $1 AND owner_module = $2 AND owner_type = $3 \
           AND owner_id = $4 AND hash = ANY($5) \
         RETURNING hash, account_id",
    )
    .bind(household)
    .bind(owner.module())
    .bind(owner.type_name())
    .bind(owner.uuid())
    .bind(&hashes)
    .fetch_all(tx.conn())
    .await
    .map_err(backend)?;

    let released = removed.len() as u64;
    settle(tx, &hashes, removed).await?;
    Ok(released)
}

/// Releases `module`'s references last written at or before `before`, of up to `limit`
/// blobs, and returns how many blobs that was. Zero means none are left.
pub(crate) async fn release_module(
    tx: &mut HouseholdTx,
    module: &str,
    before: OffsetDateTime,
    limit: i64,
) -> Result<u64, BlobError> {
    let household = tx.household().uuid();
    // Blob rows first and in hash order, as `release` locks them.
    let hashes: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT b.hash FROM core.blobs b \
         WHERE b.household_id = $1 AND b.hash IN ( \
           SELECT DISTINCT r.hash FROM core.blob_refs r \
            WHERE r.household_id = $1 AND r.owner_module = $2 AND r.updated_at <= $3 \
            ORDER BY r.hash LIMIT $4) \
         ORDER BY b.hash FOR UPDATE OF b",
    )
    .bind(household)
    .bind(module)
    .bind(before)
    .bind(limit)
    .fetch_all(tx.conn())
    .await
    .map_err(backend)?;
    if hashes.is_empty() {
        return Ok(0);
    }
    let removed: Vec<(Vec<u8>, Option<Uuid>)> = sqlx::query_as(
        "DELETE FROM core.blob_refs \
         WHERE household_id = $1 AND owner_module = $2 AND updated_at <= $3 \
           AND hash = ANY($4) \
         RETURNING hash, account_id",
    )
    .bind(household)
    .bind(module)
    .bind(before)
    .bind(&hashes)
    .fetch_all(tx.conn())
    .await
    .map_err(backend)?;
    settle(tx, &hashes, removed).await?;
    Ok(hashes.len() as u64)
}

/// After the references `removed` from the locked blobs `hashes`: marks the blobs no
/// one references any more and ends the charges no reference or claim holds up.
async fn settle(
    tx: &mut HouseholdTx,
    hashes: &[Vec<u8>],
    removed: Vec<(Vec<u8>, Option<Uuid>)>,
) -> Result<(), BlobError> {
    let household = tx.household().uuid();
    // New statements, so they see every release committed while this one waited.
    sqlx::query(
        "UPDATE core.blobs b SET unreferenced_since = now() \
         WHERE b.household_id = $1 AND b.hash = ANY($2) AND b.unreferenced_since IS NULL \
           AND NOT EXISTS (SELECT 1 FROM core.blob_refs r \
                            WHERE r.household_id = $1 AND r.hash = b.hash)",
    )
    .bind(household)
    .bind(hashes)
    .execute(tx.conn())
    .await
    .map_err(backend)?;

    let (hashes, accounts) = removed
        .into_iter()
        .filter_map(|(hash, account)| account.map(|a| (hash, a)))
        .unzip();
    uncharge(tx, hashes, accounts).await
}

/// Deletes up to `limit` expired claims and ends the charges only they held up; how many
/// it deleted. The blob and claim rows it takes are the free ones: a blob that is being
/// referenced, released or committed right now is left for the next run.
pub(crate) async fn expire_claims(tx: &mut HouseholdTx, limit: usize) -> Result<u64, BlobError> {
    let household = tx.household().uuid();
    let expired: Vec<(Vec<u8>, Uuid)> = sqlx::query_as(
        "SELECT c.hash, c.account_id FROM core.blob_claims c \
           JOIN core.blobs b ON b.household_id = c.household_id AND b.hash = c.hash \
          WHERE c.household_id = $1 AND c.expires_at <= now() \
          ORDER BY c.expires_at LIMIT $2 FOR UPDATE OF b, c SKIP LOCKED",
    )
    .bind(household)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
    .map_err(backend)?;
    let count = expired.len() as u64;
    let (hashes, accounts): (Vec<Vec<u8>>, Vec<Uuid>) = expired.into_iter().unzip();
    sqlx::query(
        "DELETE FROM core.blob_claims c \
          USING unnest($2::bytea[], $3::uuid[]) AS x(hash, account_id) \
          WHERE c.household_id = $1 AND c.hash = x.hash AND c.account_id = x.account_id",
    )
    .bind(household)
    .bind(&hashes)
    .bind(&accounts)
    .execute(tx.conn())
    .await
    .map_err(backend)?;
    uncharge(tx, hashes, accounts).await?;
    Ok(count)
}

/// Ends the charge of each (blob, account) pair that no reference by the account and no
/// unexpired claim holds up. The caller has locked the blobs' rows, and runs this after
/// its deletions, in a new statement that sees every commit it waited for.
async fn uncharge(
    tx: &mut HouseholdTx,
    hashes: Vec<Vec<u8>>,
    accounts: Vec<Uuid>,
) -> Result<(), BlobError> {
    if hashes.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "WITH gone AS ( \
           DELETE FROM core.blob_charges c \
            USING unnest($2::bytea[], $3::uuid[]) AS x(hash, account_id) \
            WHERE c.household_id = $1 AND c.hash = x.hash AND c.account_id = x.account_id \
              AND NOT EXISTS (SELECT 1 FROM core.blob_refs r \
                               WHERE r.household_id = $1 AND r.hash = c.hash \
                                 AND r.account_id = c.account_id) \
              AND NOT EXISTS (SELECT 1 FROM core.blob_claims cl \
                               WHERE cl.household_id = $1 AND cl.hash = c.hash \
                                 AND cl.account_id = c.account_id AND cl.expires_at > now()) \
           RETURNING c.hash, c.account_id), \
         freed AS ( \
           SELECT g.account_id, sum(b.size)::bigint AS bytes FROM gone g \
             JOIN core.blobs b ON b.household_id = $1 AND b.hash = g.hash \
            GROUP BY g.account_id), \
         locked AS MATERIALIZED ( \
           SELECT account_id FROM core.storage_usage \
            WHERE household_id = $1 AND account_id IN (SELECT account_id FROM freed) \
            ORDER BY account_id FOR NO KEY UPDATE) \
         UPDATE core.storage_usage u SET used_bytes = greatest(u.used_bytes - f.bytes, 0) \
           FROM freed f JOIN locked l USING (account_id) \
          WHERE u.household_id = $1 AND u.account_id = f.account_id",
    )
    .bind(tx.household().uuid())
    .bind(hashes)
    .bind(accounts)
    .execute(tx.conn())
    .await
    .map_err(backend)?;

    Ok(())
}

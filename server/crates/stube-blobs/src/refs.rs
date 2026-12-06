//! References and their release (design decision 6), in the caller's transaction.
//!
//! Every grant is checked at a constant cost, so a failed attach reveals nothing about
//! who else holds the blob: `Claim` is one key lookup, `Via` one authorization check
//! plus one key lookup, `Receipt` an in-memory comparison. Any failure is `NotFound`.

use stube_sdk::authz::ObjectRef;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{BlobError, BlobHash, GlobalId, Grant, Principal};
use uuid::Uuid;

use crate::handle::ModuleBlobs;
use crate::store::charge;
use crate::usage::backend;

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
            // An undeclared type or permission fails closed, like a denial.
            let view = blobs
                .authz()
                .check(tx, p, "view", &ObjectRef::from(via))
                .await
                .unwrap_or(false);
            view && references(tx, hash, via).await?
        }
        _ => false,
    };
    // The blob's own row is read only after the grant, so an unknown hash costs the
    // same checks as one another member holds.
    let unreferenced: Option<bool> = sqlx::query_scalar(
        "SELECT unreferenced_since IS NOT NULL FROM core.blobs \
         WHERE household_id = $1 AND hash = $2 AND state = 'present' FOR SHARE",
    )
    .bind(household.uuid())
    .bind(hash.as_bytes().as_slice())
    .fetch_optional(tx.conn())
    .await
    .map_err(backend)?;
    let Some(unreferenced) = unreferenced.filter(|_| granted) else {
        return Err(BlobError::NotFound);
    };

    sqlx::query(
        "INSERT INTO core.blob_refs \
         (household_id, hash, owner_module, owner_type, owner_id, account_id, hint) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (household_id, hash, owner_module, owner_type, owner_id) \
         DO UPDATE SET hint = excluded.hint, account_id = excluded.account_id, \
                       updated_at = now()",
    )
    .bind(household.uuid())
    .bind(hash.as_bytes().as_slice())
    .bind(owner.module())
    .bind(owner.type_name())
    .bind(owner.uuid())
    .bind(account.map(|a| a.uuid()))
    .bind(hint)
    .execute(tx.conn())
    .await
    .map_err(backend)?;
    if let Some(account) = account {
        charge(tx.conn(), household, account, hash).await?;
    }
    if unreferenced {
        sqlx::query(
            "UPDATE core.blobs SET unreferenced_since = NULL \
             WHERE household_id = $1 AND hash = $2",
        )
        .bind(household.uuid())
        .bind(hash.as_bytes().as_slice())
        .execute(tx.conn())
        .await
        .map_err(backend)?;
    }
    Ok(())
}

/// Whether `via` references `hash`: one primary-key lookup.
async fn references(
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

    // New statements, so they see every release committed while this one waited.
    sqlx::query(
        "UPDATE core.blobs b SET unreferenced_since = now() \
         WHERE b.household_id = $1 AND b.hash = ANY($2) AND b.unreferenced_since IS NULL \
           AND NOT EXISTS (SELECT 1 FROM core.blob_refs r \
                            WHERE r.household_id = $1 AND r.hash = b.hash)",
    )
    .bind(household)
    .bind(&hashes)
    .execute(tx.conn())
    .await
    .map_err(backend)?;

    let released = removed.len() as u64;
    let (charged_hashes, accounts): (Vec<Vec<u8>>, Vec<Uuid>) = removed
        .into_iter()
        .filter_map(|(hash, account)| account.map(|a| (hash, a)))
        .unzip();
    if charged_hashes.is_empty() {
        return Ok(released);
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
            GROUP BY g.account_id) \
         UPDATE core.storage_usage u SET used_bytes = greatest(u.used_bytes - f.bytes, 0) \
           FROM freed f WHERE u.household_id = $1 AND u.account_id = f.account_id",
    )
    .bind(household)
    .bind(&charged_hashes)
    .bind(&accounts)
    .execute(tx.conn())
    .await
    .map_err(backend)?;

    Ok(released)
}

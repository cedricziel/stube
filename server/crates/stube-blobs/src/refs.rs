//! References and their release (design decision 6), in the caller's transaction.
//!
//! Every grant is checked at a constant cost, so a failed attach reveals nothing about
//! who else holds the blob: `Claim` is one key lookup, `Via` one authorization check
//! plus one key lookup, `Receipt` an in-memory comparison. Any failure is `NotFound`.

use stube_sdk::authz::{Authz, ObjectRef};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{BlobError, BlobHash, GlobalId, Grant, Principal};
use uuid::Uuid;

use crate::store::charge;
use crate::usage::backend;

/// Attaches `hash` to `owner` for module `module` (see [`stube_sdk::Blobs::reference`]).
#[expect(
    clippy::too_many_arguments,
    reason = "`Blobs::reference`'s arguments plus the handle's module and engine"
)]
pub(crate) async fn reference(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    module: &str,
    p: &Principal,
    hash: &BlobHash,
    owner: &GlobalId,
    grant: Grant<'_>,
    hint: Option<&str>,
) -> Result<(), BlobError> {
    if owner.module() != module {
        return Err(BlobError::ForeignOwner);
    }
    let household = tx.household();
    if let Grant::Receipt(receipt) = grant
        && (receipt.module() != module
            || receipt.household() != household
            || receipt.hash() != hash)
    {
        return Err(BlobError::NotFound);
    }
    let granted = match grant {
        Grant::Receipt(_) => true,
        Grant::Claim => match p.account_id() {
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
            let view = authz
                .check(tx, p, "view", &ObjectRef::from(via))
                .await
                .unwrap_or(false);
            view && references(tx, hash, via).await?
        }
        _ => false,
    };
    // The blob's own row is read only after the grant, so an unknown hash costs the
    // same checks as one another member holds.
    let present: Option<String> = sqlx::query_scalar(
        "SELECT state FROM core.blobs WHERE household_id = $1 AND hash = $2 FOR SHARE",
    )
    .bind(household.uuid())
    .bind(hash.as_bytes().as_slice())
    .fetch_optional(tx.conn())
    .await
    .map_err(backend)?;
    if !granted || present.as_deref() != Some("present") {
        return Err(BlobError::NotFound);
    }

    let account = p.account_id().map(|a| a.uuid());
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
    .bind(account)
    .bind(hint)
    .execute(tx.conn())
    .await
    .map_err(backend)?;
    if let Some(account) = p.account_id() {
        charge(tx.conn(), household, account, hash).await?;
    }
    sqlx::query(
        "UPDATE core.blobs SET unreferenced_since = NULL \
         WHERE household_id = $1 AND hash = $2 AND unreferenced_since IS NOT NULL",
    )
    .bind(household.uuid())
    .bind(hash.as_bytes().as_slice())
    .execute(tx.conn())
    .await
    .map_err(backend)?;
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
    module: &str,
    owner: &GlobalId,
    hash: Option<&BlobHash>,
) -> Result<u64, BlobError> {
    if owner.module() != module {
        return Err(BlobError::ForeignOwner);
    }
    let household = tx.household().uuid();
    let only: Option<&[u8]> = hash.map(|h| h.as_bytes().as_slice());
    let owner_key = (owner.module(), owner.type_name(), owner.uuid());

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
    .bind(owner_key.0)
    .bind(owner_key.1)
    .bind(owner_key.2)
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
    .bind(owner_key.0)
    .bind(owner_key.1)
    .bind(owner_key.2)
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

    let (charged_hashes, accounts): (Vec<Vec<u8>>, Vec<Uuid>) = removed
        .iter()
        .filter_map(|(hash, account)| account.map(|a| (hash.clone(), a)))
        .unzip();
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

    Ok(removed.len() as u64)
}

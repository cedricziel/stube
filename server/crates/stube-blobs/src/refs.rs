//! References (design decision 6), in the caller's transaction.
//!
//! Every grant is checked at a constant cost, so a failed attach reveals nothing about
//! who else holds the blob: `Claim` is one key lookup, `Via` one authorization check
//! plus one key lookup, `Receipt` an in-memory comparison. Any failure is `NotFound`.

use stube_sdk::authz::{Authz, ObjectRef};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{BlobError, BlobHash, GlobalId, Grant, Principal};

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

//! One displaced save per managed Home file. The file and its history use
//! different blob owners so sharing a file never shares an earlier save.

use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::{
    AccountId, BlobHash, GlobalId, HouseholdTx, ModuleCtx, Principal, Problem, TxScope,
};
use uuid::Uuid;

pub(crate) fn object(id: Uuid) -> Result<GlobalId, Problem> {
    GlobalId::from_parts("files", "history", id).map_err(|error| Problem::internal(&error))
}

pub(crate) async fn discard(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    id: Uuid,
) -> Result<(), Problem> {
    let deleted = sqlx::query("DELETE FROM m_files.previous_versions WHERE file_id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    if deleted.rows_affected() != 0 {
        ctx.blobs()
            .map_err(|error| Problem::internal(&error))?
            .release(tx, &object(id)?, None)
            .await?;
    }
    Ok(())
}

pub(crate) async fn member(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    account: Uuid,
) -> Result<bool, Problem> {
    let account = AccountId::from_uuid(account).map_err(|error| Problem::internal(&error))?;
    let household = ObjectRef::new("core/household", tx.household().uuid());
    Ok(ctx
        .authz()?
        .check_batch_as(tx, account, "view", &[household])
        .await?
        == [true])
}

/// The caller holds the file lock and has attached its replacement. The
/// current reference must still exist for the store to check the grant.
pub(crate) async fn retain(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    file: &GlobalId,
    hash: &BlobHash,
) -> Result<(), Problem> {
    let id = file.uuid();
    let account: Option<Uuid> = sqlx::query_scalar(
        "SELECT s.account_id FROM m_files.nodes n JOIN m_files.spaces s
           ON s.id = n.space_id AND s.household_id = n.household_id
         WHERE n.id = $1 AND s.kind = 'home' AND s.account_id IS NOT NULL FOR SHARE OF s",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some(account) = account else {
        return Ok(());
    };
    discard(ctx, tx, id).await?;
    if !member(ctx, tx, account).await? {
        return Ok(());
    }
    let beneficiary = AccountId::from_uuid(account).map_err(|error| Problem::internal(&error))?;
    let meta = ctx
        .blobs()
        .map_err(|error| Problem::internal(&error))?
        .retain(tx, principal, hash, file, &object(id)?, beneficiary)
        .await?;
    // A REST save can be displaced before its metadata settlement commits.
    let name: String = sqlx::query_scalar("SELECT name FROM m_files.nodes WHERE id=$1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    sqlx::query(
        "INSERT INTO m_files.previous_versions
         (household_id,file_id,account_id,content_version,size,media_type,blob_hash)
         SELECT household_id,id,$2,content_version,$3,coalesce(media_type,pending_media_type,$4),blob_hash
         FROM m_files.nodes WHERE id = $1",
    )
    .bind(id)
    .bind(account)
    .bind(i64::try_from(meta.size).map_err(|error| Problem::internal(&error))?)
    .bind(crate::uploads::media_type(
        meta.media_type.as_deref(),
        &name,
    ))
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// A member can leave while still owning history on disk. Check membership
/// again in each batch, and serialize cleanup with replacements on the node.
pub(crate) async fn expire(ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    let accounts: Vec<Uuid> =
        sqlx::query_scalar("SELECT DISTINCT account_id FROM m_files.previous_versions")
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    for account in accounts {
        loop {
            let mut tx = ctx.begin(scope).await?;
            if member(ctx, &mut tx, account).await? {
                break;
            }
            let ids: Vec<Uuid> = sqlx::query_scalar(
                "SELECT n.id FROM m_files.nodes n JOIN m_files.previous_versions v
                 ON v.file_id = n.id AND v.household_id = n.household_id
                 WHERE v.account_id = $1 ORDER BY n.id LIMIT 500 FOR UPDATE OF n, v",
            )
            .bind(account)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
            for &id in &ids {
                discard(ctx, &mut tx, id).await?;
            }
            tx.commit().await?;
            if ids.len() < 500 {
                break;
            }
        }
    }
    Ok(())
}

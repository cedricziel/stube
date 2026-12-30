//! Earlier saves of managed files. A Markdown note keeps every displaced save;
//! any other file in a Home keeps one. A file and its history use different blob
//! owners, so sharing a file never shares an earlier save.

use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::{
    AccountId, BlobHash, GlobalId, HouseholdTx, ModuleCtx, Principal, Problem, TxScope,
};
use uuid::Uuid;

/// SQL over `m_files.nodes n`: the file is named as a Markdown note.
macro_rules! markdown {
    () => {
        "n.name ~* '\\.(md|markdown)$'"
    };
}
pub(crate) use markdown;

/// SQL over `m_files.nodes n`: every save made where the file is now is kept,
/// because it is a Markdown note or has versions saved in that space.
macro_rules! keeps_all {
    () => {
        concat!(
            "(",
            markdown!(),
            " OR EXISTS (SELECT 1 FROM m_files.note_versions k WHERE k.household_id = n.household_id \
              AND k.file_id = n.id AND k.space_id = n.space_id))"
        )
    };
}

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

async fn keeps_all(tx: &mut HouseholdTx, id: Uuid) -> Result<bool, Problem> {
    sqlx::query_scalar(concat!(
        "SELECT ",
        keeps_all!(),
        " FROM m_files.nodes n WHERE n.id = $1"
    ))
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// For a file about to move to another space: the single save of an ordinary
/// file stays behind, and a note takes everything with it.
pub(crate) async fn leave_space(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<(), Problem> {
    let note: bool = sqlx::query_scalar(concat!(
        "SELECT ",
        markdown!(),
        " OR EXISTS (SELECT 1 FROM m_files.note_versions k WHERE k.household_id = n.household_id \
          AND k.file_id = n.id) FROM m_files.nodes n WHERE n.id = $1"
    ))
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    // The move changes permissions, and those are locked before contents.
    lock_permissions(ctx, tx, principal).await?;
    if note {
        adopt(ctx, tx, principal, id).await
    } else {
        discard(ctx, tx, id).await
    }
}

/// Files a note's one save from before the update among its versions, under a
/// reference of its own: the slot's is released whenever the slot is written again.
async fn adopt(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<(), Problem> {
    let slot: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT blob_hash FROM m_files.previous_versions WHERE file_id = $1")
            .bind(id)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    let Some(hash) = slot.as_deref().and_then(crate::uploads::blake3_of) else {
        return Ok(());
    };
    let source = object(id)?;
    let version = Uuid::now_v7();
    // The blob store requires a view grant on the source, for this copy only.
    let key = TupleKey::new(
        ObjectRef::from(&source),
        "parent",
        SubjectRef::new("files/file", id),
    );
    let authz = ctx.authz()?;
    authz
        .write(tx, principal, &[TupleWrite::permanent(key.clone())], &[])
        .await?;
    ctx.blobs()
        .map_err(|error| Problem::internal(&error))?
        .keep(tx, principal, &hash, &source, &object(version)?)
        .await?;
    authz.write(tx, principal, &[], &[key]).await?;
    sqlx::query(
        "INSERT INTO m_files.note_versions
           (household_id,id,file_id,space_id,owner_account,content_version,replaced_at,size,media_type,blob_hash,written_by)
         SELECT p.household_id,$2,p.file_id,n.space_id,p.account_id,p.content_version,p.replaced_at,
           p.size,p.media_type,p.blob_hash,p.written_by
         FROM m_files.previous_versions p JOIN m_files.nodes n
           ON n.id = p.file_id AND n.household_id = p.household_id
         WHERE p.file_id = $1",
    )
    .bind(id)
    .bind(version)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    discard(ctx, tx, id).await
}

/// Locks, once and in one order, what a save of `files` attaches and releases: the `new`
/// contents, the current ones, and the single earlier save that [`retain`] replaces.
pub(crate) async fn lock_for_save(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    files: &[Uuid],
    new: impl IntoIterator<Item = BlobHash>,
) -> Result<(), Problem> {
    let held = sqlx::query_scalar(
        "SELECT blob_hash FROM m_files.nodes WHERE id = ANY($1) AND blob_hash IS NOT NULL \
         UNION SELECT blob_hash FROM m_files.previous_versions WHERE file_id = ANY($1)",
    )
    .bind(files)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    lock(ctx, tx, held, new).await
}

/// Locks, once and in one order, the contents of `files` and of all their earlier saves,
/// before they are deleted for good.
pub(crate) async fn lock_for_purge(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    files: &[Uuid],
) -> Result<(), Problem> {
    let held = sqlx::query_scalar(
        "SELECT blob_hash FROM m_files.nodes WHERE id = ANY($1) AND blob_hash IS NOT NULL \
         UNION SELECT blob_hash FROM m_files.previous_versions WHERE file_id = ANY($1) \
         UNION SELECT blob_hash FROM m_files.note_versions WHERE file_id = ANY($1)",
    )
    .bind(files)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    lock(ctx, tx, held, None).await
}

/// Locks, once and in one order, the permissions and contents that [`follow_rename`] changes
/// when `incoming` replaces `replaced`, and `arriving`, read from a disk for the copy.
pub(crate) async fn lock_for_handover(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    replaced: Uuid,
    incoming: Uuid,
    arriving: Option<BlobHash>,
) -> Result<(), Problem> {
    lock_permissions(ctx, tx, principal).await?;
    let held = sqlx::query_scalar(
        "SELECT blob_hash FROM m_files.nodes WHERE id IN ($1, $2) AND blob_hash IS NOT NULL \
         UNION SELECT blob_hash FROM m_files.previous_versions WHERE file_id IN ($1, $2) \
         UNION SELECT blob_hash FROM m_files.note_versions WHERE file_id = $2 AND size = 0",
    )
    .bind(replaced)
    .bind(incoming)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    lock(ctx, tx, held, arriving).await
}

/// Holds the household's permissions through the commit: even an empty change locks them.
async fn lock_permissions(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
) -> Result<(), Problem> {
    ctx.authz()?.write(tx, principal, &[], &[]).await?;
    Ok(())
}

async fn lock(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    held: Vec<Vec<u8>>,
    new: impl IntoIterator<Item = BlobHash>,
) -> Result<(), Problem> {
    let held = held
        .iter()
        .filter_map(|hash| crate::uploads::blake3_of(hash));
    let contents: Vec<BlobHash> = held.chain(new).collect();
    let blobs = ctx.blobs().map_err(|error| Problem::internal(&error))?;
    Ok(blobs.lock(tx, &contents).await?)
}

/// Releases every earlier save of a file that is being deleted for good.
pub(crate) async fn purge(ctx: &ModuleCtx, tx: &mut HouseholdTx, id: Uuid) -> Result<(), Problem> {
    discard(ctx, tx, id).await?;
    let versions: Vec<Uuid> =
        sqlx::query_scalar("DELETE FROM m_files.note_versions WHERE file_id = $1 RETURNING id")
            .bind(id)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    let blobs = ctx.blobs().map_err(|error| Problem::internal(&error))?;
    for version in versions {
        blobs.release(tx, &object(version)?, None).await?;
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

/// The owner of the Home the file is in.
async fn home_account(tx: &mut HouseholdTx, id: Uuid) -> Result<Option<Uuid>, Problem> {
    sqlx::query_scalar(
        "SELECT s.account_id FROM m_files.nodes n JOIN m_files.spaces s
           ON s.id = n.space_id AND s.household_id = n.household_id
         WHERE n.id = $1 AND s.kind = 'home' AND s.account_id IS NOT NULL FOR SHARE OF s",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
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
    let account = home_account(tx, id).await?;
    if keeps_all(tx, id).await? {
        return append(ctx, tx, principal, file, hash, account).await;
    }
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
    let media_type = kept_media_type(tx, id, meta.media_type.as_deref()).await?;
    sqlx::query(
        "INSERT INTO m_files.previous_versions
         (household_id,file_id,account_id,content_version,size,media_type,blob_hash,written_by)
         SELECT household_id,id,$2,content_version,$3,coalesce(media_type,pending_media_type,$4),blob_hash,written_by
         FROM m_files.nodes WHERE id = $1",
    )
    .bind(id)
    .bind(account)
    .bind(i64::try_from(meta.size).map_err(|error| Problem::internal(&error))?)
    .bind(media_type)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// Adds the displaced save to a note's versions, at the cost of whoever
/// displaces it. One displaced from a Home is private to its owner.
async fn append(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    file: &GlobalId,
    hash: &BlobHash,
    home: Option<Uuid>,
) -> Result<(), Problem> {
    let version = Uuid::now_v7();
    let blobs = ctx.blobs().map_err(|error| Problem::internal(&error))?;
    let meta = blobs
        .keep(tx, principal, hash, file, &object(version)?)
        .await?;
    let media_type = kept_media_type(tx, file.uuid(), meta.media_type.as_deref()).await?;
    sqlx::query(
        "INSERT INTO m_files.note_versions
         (household_id,id,file_id,space_id,owner_account,content_version,saved_at,saved_by,size,media_type,blob_hash,written_by)
         SELECT household_id,$2,id,space_id,$3,content_version,coalesce(content_modified_at,modified_at),
           content_modified_by,$4,coalesce(media_type,pending_media_type,$5),blob_hash,written_by
         FROM m_files.nodes WHERE id = $1",
    )
    .bind(file.uuid())
    .bind(version)
    .bind(home)
    .bind(i64::try_from(meta.size).map_err(|error| Problem::internal(&error))?)
    .bind(media_type)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// The type to record for a save. A REST save can be displaced before its
/// metadata settlement commits, so fall back to the upload's type and the name.
async fn kept_media_type(
    tx: &mut HouseholdTx,
    id: Uuid,
    uploaded: Option<&str>,
) -> Result<String, Problem> {
    let name: String = sqlx::query_scalar("SELECT name FROM m_files.nodes WHERE id=$1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(crate::uploads::media_type(uploaded, &name))
}

/// Some editors save by moving or copying a new file over the note. The note
/// about to be replaced then hands its saves, and its last contents, to the
/// incoming file, whose own earlier saves are numbered after them. They stay
/// where they are when somebody may edit the incoming file who may not edit the
/// note.
pub(crate) async fn follow_rename(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    replaced: Uuid,
    incoming: Uuid,
) -> Result<(), Problem> {
    let current: Option<(Vec<u8>, bool)> = sqlx::query_as(concat!(
        "SELECT n.blob_hash, i.blob_hash IS NOT DISTINCT FROM n.blob_hash
         FROM m_files.nodes n, m_files.nodes i
         WHERE n.id = $1 AND i.id = $2 AND i.id <> n.id
           AND n.kind = 'file' AND n.origin = 'managed' AND i.kind = 'file' AND i.origin = 'managed'
           AND ",
        keeps_all!(),
        " FOR UPDATE OF n, i"
    ))
    .bind(replaced)
    .bind(incoming)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some((current, identical)) = current else {
        return Ok(());
    };
    let Some(hash) = crate::uploads::blake3_of(&current) else {
        return Ok(());
    };
    let note = ObjectRef::new("files/file", replaced);
    let authz = ctx.authz()?;
    // With the permissions held, no grant lands between this comparison and the handover.
    lock_for_handover(ctx, tx, principal, replaced, incoming, None).await?;
    let editors = authz.list_subjects(tx, &note, "edit").await?;
    let arriving = authz
        .list_subjects(tx, &ObjectRef::new("files/file", incoming), "edit")
        .await?;
    if !arriving.iter().all(|subject| editors.contains(subject)) {
        return Ok(());
    }
    if !identical {
        let file =
            GlobalId::from_parts("files", "file", replaced).map_err(|e| Problem::internal(&e))?;
        let home = home_account(tx, replaced).await?;
        append(ctx, tx, principal, &file, &hash, home).await?;
    }
    adopt(ctx, tx, principal, replaced).await?;
    adopt(ctx, tx, principal, incoming).await?;
    take_over(ctx, tx, replaced, incoming).await
}

/// Gives `incoming` the versions of `replaced`, keeping every number unique.
async fn take_over(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    replaced: Uuid,
    incoming: Uuid,
) -> Result<(), Problem> {
    // A client that creates a file empty before writing it saved nothing.
    let placeholders: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM m_files.note_versions WHERE file_id = $1 AND size = 0 RETURNING id",
    )
    .bind(incoming)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let blobs = ctx.blobs().map_err(|error| Problem::internal(&error))?;
    for version in placeholders {
        blobs.release(tx, &object(version)?, None).await?;
    }
    // Past every number either file has used.
    let used: i64 =
        sqlx::query_scalar("SELECT max(content_version) FROM m_files.nodes WHERE id IN ($1, $2)")
            .bind(replaced)
            .bind(incoming)
            .fetch_one(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    let own = sqlx::query(
        "UPDATE m_files.note_versions v SET content_version = $2 + r.n
         FROM (SELECT id, row_number() OVER (ORDER BY content_version) AS n
               FROM m_files.note_versions WHERE file_id = $1) r
         WHERE v.id = r.id",
    )
    .bind(incoming)
    .bind(used)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let own = i64::try_from(own.rows_affected()).map_err(|error| Problem::internal(&error))?;
    sqlx::query("UPDATE m_files.note_versions SET file_id = $2 WHERE file_id = $1")
        .bind(replaced)
        .bind(incoming)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    // The incoming file's next save must be numbered after all of them.
    sqlx::query("UPDATE m_files.nodes SET content_version = core.next_version($2) WHERE id = $1")
        .bind(incoming)
        .bind(used + own)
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
            // A note keeps its saves: they stay private to the owner.
            let ids: Vec<Uuid> = sqlx::query_scalar(concat!(
                "SELECT n.id FROM m_files.nodes n JOIN m_files.previous_versions v \
                 ON v.file_id = n.id AND v.household_id = n.household_id \
                 WHERE v.account_id = $1 AND NOT ",
                keeps_all!(),
                " ORDER BY n.id LIMIT 500 FOR UPDATE OF n, v"
            ))
            .bind(account)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
            let held = sqlx::query_scalar(
                "SELECT blob_hash FROM m_files.previous_versions WHERE file_id = ANY($1)",
            )
            .bind(&ids)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
            lock(ctx, &mut tx, held, None).await?;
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

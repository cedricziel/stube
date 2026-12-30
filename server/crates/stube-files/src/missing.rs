//! Files and folders of a mount that a scan no longer finds on the disk (files design D14).
//!
//! They leave `m_files.nodes`, so that nobody sees them anywhere, and wait in
//! `m_files.missing_nodes` for [`DAYS`]. Other modules hear `trashed`, and `restored` when the
//! item is back at its path, so they keep what a person made of it. It is no trash: nobody can
//! list, restore or delete it, only the disk decides.

use std::collections::BTreeMap;

use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::time::{Duration, OffsetDateTime};
use stube_sdk::{ModuleCtx, Problem};
use uuid::Uuid;

use crate::events::{self, NodeData, Verb};
use crate::purge::PURGE_BATCH;
use crate::tree::Kind;

/// How many days a missing item waits.
pub const DAYS: i64 = 30;

/// One missing item, as the last scan that saw it recorded it.
#[derive(Debug, sqlx::FromRow)]
pub(crate) struct Missing {
    pub(crate) id: Uuid,
    pub(crate) parent_id: Uuid,
    pub(crate) ext_dev: i64,
    pub(crate) ext_ino: i64,
    pub(crate) ext_mtime_ns: i64,
    pub(crate) size: i64,
    pub(crate) content_version: i64,
    kind: String,
    ext_path: String,
}

/// The missing items of a mount by path and kind, the last one to go missing for each.
pub(crate) type ByPath = BTreeMap<(String, &'static str), Missing>;

/// Takes the node `id` out of the tree and keeps it as missing; its new version.
pub(crate) async fn hide(tx: &mut HouseholdTx, id: Uuid) -> Result<i64, Problem> {
    sqlx::query_scalar(
        "WITH gone AS (DELETE FROM m_files.nodes \
           WHERE household_id = core.current_household() AND id = $1 RETURNING *) \
         INSERT INTO m_files.missing_nodes (household_id, id, mount_id, kind, parent_id, \
           ext_path, ext_dev, ext_ino, ext_mtime_ns, size, media_type, version, \
           content_version, created_at) \
         SELECT household_id, id, mount_id, kind, parent_id, ext_path, ext_dev, ext_ino, \
           ext_mtime_ns, size, media_type, core.next_version(version), content_version, \
           created_at FROM gone \
         RETURNING version",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// Puts the missing item `id` back into the tree as it was, below `parent`; its new version.
pub(crate) async fn restore(
    tx: &mut HouseholdTx,
    id: Uuid,
    space: Uuid,
    parent: Uuid,
    name: &str,
) -> Result<i64, Problem> {
    sqlx::query_scalar(
        "WITH back AS (DELETE FROM m_files.missing_nodes \
           WHERE household_id = core.current_household() AND id = $1 RETURNING *) \
         INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
           name_key, origin, mount_id, ext_path, ext_dev, ext_ino, ext_mtime_ns, size, \
           media_type, version, content_version, created_at) \
         SELECT household_id, id, kind, $2, $3, $4, $5, 'external', mount_id, ext_path, \
           ext_dev, ext_ino, ext_mtime_ns, size, media_type, core.next_version(version), \
           content_version, created_at FROM back \
         RETURNING version",
    )
    .bind(id)
    .bind(space)
    .bind(parent)
    .bind(name)
    .bind(crate::names::name_key(name))
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// The missing items of `mount` at `start` and below it. Nothing removes them while a scan
/// runs: [`expire`] passes over a mount that is scanned.
pub(crate) async fn by_path(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    start: &str,
) -> Result<ByPath, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let rows: Vec<Missing> = sqlx::query_as(
        "SELECT DISTINCT ON (ext_path, kind) ext_path, kind, id, parent_id, size, \
           content_version, coalesce(ext_dev, 0) AS ext_dev, coalesce(ext_ino, 0) AS ext_ino, \
           coalesce(ext_mtime_ns, 0) AS ext_mtime_ns \
         FROM m_files.missing_nodes \
         WHERE household_id = core.current_household() AND mount_id = $1 \
           AND ($2 = '' OR ext_path = $2 OR left(ext_path, length($2) + 1) = $2 || '/') \
         ORDER BY ext_path, kind, missing_since DESC, id DESC",
    )
    .bind(mount)
    .bind(start)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    rows.into_iter()
        .map(|row| {
            let kind = Kind::parse(&row.kind)?;
            Ok(((row.ext_path.clone(), kind.segment()), row))
        })
        .collect()
}

/// Which of `ids` are missing.
pub(crate) async fn among(tx: &mut HouseholdTx, ids: &[Uuid]) -> Result<Vec<Uuid>, Problem> {
    sqlx::query_scalar(
        "SELECT id FROM m_files.missing_nodes \
         WHERE household_id = core.current_household() AND id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// Deletes for good what went missing before `before`.
///
/// # Errors
///
/// The failures of the transaction, authorization, the events service and the database.
pub async fn expire(
    ctx: &ModuleCtx,
    scope: &TxScope,
    before: OffsetDateTime,
) -> Result<u64, Problem> {
    let mut deleted = 0;
    loop {
        let mut tx = ctx.begin(scope).await?;
        // The lock keeps a scan from starting, and with it from finding one of them again.
        let mount: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM m_files.mounts m \
             WHERE household_id = core.current_household() AND state <> 'scanning' \
               AND EXISTS (SELECT 1 FROM m_files.missing_nodes n \
                 WHERE n.household_id = m.household_id AND n.mount_id = m.id \
                   AND n.missing_since < $1) \
             ORDER BY id LIMIT 1 FOR UPDATE",
        )
        .bind(before)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        let Some(mount) = mount else {
            tx.rollback().await?;
            return Ok(deleted);
        };
        let batch = delete_batch(ctx, &mut tx, scope, mount, Some(before)).await?;
        tx.commit().await?;
        if batch == 0 {
            return Ok(deleted);
        }
        deleted += batch;
    }
}

/// The end of the wait for what goes missing now.
#[must_use]
pub fn cutoff() -> OffsetDateTime {
    OffsetDateTime::now_utc() - Duration::days(DAYS)
}

/// The columns of a missing item that is deleted for good.
#[derive(sqlx::FromRow)]
struct Expired {
    id: Uuid,
    kind: String,
    parent_id: Uuid,
    ext_path: String,
    ext_mtime_ns: Option<i64>,
    size: i64,
    media_type: Option<String>,
    version: i64,
    content_version: i64,
}

/// Deletes up to [`PURGE_BATCH`] missing items of `mount`, all or those that went missing
/// before `before`, deepest first, with their permissions and `deleted` events; how many.
/// The caller holds the mount's row. The change log named them when they went missing.
pub(crate) async fn delete_batch(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    mount: Uuid,
    before: Option<OffsetDateTime>,
) -> Result<u64, Problem> {
    let rows: Vec<Expired> = sqlx::query_as(
        "SELECT id, kind, parent_id, ext_path, ext_mtime_ns, size, media_type, version, \
           content_version FROM m_files.missing_nodes \
         WHERE household_id = core.current_household() AND mount_id = $1 \
           AND ($2::timestamptz IS NULL OR missing_since < $2) \
         ORDER BY length(ext_path) DESC, id LIMIT $3",
    )
    .bind(mount)
    .bind(before)
    .bind(i64::try_from(PURGE_BATCH).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if rows.is_empty() {
        return Ok(0);
    }
    let folder: Uuid = sqlx::query_scalar(
        "SELECT folder_id FROM m_files.mounts \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(mount)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let folder = NodeData::load(tx, folder).await?;
    let authz = ctx.authz()?;
    let mut ids = Vec::with_capacity(rows.len());
    for row in rows {
        let kind = Kind::parse(&row.kind)?;
        ids.push(row.id);
        let object = ObjectRef::new(kind.type_name(), row.id);
        let data = row.into_data(kind, &folder, mount);
        events::publish(ctx, tx, None, &data, events::verb(kind, Verb::Deleted), &[]).await?;
        authz.remove_object_scoped(tx, scope, &object).await?;
    }
    sqlx::query(
        "DELETE FROM m_files.missing_nodes \
         WHERE household_id = core.current_household() AND id = ANY($1)",
    )
    .bind(&ids)
    .execute(tx.conn())
    .await
    .map(|deleted| deleted.rows_affected())
    .map_err(|error| Problem::internal(&error))
}

impl Expired {
    /// What the `deleted` event says, with the place below the mount's `folder`.
    fn into_data(self, kind: Kind, folder: &NodeData, mount: Uuid) -> NodeData {
        let name = self.ext_path.rsplit('/').next().unwrap_or_default();
        NodeData {
            id: self.id,
            kind,
            parent: Some(self.parent_id),
            name: name.to_owned(),
            path: format!("{}/{}", folder.path, self.ext_path),
            size: self.size,
            media_type: self.media_type,
            modified_at: OffsetDateTime::from_unix_timestamp_nanos(i128::from(
                self.ext_mtime_ns.unwrap_or_default(),
            ))
            .unwrap_or(OffsetDateTime::UNIX_EPOCH),
            origin: "external".to_owned(),
            blake3: None,
            mount: Some(mount),
            content_version: self.content_version,
            version: self.version,
            live: false,
            written_by: None,
            old: None,
            ..folder.clone()
        }
    }
}

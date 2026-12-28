//! The snapshot source for `dev.stube.files.file` (files design D10): subscribers that
//! declare `backfill` page every live file — managed and external — in `(id)` order, so a
//! module enabled after the household already holds files still sees them before live
//! events arrive.

use stube_sdk::db::sqlx;
use stube_sdk::snapshot::{SnapshotPage, SnapshotRecord, SnapshotSource};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{BoxFuture, CoreProblem, GlobalId, HouseholdTx, ModuleCtx, Problem};
use uuid::Uuid;

use crate::events::NodeData;
use crate::items::hex;
use crate::tree::Kind;

/// The event type prefix a file's events share.
const FILE_PREFIX: &str = "dev.stube.files.file";

/// The page size a backfill asks for and the most one query returns.
const MAX_PAGE: u32 = 500;

/// The files snapshot source; contributed as one per `event_type_prefix`.
#[derive(Debug, Clone, Copy, Default)]
pub struct FilesSnapshot;

impl SnapshotSource for FilesSnapshot {
    fn event_type_prefix(&self) -> &'static str {
        FILE_PREFIX
    }

    fn page<'a>(
        &'a self,
        _: &'a ModuleCtx,
        tx: &'a mut HouseholdTx,
        after: Option<&'a str>,
        limit: u32,
    ) -> BoxFuture<'a, Result<SnapshotPage, Problem>> {
        Box::pin(async move {
            let limit = limit.min(MAX_PAGE);
            if limit == 0 {
                return Ok(SnapshotPage::new(Vec::new(), None));
            }
            let after = after
                .map(|cursor| {
                    Uuid::parse_str(cursor).map_err(|_| {
                        Problem::validation([stube_sdk::FieldError::new(
                            "/after",
                            "is not a files cursor",
                        )])
                    })
                })
                .transpose()?
                .unwrap_or(Uuid::nil());
            let rows = page_rows(tx, after, limit).await?;
            let next = (u32::try_from(rows.len()).unwrap_or(u32::MAX) > limit)
                .then(|| rows.get(limit as usize - 1).map(|row| row.0.to_string()))
                .flatten();
            let records = rows
                .into_iter()
                .take(limit as usize)
                .map(record)
                .collect::<Result<Vec<_>, Problem>>()?;
            Ok(SnapshotPage::new(records, next))
        })
    }
}

/// One live file of a page, with the columns the record data needs.
type SnapshotRow = (
    Uuid,
    Uuid,
    Option<Uuid>,
    String,
    i64,
    Option<String>,
    OffsetDateTime,
    String,
    Option<Vec<u8>>,
    Option<Uuid>,
    i64,
    i64,
    String,
    Uuid,
    Option<Uuid>,
    bool,
);

/// Reads the live files with an id above `after`, `limit + 1` of them so a full page knows
/// whether more follow.
async fn page_rows(
    tx: &mut HouseholdTx,
    after: Uuid,
    limit: u32,
) -> Result<Vec<SnapshotRow>, Problem> {
    let rows: Vec<SnapshotRow> = sqlx::query_as(
        "WITH RECURSIVE tree AS ( \
           SELECT n.id, n.parent_id, n.kind, n.name, n.space_id, n.size, n.media_type, \
                  n.modified_at, n.origin, n.blob_hash, n.mount_id, n.content_version, \
                  n.version, n.created_by, n.id AS root_id, ''::text AS path, \
                  n.trashed_at IS NOT NULL AS trashed, 0 AS depth \
             FROM m_files.nodes n \
            WHERE n.household_id = core.current_household() AND n.parent_id IS NULL \
           UNION ALL \
           SELECT n.id, n.parent_id, n.kind, n.name, n.space_id, n.size, n.media_type, \
                  n.modified_at, n.origin, n.blob_hash, n.mount_id, n.content_version, \
                  n.version, n.created_by, t.root_id, \
                  CASE WHEN t.depth = 0 THEN n.name::text ELSE t.path || '/' || n.name END, \
                  t.trashed OR n.trashed_at IS NOT NULL, t.depth + 1 \
             FROM tree t JOIN m_files.nodes n \
               ON n.household_id = core.current_household() AND n.parent_id = t.id \
            WHERE t.depth <= $3) \
         SELECT t.id, t.space_id, t.parent_id, t.name, t.size, t.media_type, t.modified_at, \
                t.origin, t.blob_hash, t.mount_id, t.content_version, t.version, t.path, \
                t.root_id, \
                (SELECT s.account_id FROM m_files.spaces s \
                  WHERE s.household_id = core.current_household() AND s.id = t.space_id \
                    AND s.kind = 'home'), \
                t.origin = 'managed' AND (t.created_by IS NOT NULL OR t.content_version > 1) \
           FROM tree t \
          WHERE t.kind = 'file' AND NOT t.trashed AND t.id > $1 \
          ORDER BY t.id LIMIT $2",
    )
    .bind(after)
    .bind(i64::from(limit) + 1)
    .bind(i64::try_from(crate::tree::MAX_DEPTH + 1).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(rows)
}

/// The record of one snapshot row; its data is the `created` event data.
fn record(row: SnapshotRow) -> Result<SnapshotRecord, Problem> {
    let (
        id,
        space,
        parent,
        name,
        size,
        media_type,
        modified_at,
        origin,
        blob_hash,
        mount,
        content_version,
        version,
        path,
        root,
        account,
        by_account,
    ) = row;
    let data = NodeData {
        id,
        kind: Kind::File,
        root,
        space,
        account,
        parent,
        name,
        path,
        size,
        media_type,
        modified_at,
        origin,
        blake3: blob_hash.as_deref().map(hex),
        mount,
        content_version,
        version,
        live: true,
        by_account,
    };
    let subject: GlobalId = GlobalId::from_parts(crate::MODULE_ID, Kind::File.segment(), id)
        .map_err(|_| Problem::core(CoreProblem::Internal))?;
    Ok(SnapshotRecord::new(subject, data.data(&[]), modified_at)
        .with_subject_version(Some(version)))
}

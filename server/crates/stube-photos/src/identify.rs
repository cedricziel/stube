//! `photos.identify`: reads one asset's Live Photo content identifier from the file header.
//!
//! Assets extracted before migration 5 have `content_identifier = NULL` whether or not the
//! file carries one. This job answers that from the header alone and records the content
//! version it read in `identifier_version`, so no asset is read twice. It never derives,
//! bumps the revision, changes the state or pairs anything.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::blobs::ByteRange;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, JobPayload,
};
use stube_sdk::scope::TxScope;
use stube_sdk::{BoxFuture, Contributions, ModuleCtx};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::extract::{
    HEADER_BYTES, HEADER_LIMIT, collect, parse_video, permanent, read_exif, read_video_tail, retry,
};

const IDENTIFY_KIND: &str = "photos.identify";

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct IdentifyPayload {
    asset: Uuid,
    content_version: i64,
}

impl JobPayload for IdentifyPayload {
    const KIND: &'static str = IDENTIFY_KIND;
}

pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(
        JobKind::new(IDENTIFY_KIND, Arc::new(IdentifyJob(context)))
            .queue("photos")
            .lease(Duration::from_secs(120))
            .max_attempts(8),
    );
}

pub(crate) async fn enqueue_identify(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    asset: Uuid,
    content_version: i64,
) -> Result<(), ErrorCode> {
    let request = EnqueueRequest::typed(&IdentifyPayload {
        asset,
        content_version,
    })
    .map_err(|_| ErrorCode::PAYLOAD_INVALID)?
    .dedup_key(format!("identify:{asset}:{content_version}"));
    ctx.jobs()
        .map_err(|_| error_code("jobs-unavailable"))?
        .enqueue(tx, request)
        .await
        .map(|_| ())
        .map_err(|_| error_code("identify-enqueue"))
}

fn error_code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

pub(crate) struct IdentifyJob(Arc<OnceLock<ModuleCtx>>);

impl IdentifyJob {
    #[cfg(test)]
    pub(crate) fn new(context: Arc<OnceLock<ModuleCtx>>) -> Self {
        Self(context)
    }
}

impl JobHandler for IdentifyJob {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.0.clone();
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<IdentifyPayload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            let Some(scope) = job.scope() else {
                return permanent("wrong-scope");
            };
            match identify(ctx, &job, scope, payload).await {
                Ok(()) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

/// Whether a file of `kind` and `media_type` named `file_name` can carry a Live Photo
/// identifier. Files may label a camera file `application/octet-stream`, which ingest
/// accepts by extension, so the extension decides there.
pub(crate) fn eligible(kind: &str, media_type: &str, file_name: &str) -> bool {
    let media_type = media_type.to_ascii_lowercase();
    let extension = file_name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    let unnamed = media_type == "application/octet-stream";
    match kind {
        "photo" => {
            matches!(
                media_type.as_str(),
                "image/jpeg" | "image/heic" | "image/heif"
            ) || (unnamed && matches!(extension.as_deref(), Some("jpg" | "jpeg" | "heic" | "heif")))
        }
        "video" => {
            media_type == "video/quicktime" || (unnamed && extension.as_deref() == Some("mov"))
        }
        _ => false,
    }
}

struct AssetRow {
    file_id: Uuid,
    file_name: String,
    kind: String,
    media_type: String,
    state: String,
    content_version: i64,
    size: i64,
    file_etag: Option<String>,
    identifier_version: Option<i64>,
    trashed_at: Option<OffsetDateTime>,
}

impl AssetRow {
    /// Whether `payload` still describes work this asset needs.
    fn needs_identifying(&self, payload: IdentifyPayload) -> bool {
        self.trashed_at.is_none()
            && self.state == "ready"
            && self.content_version == payload.content_version
            && (self
                .identifier_version
                .is_none_or(|version| version < payload.content_version)
                || self.lacks_etag())
    }

    /// A ready video without the validator extraction stores cannot be tied to its bytes,
    /// so the motion read refuses it until this job records one.
    fn lacks_etag(&self) -> bool {
        self.kind == "video" && self.file_etag.is_none()
    }
}

async fn identify(
    ctx: &ModuleCtx,
    job: &JobCtx,
    scope: TxScope,
    payload: IdentifyPayload,
) -> Result<(), JobOutcome> {
    let enabled = ctx
        .household_modules()
        .is_enabled(scope.household(), crate::MODULE_ID)
        .await
        .map_err(|_| retry("module-state"))?;
    let mut tx = ctx.begin(&scope).await.map_err(|_| retry("database"))?;
    let row = if enabled {
        load(&mut tx, payload.asset)
            .await?
            .filter(|row| row.needs_identifying(payload))
    } else {
        None
    };
    let Some(row) = row else {
        return finish(job, tx).await;
    };
    let eligible = eligible(&row.kind, &row.media_type, &row.file_name);
    if !eligible && !row.lacks_etag() {
        record(&mut tx, payload, None, None).await?;
        return finish(job, tx).await;
    }
    drop(tx);

    let file = stube_sdk::GlobalId::from_parts("files", "file", row.file_id)
        .map_err(|_| permanent("invalid-file-id"))?;
    let content = ctx.content().map_err(|_| retry("content-unavailable"))?;
    if !eligible {
        // The Content API has no metadata-only call and no content version in its
        // metadata, so one byte yields the etag; the guard in `record` on the asset's
        // content version is the only version check, as for a QuickTime video.
        let read = read_range(
            content,
            &scope,
            &file,
            ByteRange::Bounded { first: 0, last: 0 },
        )
        .await?;
        let mut tx = ctx.begin(&scope).await.map_err(|_| retry("database"))?;
        if size_matches(&row, &read)
            && record(&mut tx, payload, None, Some(&read.meta.etag)).await?
        {
            crate::pairing_job::enqueue_pair(ctx, &mut tx, &[payload.asset])
                .await
                .map_err(|_| retry("pair-enqueue"))?;
        }
        return finish(job, tx).await;
    }
    let read = read_range(
        content,
        &scope,
        &file,
        ByteRange::Bounded {
            first: 0,
            last: HEADER_BYTES.saturating_sub(1),
        },
    )
    .await?;
    if row
        .file_etag
        .as_deref()
        .is_some_and(|etag| etag != read.meta.etag)
    {
        return Err(retry("source-changed"));
    }
    if !size_matches(&row, &read) {
        let tx = ctx.begin(&scope).await.map_err(|_| retry("database"))?;
        return finish(job, tx).await;
    }
    let etag = read.meta.etag.clone();
    let size = read.meta.size;
    let head = collect(read.body, HEADER_LIMIT)
        .await
        .map_err(|_| retry("source-unavailable"))?;
    let identifier = if row.kind == "video" {
        let tail = read_video_tail(content, &scope, &file, &etag, size).await?;
        parse_video(&head, &tail, size).and_then(|meta| meta.content_identifier)
    } else {
        read_exif(content, &scope, &file, &etag, size, &head)
            .await?
            .and_then(|meta| meta.content_identifier)
    };

    let mut tx = ctx.begin(&scope).await.map_err(|_| retry("database"))?;
    if record(&mut tx, payload, identifier.as_deref(), Some(&etag)).await? {
        crate::pairing_job::enqueue_pair(ctx, &mut tx, &[payload.asset])
            .await
            .map_err(|_| retry("pair-enqueue"))?;
    }
    finish(job, tx).await
}

/// Whether the bytes the read describes have the size Files last reported for the asset.
/// A different size means the file was replaced and its `file.updated` event is still on
/// its way, which re-derives the row; recording the new etag now would tie the old row to
/// the new bytes. A replacement of the same size is not caught.
fn size_matches(row: &AssetRow, read: &stube_sdk::ContentRead) -> bool {
    u64::try_from(row.size).is_ok_and(|size| size == read.meta.size)
}

async fn read_range(
    content: &dyn stube_sdk::Content,
    scope: &TxScope,
    file: &stube_sdk::GlobalId,
    range: ByteRange,
) -> Result<stube_sdk::ContentRead, JobOutcome> {
    content.read(scope, file, range).await.map_err(|problem| {
        if problem.status().is_server_error() {
            retry("source-unavailable")
        } else {
            permanent("source-missing")
        }
    })
}

async fn load(
    tx: &mut stube_sdk::HouseholdTx,
    asset: Uuid,
) -> Result<Option<AssetRow>, JobOutcome> {
    let row = sqlx::query_as::<
        _,
        (
            Uuid,
            String,
            String,
            String,
            String,
            i64,
            i64,
            Option<String>,
            Option<i64>,
            Option<OffsetDateTime>,
        ),
    >(
        "SELECT file_id, file_name, kind, media_type, state, content_version, size, file_etag, \
                identifier_version, trashed_at \
         FROM m_photos.assets WHERE household_id = $1 AND id = $2",
    )
    .bind(tx.household())
    .bind(asset)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| retry("database"))?;
    Ok(row.map(
        |(
            file_id,
            file_name,
            kind,
            media_type,
            state,
            content_version,
            size,
            file_etag,
            identifier_version,
            trashed_at,
        )| {
            AssetRow {
                file_id,
                file_name,
                kind,
                media_type,
                state,
                content_version,
                size,
                file_etag,
                identifier_version,
                trashed_at,
            }
        },
    ))
}

/// Stores `identifier` and marks `payload`'s version as read, and stores `etag` where none
/// is stored, unless the asset moved on: no revision bump, no state change, no other
/// column. A version already read keeps its identifier, and a stored etag is never replaced.
/// Returns whether a row was updated and the asset is `ready`, i.e. whether its pairing key
/// or clip validator may have changed for a candidate.
async fn record(
    tx: &mut stube_sdk::HouseholdTx,
    payload: IdentifyPayload,
    identifier: Option<&str>,
    etag: Option<&str>,
) -> Result<bool, JobOutcome> {
    let ready: Option<bool> = sqlx::query_scalar(
        "UPDATE m_photos.assets SET \
             content_identifier = CASE WHEN identifier_version IS NULL OR identifier_version < $4 \
                                       THEN $3 ELSE content_identifier END, \
             identifier_version = $4, file_etag = COALESCE(file_etag, $5) \
         WHERE household_id = $1 AND id = $2 AND content_version = $4 \
           AND trashed_at IS NULL \
           AND (identifier_version IS NULL OR identifier_version < $4 OR file_etag IS NULL) \
         RETURNING state = 'ready'",
    )
    .bind(tx.household())
    .bind(payload.asset)
    .bind(identifier)
    .bind(payload.content_version)
    .bind(etag)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| retry("database"))?;
    Ok(ready == Some(true))
}

async fn finish(job: &JobCtx, mut tx: stube_sdk::HouseholdTx) -> Result<(), JobOutcome> {
    job.complete_in(&mut tx)
        .await
        .map_err(|_| retry("lease-lost"))?;
    tx.commit().await.map_err(|_| retry("database"))
}

#[cfg(test)]
mod tests {
    use stube_sdk::db::sqlx;
    use uuid::Uuid;

    use super::*;
    use crate::pairing_plan::tests::{Spec, clip, insert, photo};
    use crate::test_support::{begin, household, migrated};

    const PAYLOAD: fn(Uuid) -> IdentifyPayload = |asset| IdentifyPayload {
        asset,
        content_version: 1,
    };

    #[tokio::test]
    async fn identify_does_not_enqueue_pairing_for_a_pending_asset_or_when_nothing_changed() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let space = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        let pending = insert(
            &mut tx,
            &Spec {
                state: "pending",
                ..photo("A.HEIC", space)
            },
        )
        .await;
        let ready = insert(&mut tx, &photo("B.HEIC", space)).await;
        let done = insert(&mut tx, &clip("C.MOV", space)).await;
        sqlx::query(
            "UPDATE m_photos.assets SET identifier_version = 1, file_etag = 'e' WHERE id = $1",
        )
        .bind(done)
        .execute(tx.conn())
        .await
        .unwrap();

        // The pending row is updated but is no candidate yet; the identified clip with an
        // etag is not touched at all; the ready photo is the one that should trigger.
        assert!(
            !record(&mut tx, PAYLOAD(pending), Some("ID"), Some("e"))
                .await
                .unwrap()
        );
        assert!(
            !record(&mut tx, PAYLOAD(done), Some("ID"), Some("e"))
                .await
                .unwrap()
        );
        assert!(
            record(&mut tx, PAYLOAD(ready), Some("ID"), Some("e"))
                .await
                .unwrap()
        );
    }
}

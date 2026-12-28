//! Photos hands its `thumb`s to the core's preview service, so that Files can show a picture
//! without decoding it again (change `shared-thumbnails`, design D8).
//!
//! A new picture's `thumb` is offered when `photos.derive` stores it. The library from
//! before that is walked once per household by a backfill lane over the file snapshots,
//! which queues one `photos.hand-over` job per picture. Neither changes a Photos row.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use futures_util::TryStreamExt as _;
use serde::{Deserialize, Serialize};
use stube_sdk::blobs::{BlobError, BlobHash, ByteRange};
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, JobPayload,
};
use stube_sdk::scope::TxScope;
use stube_sdk::{BoxFuture, ContentGrant, Contributions, GlobalId, ModuleCtx};
use uuid::Uuid;

use crate::extract::{permanent, retry};

const KIND: &str = "photos.hand-over";
const SUBSCRIBER: &str = "photos.preview-handover";
/// The largest preview the core keeps.
const MAX_PREVIEW: usize = 1024 * 1024;

/// The ready picture, with its `thumb`, that `$which` picks. Videos are left out.
macro_rules! picture {
    ($which:literal) => {
        concat!(
            "SELECT a.id, a.file_id, a.file_etag, d.blob_hash \
             FROM m_photos.assets a JOIN m_photos.derivatives d \
               ON d.household_id = a.household_id AND d.asset_id = a.id \
              AND d.variant = 'thumb' AND d.format = 'webp' \
             WHERE a.household_id = $1 AND a.kind = 'photo' AND a.state = 'ready' \
               AND a.trashed_at IS NULL AND ",
            $which
        )
    };
}

#[derive(Debug, Serialize, Deserialize)]
struct Payload {
    asset: Uuid,
}

impl JobPayload for Payload {
    const KIND: &'static str = KIND;
}

pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(
        JobKind::new(KIND, Arc::new(HandOver(Arc::clone(&context))))
            .queue("photos")
            .priority(-1)
            .lease(Duration::from_secs(60))
            .max_attempts(3),
    );
    contributions.add(
        EventSubscriber::new(
            SUBSCRIBER,
            ["dev.stube.files.file.snapshot"],
            Arc::new(Existing(context)),
        )
        .backfill(),
    );
}

/// Hands `thumb` over for the file `grant` was read from. A preview that cannot be offered
/// never fails the caller: the core makes one itself when a person looks at the file.
pub(crate) async fn offer(ctx: &ModuleCtx, scope: &TxScope, grant: &ContentGrant, thumb: Bytes) {
    let offered = match ctx.thumbnails() {
        Ok(thumbnails) => thumbnails.offer(scope, grant, thumb).await.is_ok(),
        Err(_) => false,
    };
    if !offered {
        tracing::warn!("a picture's preview was not handed over");
    }
}

fn code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

#[derive(Debug)]
struct Existing(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for Existing {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(ctx) = self.0.get() else {
                return Err(code("not-ready"));
            };
            if !ctx
                .household_modules()
                .is_enabled(event.household, crate::MODULE_ID)
                .await
                .map_err(|_| code("module-state"))?
            {
                return Ok(());
            }
            let Some(tx) = delivery.household_tx() else {
                return Err(code("wrong-scope"));
            };
            let found: Option<(Uuid, Uuid, Option<String>, String)> =
                sqlx::query_as(picture!("a.file_id = $2"))
                    .bind(tx.household())
                    .bind(event.subject.uuid())
                    .fetch_optional(tx.conn())
                    .await
                    .map_err(|_| code("database"))?;
            let Some((asset, ..)) = found else {
                return Ok(());
            };
            let request = EnqueueRequest::typed(&Payload { asset })
                .map_err(|_| code("payload"))?
                .dedup_key(format!("{KIND}:{asset}"));
            ctx.jobs()
                .map_err(|_| code("jobs-unavailable"))?
                .enqueue(tx, request)
                .await
                .map_err(|_| code("hand-over-enqueue"))?;
            Ok(())
        })
    }
}

#[derive(Debug)]
struct HandOver(Arc<OnceLock<ModuleCtx>>);

impl JobHandler for HandOver {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.0.clone();
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<Payload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            match hand_over(ctx, &job, payload.asset).await {
                Ok(()) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

/// Offers the `thumb` of `asset`. A picture or blob that is gone, or a file that changed
/// since the `thumb` was made, is skipped and not recorded.
async fn hand_over(ctx: &ModuleCtx, job: &JobCtx, asset: Uuid) -> Result<(), JobOutcome> {
    let scope = job.scope().ok_or_else(|| permanent("wrong-scope"))?;
    let mut tx = ctx.begin(&scope).await.map_err(|_| retry("database"))?;
    let picture: Option<(Uuid, Uuid, Option<String>, String)> =
        sqlx::query_as(picture!("a.id = $2"))
            .bind(tx.household())
            .bind(asset)
            .fetch_optional(tx.conn())
            .await
            .map_err(|_| retry("database"))?;
    tx.commit().await.map_err(|_| retry("database"))?;
    let Some((_, file_id, etag, hash)) = picture else {
        return Ok(());
    };
    let file =
        GlobalId::from_parts("files", "file", file_id).map_err(|_| permanent("invalid-id"))?;
    let owner =
        GlobalId::from_parts("photos", "asset", asset).map_err(|_| permanent("invalid-id"))?;
    let hash = hash
        .parse::<BlobHash>()
        .map_err(|_| permanent("blob-hash"))?;

    // The read is what proves the preview belongs to this file; its bytes are not needed.
    let content = ctx.content().map_err(|_| retry("content-unavailable"))?;
    let original = match content.read(&scope, &file, ByteRange::Full).await {
        Ok(original) => original,
        Err(problem) if problem.status().is_server_error() => {
            return Err(retry("source-unavailable"));
        }
        Err(_) => return Ok(()),
    };
    if etag.is_some_and(|etag| etag != original.meta.etag) {
        return Ok(());
    }
    let Some(grant) = original.grant else {
        return Ok(());
    };
    let blobs = ctx.blobs().map_err(|_| retry("blobs-unavailable"))?;
    let blob = match blobs.read(&scope, &owner, &hash, ByteRange::Full).await {
        Ok(blob) => blob,
        Err(BlobError::NotFound) => return Ok(()),
        Err(_) => return Err(retry("blob-unavailable")),
    };
    let mut body = blob.body;
    let mut thumb = BytesMut::new();
    while let Some(chunk) = body
        .try_next()
        .await
        .map_err(|_| retry("blob-unavailable"))?
    {
        if thumb.len() + chunk.len() > MAX_PREVIEW {
            return Ok(());
        }
        thumb.extend_from_slice(&chunk);
    }
    offer(ctx, &scope, &grant, thumb.freeze()).await;
    Ok(())
}

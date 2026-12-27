use std::sync::Arc;

use bytes::Bytes;
use futures_util::TryStreamExt as _;
use stube_blobs::store::BlobStore;
use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::jobs::{EnqueueRequest, Jobs as _};
use stube_sdk::scope::{Actor, HouseholdTx, TxScope};
use stube_sdk::{
    BlobError, BlobHash, BoxFuture, ByteRange, CORE_ID, GlobalId, Problem, Thumbnail, Thumbnails,
};
use uuid::Uuid;

use crate::job::{Payload, RENDER_JOB, ThumbnailsHandle, kind};

/// The one preview size: the longer side in pixels.
const SIZE: i16 = 512;

/// The pictures previews are made of.
const MEDIA_TYPES: [&str; 7] = [
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/gif",
    "image/avif",
    "image/heic",
    "image/heif",
];

/// The [`Thumbnails`] service as one module sees it.
#[derive(Clone)]
pub struct ModuleThumbnails {
    store: BlobStore,
    module: &'static str,
    jobs: Arc<ModuleJobs>,
}

impl std::fmt::Debug for ModuleThumbnails {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModuleThumbnails")
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    state: String,
    thumb_hash: Option<Vec<u8>>,
    width: Option<i32>,
    height: Option<i32>,
    job_id: Option<Uuid>,
}

impl ModuleThumbnails {
    /// The handle of module `module`.
    #[must_use]
    pub fn new(store: BlobStore, module: &'static str) -> Self {
        // The kind alone, to enqueue by; the core's contribution runs it.
        let mut kinds = KindRegistry::default();
        kinds.register(CORE_ID, kind(ThumbnailsHandle::default()));
        let jobs = Arc::new(ModuleJobs::new(CORE_ID, Arc::new(kinds)));
        Self {
            store,
            module,
            jobs,
        }
    }

    async fn answer(
        &self,
        scope: &TxScope,
        owner: &GlobalId,
        hash: &BlobHash,
        media_type: &str,
    ) -> Result<Thumbnail, BlobError> {
        if owner.module() != self.module {
            return Err(BlobError::ForeignOwner);
        }
        let mut tx = self.store.begin(scope).await?;
        if !self.store.referenced(&mut tx, hash, owner).await? {
            return Err(BlobError::NotFound);
        }
        if !MEDIA_TYPES.contains(&media_type) {
            return Ok(Thumbnail::Unavailable);
        }
        let account = match scope.actor() {
            Actor::Principal(principal) => principal.account_id().map(|account| account.uuid()),
            _ => None,
        };
        // A failure with a time is the server's, and is forgotten once that time passed.
        let row: Row = sqlx::query_as(
            "INSERT INTO core.thumbnails AS t \
               (household_id, id, owner_module, owner_type, owner_id, source_hash, size, state, \
                requested_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending', $8) \
             ON CONFLICT (household_id, owner_module, owner_type, owner_id, source_hash, size) \
             DO UPDATE SET asked_at = now(), \
               state = CASE WHEN t.state = 'failed' AND t.retry_at <= now() THEN 'pending' \
                       ELSE t.state END \
             RETURNING id, state, thumb_hash, width, height, job_id",
        )
        .bind(tx.household())
        .bind(Uuid::now_v7())
        .bind(owner.module())
        .bind(owner.type_name())
        .bind(owner.uuid())
        .bind(hash.as_bytes().as_slice())
        .bind(SIZE)
        .bind(account)
        .fetch_one(tx.conn())
        .await
        .map_err(backend)?;
        if row.state == "pending" {
            self.queue(&mut tx, &row).await?;
        }
        tx.commit().await.map_err(problem)?;
        match row.state.as_str() {
            "ready" => self.ready(scope, &row).await,
            "failed" => Ok(Thumbnail::Unavailable),
            _ => Ok(Thumbnail::Pending),
        }
    }

    /// Queues the render job of `row`, unless one is waiting or running. The upsert holds
    /// the row, so two requests cannot both queue one.
    async fn queue(&self, tx: &mut HouseholdTx, row: &Row) -> Result<(), BlobError> {
        let live: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.jobs \
             WHERE id = $1 AND state IN ('scheduled', 'pending', 'running'))",
        )
        .bind(row.job_id)
        .fetch_one(tx.conn())
        .await
        .map_err(backend)?;
        if live {
            return Ok(());
        }
        let payload = serde_json::to_string(&Payload { thumbnail: row.id }).map_err(backend)?;
        let request = EnqueueRequest::new(RENDER_JOB, payload).dedup_key(row.id.to_string());
        let job = self.jobs.enqueue(tx, request).await.map_err(backend)?;
        sqlx::query("UPDATE core.thumbnails SET job_id = $3 WHERE household_id = $1 AND id = $2")
            .bind(tx.household())
            .bind(row.id)
            .bind(job.uuid())
            .execute(tx.conn())
            .await
            .map_err(backend)?;
        Ok(())
    }

    async fn ready(&self, scope: &TxScope, row: &Row) -> Result<Thumbnail, BlobError> {
        let (Some(hash), Some(width), Some(height)) = (&row.thumb_hash, row.width, row.height)
        else {
            return Err(BlobError::Backend(format!(
                "thumbnail {} is ready without an image",
                row.id
            )));
        };
        let hash = BlobHash::from_bytes(hash.as_slice().try_into().map_err(backend)?);
        // The core's own reference keeps the preview; no module can read it by hash.
        let owner = GlobalId::from_parts(CORE_ID, "thumbnail", row.id).map_err(backend)?;
        let mut tx = self.store.begin(scope).await?;
        if !self.store.referenced(&mut tx, &hash, &owner).await? {
            return Err(BlobError::NotFound);
        }
        tx.commit().await.map_err(problem)?;
        let read = self.store.read(scope, &hash, ByteRange::Full).await?;
        let chunks: Vec<Bytes> = read.body.try_collect().await.map_err(backend)?;
        Ok(Thumbnail::Ready {
            hash,
            width: u32::try_from(width).map_err(backend)?,
            height: u32::try_from(height).map_err(backend)?,
            data: Bytes::from(chunks.concat()),
        })
    }
}

impl Thumbnails for ModuleThumbnails {
    fn request<'a>(
        &'a self,
        scope: &'a TxScope,
        owner: &'a GlobalId,
        hash: &'a BlobHash,
        media_type: &'a str,
    ) -> BoxFuture<'a, Result<Thumbnail, BlobError>> {
        Box::pin(self.answer(scope, owner, hash, media_type))
    }
}

/// `Problem` has no `Display`.
#[expect(clippy::needless_pass_by_value, reason = "a `map_err` adapter")]
fn problem(error: Problem) -> BlobError {
    BlobError::Backend(format!("thumbnails: {error:?}"))
}

fn backend(error: impl std::fmt::Display) -> BlobError {
    BlobError::Backend(format!("thumbnails: {error}"))
}

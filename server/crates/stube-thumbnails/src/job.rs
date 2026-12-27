//! The job that makes one preview (design D3), on the queue `thumbnails`.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use futures_util::{StreamExt as _, TryStreamExt as _};
use serde::{Deserialize, Serialize};
use stube_blobs::store::BlobStore;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::scratch::Scratch;
use stube_sdk::{
    BlobHash, Blobs, BoxFuture, ByteRange, ByteStream, CORE_ID, Contributions, GlobalId,
    ModuleError, TxScope,
};
use tokio::io::AsyncWriteExt as _;
use uuid::Uuid;

use crate::decode::{Decode, DecoderSettings, OUTPUT, OUTPUT_LIMIT, Vips};

/// The job kind that makes one preview.
pub const RENDER_JOB: &str = "core.thumbnails.render";
/// Its queue, which runs one job at a time unless configured otherwise.
pub const QUEUE: &str = "thumbnails";
/// How much of a picture is read to learn its size.
const HEADER: usize = 4 << 20;

#[derive(Serialize, Deserialize)]
pub(crate) struct Payload {
    pub(crate) thumbnail: Uuid,
}

/// What the job works with, filled once the core started.
#[derive(Clone, Default)]
pub struct ThumbnailsHandle(Arc<OnceLock<Renderer>>);

impl std::fmt::Debug for ThumbnailsHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThumbnailsHandle").finish_non_exhaustive()
    }
}

impl ThumbnailsHandle {
    /// Fills the handle; later calls change nothing. `blobs` is the core's own handle.
    pub fn set(
        &self,
        store: BlobStore,
        blobs: Arc<dyn Blobs>,
        scratch: Arc<dyn Scratch>,
        decoder: DecoderSettings,
    ) {
        let _ = self.0.set(Renderer {
            store,
            blobs,
            scratch,
            max_pixels: decoder.max_pixels,
            decode: Arc::new(Vips(decoder)),
        });
    }
}

/// Contributes the render job.
pub fn contribute(
    handle: &ThumbnailsHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        contributions.add(kind(handle.clone()));
        Ok(())
    }
}

pub(crate) fn kind(handle: ThumbnailsHandle) -> JobKind {
    JobKind::new(RENDER_JOB, Arc::new(Render(handle)))
        .queue(QUEUE)
        .lease(Duration::from_secs(600))
        .max_attempts(3)
}

struct Render(ThumbnailsHandle);

impl JobHandler for Render {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<Payload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let (Some(renderer), Some(scope)) = (handle.0.get(), job.scope()) else {
                return retry("not-ready");
            };
            match renderer
                .render(&scope, payload.thumbnail, job.cancelled())
                .await
            {
                Ok(()) => JobOutcome::Done,
                Err(failed) => retry(failed),
            }
        })
    }
}

fn retry(code: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
    }
}

/// A step that failed, by the code the job records.
type Step<T> = Result<T, &'static str>;

#[derive(sqlx::FromRow)]
struct Source {
    owner_module: String,
    owner_type: String,
    owner_id: Uuid,
    #[sqlx(rename = "source_hash")]
    content: Vec<u8>,
}

pub(crate) struct Renderer {
    pub(crate) store: BlobStore,
    pub(crate) blobs: Arc<dyn Blobs>,
    pub(crate) scratch: Arc<dyn Scratch>,
    pub(crate) decode: Arc<dyn Decode>,
    pub(crate) max_pixels: u64,
}

impl Renderer {
    /// Makes the preview of row `id`, unless it is no longer wanted.
    pub(crate) async fn render(
        &self,
        scope: &TxScope,
        id: Uuid,
        cancelled: BoxFuture<'static, ()>,
    ) -> Step<()> {
        let Some((owner, hash)) = self.wanted(scope, id).await? else {
            return Ok(());
        };
        let work = id.simple().to_string();
        let made = self.make(scope, &work, &hash, cancelled).await;
        if let Err(error) = self.scratch.remove(&work).await {
            tracing::warn!(%error, "removing a preview's scratch files failed");
        }
        match made? {
            Some(preview) => self.keep(scope, id, &owner, &hash, preview).await,
            None => self.refuse(scope, id, "too-large").await,
        }
    }

    /// The file and content of row `id`, when it still waits for a preview. A row whose
    /// file dropped the content is removed.
    async fn wanted(&self, scope: &TxScope, id: Uuid) -> Step<Option<(GlobalId, BlobHash)>> {
        let mut tx = self.store.begin(scope).await.map_err(|_| "database")?;
        let row: Option<Source> = sqlx::query_as(
            "SELECT owner_module, owner_type, owner_id, source_hash FROM core.thumbnails \
             WHERE household_id = $1 AND id = $2 AND state = 'pending'",
        )
        .bind(tx.household())
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| "database")?;
        let Some(row) = row else {
            return Ok(None);
        };
        let owner = GlobalId::from_parts(&row.owner_module, &row.owner_type, row.owner_id)
            .map_err(|_| "database")?;
        let hash = BlobHash::from_bytes(row.content.try_into().map_err(|_| "database")?);
        if !self
            .store
            .referenced(&mut tx, &hash, &owner)
            .await
            .map_err(|_| "database")?
        {
            sqlx::query("DELETE FROM core.thumbnails WHERE household_id = $1 AND id = $2")
                .bind(tx.household())
                .bind(id)
                .execute(tx.conn())
                .await
                .map_err(|_| "database")?;
            tx.commit().await.map_err(|_| "database")?;
            return Ok(None);
        }
        tx.commit().await.map_err(|_| "database")?;
        Ok(Some((owner, hash)))
    }

    /// The preview's bytes and size, or `None` when the picture is over the pixel limit or
    /// does not say its size: nothing is decoded without a limit.
    async fn make(
        &self,
        scope: &TxScope,
        work: &str,
        hash: &BlobHash,
        cancelled: BoxFuture<'static, ()>,
    ) -> Step<Option<(Vec<u8>, u32, u32)>> {
        let read = self
            .store
            .read(scope, hash, ByteRange::Full)
            .await
            .map_err(|_| "source-unavailable")?;
        // Fused: a picture shorter than the header is read again for the rest.
        let mut body: ByteStream = Box::pin(read.body.fuse());
        let mut head = Vec::new();
        while head.len() < HEADER {
            let Some(chunk) = body.try_next().await.map_err(|_| "source-unavailable")? else {
                break;
            };
            head.extend_from_slice(&chunk);
        }
        let fits = stube_image_size::size(&head).is_some_and(|(width, height)| {
            u64::from(width).saturating_mul(u64::from(height)) <= self.max_pixels
        });
        if !fits {
            return Ok(None);
        }
        let input = self.copy(work, &head, body).await?;
        let root = input.parent().ok_or("scratch")?;
        let output = root.join("out");
        tokio::fs::create_dir(&output)
            .await
            .map_err(|_| "scratch")?;
        // Held before the decoder runs, so that it cannot swap the directory.
        let directory =
            stube_sandbox::output::OutputDirectory::open(&output).map_err(|_| "scratch")?;
        self.decode
            .preview(&input, &output, cancelled)
            .await
            .map_err(|failure| {
                tracing::warn!(?failure, "making a preview failed");
                "decode-failed"
            })?;
        let bytes = directory
            .read_regular_file(OUTPUT, OUTPUT_LIMIT)
            .await
            .map_err(|_| "decode-failed")?;
        // Whatever the installed libvips keeps of the picture's metadata, none is stored.
        let bytes = stube_image_size::webp::without_metadata(&bytes).ok_or("decode-failed")?;
        let (width, height) = stube_image_size::size(&bytes).ok_or("decode-failed")?;
        Ok(Some((bytes, width, height)))
    }

    async fn copy(
        &self,
        work: &str,
        head: &[u8],
        mut rest: ByteStream,
    ) -> Step<std::path::PathBuf> {
        let name = format!("{work}/input");
        let mut file = self.scratch.create(&name).await.map_err(|_| "scratch")?;
        file.write_all(head).await.map_err(|_| "scratch")?;
        while let Some(chunk) = rest.try_next().await.map_err(|_| "source-unavailable")? {
            file.write_all(&chunk).await.map_err(|_| "scratch")?;
        }
        file.flush().await.map_err(|_| "scratch")?;
        Path::canonicalize(&self.scratch.dir().join(name)).map_err(|_| "scratch")
    }

    /// Stores the preview, unless the row or the file's content changed meanwhile.
    async fn keep(
        &self,
        scope: &TxScope,
        id: Uuid,
        owner: &GlobalId,
        hash: &BlobHash,
        (bytes, width, height): (Vec<u8>, u32, u32),
    ) -> Step<()> {
        let body = futures_util::stream::iter([Ok(bytes.into())]);
        let (meta, receipt) = self
            .blobs
            .put(scope, Box::pin(body), None, Some("image/webp"))
            .await
            .map_err(|_| "storage")?;
        let preview = GlobalId::from_parts(CORE_ID, "thumbnail", id).map_err(|_| "database")?;
        let mut tx = self.store.begin(scope).await.map_err(|_| "database")?;
        let waiting = sqlx::query(
            "SELECT 1 FROM core.thumbnails WHERE household_id = $1 AND id = $2 \
             AND state = 'pending' FOR UPDATE",
        )
        .bind(tx.household())
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| "database")?
        .is_some();
        if !waiting
            || !self
                .store
                .referenced(&mut tx, hash, owner)
                .await
                .map_err(|_| "database")?
        {
            return Ok(());
        }
        self.blobs
            .reference_scoped(&mut tx, scope, &meta.hash, &preview, &receipt, None)
            .await
            .map_err(|_| "storage")?;
        sqlx::query(
            "UPDATE core.thumbnails SET state = 'ready', thumb_hash = $3, width = $4, \
             height = $5, requested_by = NULL WHERE household_id = $1 AND id = $2",
        )
        .bind(tx.household())
        .bind(id)
        .bind(meta.hash.as_bytes().as_slice())
        .bind(i32::try_from(width).map_err(|_| "decode-failed")?)
        .bind(i32::try_from(height).map_err(|_| "decode-failed")?)
        .execute(tx.conn())
        .await
        .map_err(|_| "database")?;
        tx.commit().await.map_err(|_| "database")
    }

    /// Remembers that the picture itself has no preview.
    async fn refuse(&self, scope: &TxScope, id: Uuid, why: &str) -> Step<()> {
        let mut tx = self.store.begin(scope).await.map_err(|_| "database")?;
        sqlx::query(
            "UPDATE core.thumbnails SET state = 'failed', failure = $3, requested_by = NULL \
             WHERE household_id = $1 AND id = $2 AND state = 'pending'",
        )
        .bind(tx.household())
        .bind(id)
        .bind(why)
        .execute(tx.conn())
        .await
        .map_err(|_| "database")?;
        tx.commit().await.map_err(|_| "database")
    }
}

#[cfg(test)]
mod tests;

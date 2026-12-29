//! The job that makes one preview (design D3), on the queue `thumbnails`.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use futures_util::{FutureExt as _, StreamExt as _, TryStreamExt as _};
use serde::{Deserialize, Serialize};
use stube_blobs::store::BlobStore;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::scratch::Scratch;
use stube_sdk::{
    BlobError, BlobHash, Blobs, BoxFuture, ByteRange, ByteStream, CORE_ID, Contributions, GlobalId,
    ModuleError, ThumbnailSize, TxScope,
};
use tokio::io::AsyncWriteExt as _;
use uuid::Uuid;

use crate::decode::{
    Decode, DecoderSettings, OUTPUT, PAGE, PAGE_LIMIT, PAGE_SIDE, Vips, output_limit,
};

/// The job kind that makes one preview.
pub const RENDER_JOB: &str = "core.thumbnails.render";
/// Its queue, which runs one job at a time unless configured otherwise.
pub const QUEUE: &str = "thumbnails";
/// How much of a picture is read to learn its size.
const HEADER: usize = 4 << 20;
/// Where a PDF may begin; some programs write a few bytes before it.
const PDF_START: usize = 1024;
/// How often a preview is tried before the failure is taken to be the server's.
const ATTEMPTS: u32 = 3;
/// The wait between tries, short enough for a screen that is still asking.
const RETRY: Duration = Duration::from_secs(5);
/// Raised when the size rules or the decoder's arguments change, so that pictures refused
/// before are tried again.
const PREVIEW_RECIPE: u32 = 1;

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

    /// Forgets the pictures refused under an earlier recipe or pixel limit, so that the
    /// next look tries them again.
    ///
    /// # Errors
    ///
    /// [`BlobError::Backend`] when the database fails.
    pub async fn forget_outdated(&self) -> Result<(), BlobError> {
        match self.0.get() {
            Some(renderer) => renderer.forget_outdated().await,
            None => Ok(()),
        }
    }
}

/// Contributes the render job.
pub fn contribute(
    handle: &ThumbnailsHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        contributions.add(kind(handle.clone()));
        contributions.add(crate::accounts::subscriber());
        Ok(())
    }
}

pub(crate) fn kind(handle: ThumbnailsHandle) -> JobKind {
    JobKind::new(RENDER_JOB, Arc::new(Render(handle)))
        .queue(QUEUE)
        .lease(Duration::from_secs(600))
        .max_attempts(ATTEMPTS)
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
                .render(
                    &scope,
                    payload.thumbnail,
                    job.cancelled(),
                    job.attempt() >= ATTEMPTS,
                )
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
        after: Some(RETRY),
        code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
    }
}

fn is_pdf(head: &[u8]) -> bool {
    head[..head.len().min(PDF_START)]
        .windows(5)
        .any(|window| window == b"%PDF-")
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
    size: i16,
    unasked: bool,
}

pub(crate) struct Renderer {
    pub(crate) store: BlobStore,
    pub(crate) blobs: Arc<dyn Blobs>,
    pub(crate) scratch: Arc<dyn Scratch>,
    pub(crate) decode: Arc<dyn Decode>,
    pub(crate) max_pixels: u64,
}

impl Renderer {
    /// Makes the preview of row `id`, unless it is no longer wanted. A failure on the
    /// `last` attempt is remembered for a day. Nothing is run or remembered on a full disk.
    pub(crate) async fn render(
        &self,
        scope: &TxScope,
        id: Uuid,
        cancelled: BoxFuture<'static, ()>,
        last: bool,
    ) -> Step<()> {
        if !self.has_room() {
            return self.remove(scope, id).await;
        }
        let Some((owner, hash, size)) = self.wanted(scope, id).await? else {
            return Ok(());
        };
        let work = id.simple().to_string();
        // A server killed while decoding leaves its files behind.
        self.clear(&work).await;
        let made = self.make(scope, &work, &hash, size, cancelled).await;
        self.clear(&work).await;
        let kept = match made {
            Ok(Some(preview)) => self.keep(scope, id, &owner, &hash, preview).await,
            Ok(None) => self.fail(scope, id, "too-large", false).await,
            Err(failed) => Err(failed),
        };
        match kept {
            Err(_) if !self.has_room() => self.remove(scope, id).await,
            Err(failed) if last => {
                self.fail(scope, id, failed, true).await?;
                Err(failed)
            }
            kept => kept,
        }
    }

    async fn clear(&self, work: &str) {
        if let Err(error) = self.scratch.remove(work).await {
            tracing::warn!(%error, "removing a preview's scratch files failed");
        }
    }

    fn has_room(&self) -> bool {
        self.store.backend().staging_available() > 0
    }

    async fn remove(&self, scope: &TxScope, id: Uuid) -> Step<()> {
        let mut tx = self.store.begin(scope).await.map_err(|_| "database")?;
        sqlx::query(
            "DELETE FROM core.thumbnails \
             WHERE household_id = $1 AND id = $2 AND state = 'pending'",
        )
        .bind(tx.household())
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(|_| "database")?;
        tx.commit().await.map_err(|_| "database")
    }

    /// The file, content and size of row `id`, when it still waits for a preview. A row
    /// nobody asked for lately, whose file dropped the content, or of a size this version
    /// does not make, is removed.
    async fn wanted(
        &self,
        scope: &TxScope,
        id: Uuid,
    ) -> Step<Option<(GlobalId, BlobHash, ThumbnailSize)>> {
        let mut tx = self.store.begin(scope).await.map_err(|_| "database")?;
        // A screen that still shows the picture asks again every few seconds.
        let row: Option<Source> = sqlx::query_as(
            "SELECT owner_module, owner_type, owner_id, source_hash, size, \
                    asked_at < now() - interval '15 seconds' AS unasked \
             FROM core.thumbnails \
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
        let size = [ThumbnailSize::Small, ThumbnailSize::Large]
            .into_iter()
            .find(|size| i32::from(size.pixels()) == i32::from(row.size));
        let wanted = !row.unasked
            && self
                .store
                .referenced(&mut tx, &hash, &owner)
                .await
                .map_err(|_| "database")?;
        tx.commit().await.map_err(|_| "database")?;
        let Some(size) = size.filter(|_| wanted) else {
            self.remove(scope, id).await?;
            return Ok(None);
        };
        Ok(Some((owner, hash, size)))
    }

    /// The preview's bytes and size, or `None` when a picture is over the pixel limit,
    /// does not say its size and is no PDF, or does not fit the scratch space: nothing is
    /// decoded without a limit.
    async fn make(
        &self,
        scope: &TxScope,
        work: &str,
        hash: &BlobHash,
        asked: ThumbnailSize,
        cancelled: BoxFuture<'static, ()>,
    ) -> Step<Option<(Vec<u8>, u32, u32)>> {
        let read = self
            .store
            .read(scope, hash, ByteRange::Full)
            .await
            .map_err(|_| "source-unavailable")?;
        if read.meta.size > self.scratch.usage().quota {
            return Ok(None);
        }
        // Fused: a picture shorter than the header is read again for the rest.
        let mut body: ByteStream = Box::pin(read.body.fuse());
        let mut head = Vec::new();
        while head.len() < HEADER {
            let Some(chunk) = body.try_next().await.map_err(|_| "source-unavailable")? else {
                break;
            };
            head.extend_from_slice(&chunk);
        }
        let size = stube_image_size::size(&head);
        let fits = size.is_some_and(|(width, height)| {
            u64::from(width).saturating_mul(u64::from(height)) <= self.max_pixels
        });
        // The page of a PDF is drawn at a fixed size, whatever size it claims.
        let pdf = size.is_none() && is_pdf(&head);
        if !fits && !pdf {
            return Ok(None);
        }
        let mut input = self.copy(work, &head, body).await?;
        let cancelled = cancelled.shared();
        if pdf {
            input = self.first_page(&input, Box::pin(cancelled.clone())).await?;
        }
        let root = input.parent().ok_or("scratch")?;
        let output = root.join("out");
        tokio::fs::create_dir(&output)
            .await
            .map_err(|_| "scratch")?;
        // Held before the decoder runs, so that it cannot swap the directory.
        let directory =
            stube_sandbox::output::OutputDirectory::open(&output).map_err(|_| "scratch")?;
        self.decode
            .preview(&input, &output, asked, Box::pin(cancelled))
            .await
            .map_err(|failure| {
                tracing::warn!(?failure, "making a preview failed");
                "decode-failed"
            })?;
        let bytes = directory
            .read_regular_file(OUTPUT, output_limit(asked))
            .await
            .map_err(|_| "decode-failed")?;
        // Whatever the installed libvips keeps of the picture's metadata, none is stored.
        let bytes = stube_image_size::webp::without_metadata(&bytes).ok_or("decode-failed")?;
        let (width, height) = stube_image_size::size(&bytes)
            .filter(|(width, height)| *width.max(height) <= u32::from(asked.pixels()))
            .ok_or("decode-failed")?;
        Ok(Some((bytes, width, height)))
    }

    /// Draws the first page of the PDF `input` and returns the picture's path. It is copied
    /// out of the directory the program wrote to, so that no link it left is followed.
    async fn first_page(
        &self,
        input: &Path,
        cancelled: BoxFuture<'static, ()>,
    ) -> Step<std::path::PathBuf> {
        let root = input.parent().ok_or("scratch")?;
        let output = root.join("drawn");
        tokio::fs::create_dir(&output)
            .await
            .map_err(|_| "scratch")?;
        let directory =
            stube_sandbox::output::OutputDirectory::open(&output).map_err(|_| "scratch")?;
        self.decode
            .first_page(input, &output, cancelled)
            .await
            .map_err(|failure| {
                tracing::warn!(?failure, "drawing the first page of a PDF failed");
                "decode-failed"
            })?;
        let page = directory
            .read_regular_file(PAGE, PAGE_LIMIT)
            .await
            .map_err(|_| "decode-failed")?;
        // The program read a stranger's file, so what it wrote is checked before `vips` reads it.
        let expected = page.starts_with(b"\x89PNG\r\n\x1a\n")
            && stube_image_size::size(&page)
                .is_some_and(|(width, height)| width.max(height) <= PAGE_SIDE);
        if !expected {
            return Err("decode-failed");
        }
        let picture = root.join(PAGE);
        tokio::fs::write(&picture, page)
            .await
            .map_err(|_| "scratch")?;
        Ok(picture)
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

    /// Remembers that there is no preview: for a day when the server failed, else until
    /// the recipe changes.
    async fn fail(&self, scope: &TxScope, id: Uuid, why: &str, for_a_day: bool) -> Step<()> {
        let mut tx = self.store.begin(scope).await.map_err(|_| "database")?;
        sqlx::query(
            "UPDATE core.thumbnails SET state = 'failed', failure = $3, recipe = $4, \
               retry_at = CASE WHEN $5 THEN now() + interval '24 hours' END, \
               requested_by = NULL \
             WHERE household_id = $1 AND id = $2 AND state = 'pending'",
        )
        .bind(tx.household())
        .bind(id)
        .bind(why)
        .bind(self.recipe())
        .bind(for_a_day)
        .execute(tx.conn())
        .await
        .map_err(|_| "database")?;
        tx.commit().await.map_err(|_| "database")
    }

    fn recipe(&self) -> String {
        let quota = self.scratch.usage().quota;
        format!("{PREVIEW_RECIPE}:{}:{quota}", self.max_pixels)
    }

    /// Removes the pictures refused under another recipe, in every household.
    pub(crate) async fn forget_outdated(&self) -> Result<(), BlobError> {
        let backend = |error: String| BlobError::Backend(format!("thumbnails: {error}"));
        let mut tx = self.store.instance_tx().await?;
        sqlx::query(
            "DELETE FROM core.thumbnails \
             WHERE state = 'failed' AND retry_at IS NULL AND recipe IS DISTINCT FROM $1",
        )
        .bind(self.recipe())
        .execute(tx.conn())
        .await
        .map_err(|error| backend(error.to_string()))?;
        tx.commit()
            .await
            .map_err(|error| backend(error.to_string()))
    }
}

#[cfg(test)]
mod tests;

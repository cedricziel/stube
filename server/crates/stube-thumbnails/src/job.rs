//! The job that makes one preview (design D3), on the queue `thumbnails`.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use futures_util::{FutureExt as _, StreamExt as _, TryStreamExt as _};
use serde::Serialize;
use stube_blobs::store::BlobStore;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::scratch::Scratch;
use stube_sdk::{
    BlobError, BlobHash, Blobs, BoxFuture, ByteRange, ByteStream, CORE_ID, Contributions, GlobalId,
    ModuleError, ThumbnailSize, TxScope,
};
use tokio::io::{AsyncSeekExt as _, AsyncWriteExt as _};
use uuid::Uuid;

use crate::decode::{
    Decode, DecoderSettings, OUTPUT, PAGE, PAGE_LIMIT, PAGE_SIDE, Vips, output_limit,
};
use crate::service::FRESH;

/// The job kind that makes one preview.
pub const RENDER_JOB: &str = "core.thumbnails.render";
/// The same for a picture a visitor without an account asked for. Its priority is lower, so
/// that a member of the household does not wait behind visitors, and it makes nothing but the
/// picture of a HEIC or HEIF photo.
pub const RENDER_GUEST_JOB: &str = "core.thumbnails.render-guest";
/// Their queue, which runs one job at a time unless configured otherwise.
pub const QUEUE: &str = "thumbnails";
/// How much of a picture is read to learn its size.
const HEADER: usize = 4 << 20;
/// How much of a file is read to learn whether a visitor without an account gets a picture of
/// it. The boxes of a photo of 48 megapixels in 200 tiles take around 10 KiB.
pub(crate) const GUEST_HEADER: usize = 64 << 10;
/// Why a job for a visitor ends without a picture.
const NOT_FOR_GUESTS: &str = "not-for-guests";
/// Where a PDF may begin; some programs write a few bytes before it.
const PDF_START: usize = 1024;
/// How much of a long video's beginning and end is read. Its frame lies in the first part;
/// the list of where everything is can lie in the last.
const VIDEO_HEAD: u64 = 32 << 20;
const VIDEO_TAIL: u64 = 16 << 20;
/// The code of a file that was read and could not be made into a preview.
const DECODE_FAILED: &str = "decode-failed";
/// The code of a file whose content is lost, so that another try cannot help.
const SOURCE_LOST: &str = "source-lost";
/// The code of a file that cannot be read now, for example because storage is away.
const SOURCE_UNAVAILABLE: &str = "source-unavailable";
/// How often a preview is tried before the failure is taken to be the server's.
const ATTEMPTS: u32 = 3;
/// A row nobody asked about for this long is not made.
const UNASKED: Duration = Duration::from_secs(15);
/// The wait between tries, short enough for a screen that is still asking.
const RETRY: Duration = Duration::from_secs(5);
/// Raised when the size rules or the decoder's arguments change, so that pictures refused
/// before are tried again.
const PREVIEW_RECIPE: u32 = 1;

/// What a job was queued for. Only an earlier server, after a rollback, reads it.
#[derive(Serialize)]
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

/// Contributes the render jobs.
pub fn contribute(
    handle: &ThumbnailsHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        for kind in kinds(&handle) {
            contributions.add(kind);
        }
        contributions.add(crate::accounts::subscriber());
        Ok(())
    }
}

pub(crate) fn kinds(handle: &ThumbnailsHandle) -> [JobKind; 2] {
    [(RENDER_JOB, 0), (RENDER_GUEST_JOB, -1)].map(|(name, priority)| {
        JobKind::new(name, Arc::new(Render(handle.clone())))
            .queue(QUEUE)
            .priority(priority)
            .lease(Duration::from_secs(600))
            .max_attempts(ATTEMPTS)
    })
}

struct Render(ThumbnailsHandle);

impl JobHandler for Render {
    // The row that names this job says what to make, not the payload.
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let (Some(renderer), Some(scope)) = (handle.0.get(), job.scope()) else {
                return retry("not-ready");
            };
            let turn = renderer.turn(&scope, job.job_id().uuid(), job.kind(), job.attempt());
            let thumbnail = match turn.await {
                Ok(Some(thumbnail)) => thumbnail,
                Ok(None) => return JobOutcome::Done,
                Err(failed) => return retry(failed),
            };
            match renderer
                .render(
                    &scope,
                    thumbnail,
                    job.kind() == RENDER_GUEST_JOB,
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

/// The code of a file that could not be opened.
fn unread(error: &BlobError) -> &'static str {
    match error {
        BlobError::Corrupted => SOURCE_LOST,
        _ => SOURCE_UNAVAILABLE,
    }
}

fn is_pdf(head: &[u8]) -> bool {
    head[..head.len().min(PDF_START)]
        .windows(5)
        .any(|window| window == b"%PDF-")
}

/// The `ffmpeg` format of a video, by its first bytes. A HEIC or AVIF picture has the
/// container of an MP4 but names a brand of its own.
fn video_container(head: &[u8]) -> Option<&'static str> {
    const PICTURES: [&[u8]; 10] = [
        b"heic", b"heix", b"hevc", b"hevx", b"heim", b"heis", b"mif1", b"msf1", b"avif", b"avis",
    ];
    if head.starts_with(b"\x1a\x45\xdf\xa3") {
        return Some("matroska");
    }
    match head.get(4..8)? {
        b"ftyp" if PICTURES.contains(&head.get(8..12)?) => None,
        // Old QuickTime files begin with one of the others.
        b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip" => Some("mov"),
        _ => None,
    }
}

/// What is drawn from a file that is no picture itself.
#[derive(Clone, Copy)]
enum Drawing {
    FirstPage,
    Frame(&'static str),
}

/// The size of the picture that begins with `head`, and what is drawn when it is none.
fn look(head: &[u8]) -> (Option<(u32, u32)>, Option<Drawing>) {
    let size = stube_image_size::size(head);
    let drawing = match size {
        Some(_) => None,
        None if is_pdf(head) => Some(Drawing::FirstPage),
        None => video_container(head).map(Drawing::Frame),
    };
    (size, drawing)
}

/// Whether a visitor without an account gets a picture of `size` of the file that begins with
/// `head`, whatever type is stored for the file: the large one of a HEIC or HEIF photo, which few
/// browsers draw, and the small one of any picture. What could also be taken for a PDF or a video
/// is no picture here.
pub(crate) fn is_for_guests(head: &[u8], size: ThumbnailSize) -> bool {
    let head = &head[..head.len().min(GUEST_HEADER)];
    if is_pdf(head) || video_container(head).is_some() {
        return false;
    }
    stube_image_size::heif::is_only_photo(head) && look(head).0.is_some()
        || size == ThumbnailSize::Small && is_picture(head)
}

/// Whether `head` begins like a picture a browser draws. A JPEG may say its size only after
/// [`GUEST_HEADER`], so the job looks for that.
fn is_picture(head: &[u8]) -> bool {
    head.starts_with(b"\xff\xd8\xff")
        || head.starts_with(b"\x89PNG\r\n\x1a\n")
        || head.starts_with(b"GIF87a")
        || head.starts_with(b"GIF89a")
        || head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP")
        || head.get(4..12) == Some(b"ftypavif") && look(head).0.is_some()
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
    /// `last` attempt is remembered for a day, and a lost file at once. Storage or a
    /// database that is away is not remembered: the next look asks again. Nothing is run
    /// or remembered on a full disk, nor for a `guest` when the file is not for guests: a
    /// member shares the row.
    pub(crate) async fn render(
        &self,
        scope: &TxScope,
        id: Uuid,
        guest: bool,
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
        let made = self
            .make(scope, &work, &hash, (size, guest), cancelled)
            .await;
        self.clear(&work).await;
        let kept = match made {
            Ok(Some(preview)) => self.keep(scope, id, &owner, &hash, preview).await,
            Ok(None) => self.fail(scope, id, "too-large", false).await,
            Err(NOT_FOR_GUESTS) => return self.remove(scope, id).await,
            Err(failed) => Err(failed),
        };
        match kept {
            Err(_) if !self.has_room() => self.remove(scope, id).await,
            Err(SOURCE_LOST) => self.fail(scope, id, SOURCE_LOST, true).await,
            Err(failed) if last => {
                if matches!(failed, SOURCE_UNAVAILABLE | "database" | "storage") {
                    self.remove(scope, id).await?;
                } else {
                    self.fail(scope, id, failed, true).await?;
                }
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

    /// The waiting row that job `job` of kind `kind` makes now, if it still has one. A row
    /// that probably left the screen gives its turn to the next fresh one of the same kind
    /// and takes that one's place in line, on the job's first try only.
    pub(crate) async fn turn(
        &self,
        scope: &TxScope,
        job: Uuid,
        kind: &str,
        attempt: u32,
    ) -> Step<Option<Uuid>> {
        let mut tx = self.store.begin(scope).await.map_err(|_| "database")?;
        // One unasked for longer is dropped instead, which takes no turn.
        let own: Option<(Uuid, bool)> = sqlx::query_as(
            "SELECT id, asked_at < now() - make_interval(secs => $3) \
                        AND asked_at >= now() - make_interval(secs => $4) \
             FROM core.thumbnails \
             WHERE household_id = $1 AND job_id = $2 AND state = 'pending' FOR UPDATE",
        )
        .bind(tx.household())
        .bind(job)
        .bind(FRESH.as_secs_f64())
        .bind(UNASKED.as_secs_f64())
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| "database")?;
        let Some((id, unseen)) = own else {
            return Ok(None);
        };
        // Tries are counted on the job, so only a first one may move to another row.
        if !unseen || attempt > 1 {
            return Ok(Some(id));
        }
        let fresh: Option<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT t.id, j.id FROM core.thumbnails t \
             JOIN core.jobs j ON j.household_id = t.household_id AND j.id = t.job_id \
             WHERE t.household_id = $1 AND t.state = 'pending' \
               AND t.asked_at >= now() - make_interval(secs => $2) \
               AND j.kind = $3 AND j.state IN ('scheduled', 'pending') \
             ORDER BY j.run_at, j.id LIMIT 1 FOR UPDATE OF t, j SKIP LOCKED",
        )
        .bind(tx.household())
        .bind(FRESH.as_secs_f64())
        .bind(kind)
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| "database")?;
        let Some((next, waiting)) = fresh else {
            return Ok(Some(id));
        };
        // A job finds its row by `job_id`, so a second try makes the same one.
        sqlx::query(
            "UPDATE core.thumbnails SET job_id = CASE id WHEN $2 THEN $3::uuid ELSE $4::uuid END \
             WHERE household_id = $1 AND id IN ($2, $5)",
        )
        .bind(tx.household())
        .bind(id)
        .bind(waiting)
        .bind(job)
        .bind(next)
        .execute(tx.conn())
        .await
        .map_err(|_| "database")?;
        tx.commit().await.map_err(|_| "database")?;
        Ok(Some(next))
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
                    asked_at < now() - make_interval(secs => $3) AS unasked \
             FROM core.thumbnails \
             WHERE household_id = $1 AND id = $2 AND state = 'pending'",
        )
        .bind(tx.household())
        .bind(id)
        .bind(UNASKED.as_secs_f64())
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
    /// does not say its size and is no PDF or video, or does not fit the scratch space: nothing is
    /// decoded without a limit.
    async fn make(
        &self,
        scope: &TxScope,
        work: &str,
        hash: &BlobHash,
        (asked, guest): (ThumbnailSize, bool),
        cancelled: BoxFuture<'static, ()>,
    ) -> Step<Option<(Vec<u8>, u32, u32)>> {
        let read = self
            .store
            .read(scope, hash, ByteRange::Full)
            .await
            .map_err(|error| unread(&error))?;
        let length = read.meta.size;
        // Fused: a picture shorter than the header is read again for the rest.
        let mut body: ByteStream = Box::pin(read.body.fuse());
        let mut head = Vec::new();
        while head.len() < HEADER {
            let Some(chunk) = body.try_next().await.map_err(|_| SOURCE_UNAVAILABLE)? else {
                break;
            };
            head.extend_from_slice(&chunk);
        }
        // The page of a PDF is drawn at a fixed size, whatever size it claims.
        let (size, drawing) = look(&head);
        if guest && (drawing.is_some() || !is_for_guests(&head, asked)) {
            return Err(NOT_FOR_GUESTS);
        }
        let fits = size.is_some_and(|(width, height)| {
            u64::from(width).saturating_mul(u64::from(height)) <= self.max_pixels
        });
        let long = matches!(drawing, Some(Drawing::Frame(_))) && length > VIDEO_HEAD + VIDEO_TAIL;
        if !fits && drawing.is_none() || !long && length > self.scratch.usage().quota {
            return Ok(None);
        }
        let cancelled = cancelled.shared();
        let input = match drawing {
            Some(drawing) if long => {
                drop(body);
                self.draw_long(scope, work, (hash, length), drawing, cancelled.clone())
                    .await?
            }
            Some(drawing) => {
                let input = self.copy(work, &head, body).await?;
                self.draw(&input, drawing, Box::pin(cancelled.clone()))
                    .await?
            }
            None => self.copy(work, &head, body).await?,
        };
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
                DECODE_FAILED
            })?;
        let bytes = directory
            .read_regular_file(OUTPUT, output_limit(asked))
            .await
            .map_err(|_| DECODE_FAILED)?;
        // Whatever the installed libvips keeps of the picture's metadata, none is stored.
        let bytes = stube_image_size::webp::without_metadata(&bytes).ok_or(DECODE_FAILED)?;
        let (width, height) = stube_image_size::size(&bytes)
            .filter(|(width, height)| *width.max(height) <= u32::from(asked.pixels()))
            .ok_or(DECODE_FAILED)?;
        Ok(Some((bytes, width, height)))
    }

    /// Draws from a long video without reading its middle: the program gets a file of the
    /// same length with a hole in it.
    async fn draw_long(
        &self,
        scope: &TxScope,
        work: &str,
        (hash, length): (&BlobHash, u64),
        drawing: Drawing,
        cancelled: impl Future<Output = ()> + Send + 'static,
    ) -> Step<std::path::PathBuf> {
        let part = async |first, last| {
            self.store
                .read(scope, hash, ByteRange::Bounded { first, last })
                .await
                .map(|read| read.body)
                .map_err(|error| unread(&error))
        };
        let beginning = part(0, VIDEO_HEAD - 1).await?;
        let input = self.copy(work, &[], beginning).await?;
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&input)
            .await
            .map_err(|_| "scratch")?;
        let drawn = async {
            let start = length - VIDEO_TAIL;
            file.seek(std::io::SeekFrom::Start(start))
                .await
                .map_err(|_| "scratch")?;
            let mut end = part(start, length - 1).await?;
            while let Some(chunk) = end.try_next().await.map_err(|_| SOURCE_UNAVAILABLE)? {
                file.write_all(&chunk).await.map_err(|_| "scratch")?;
            }
            file.flush().await.map_err(|_| "scratch")?;
            self.draw(&input, drawing, Box::pin(cancelled)).await
        }
        .await;
        // Removing a file gives back its length, and only the beginning was counted.
        file.set_len(VIDEO_HEAD).await.map_err(|_| "scratch")?;
        drawn
    }

    /// Draws the picture of the PDF or video `input` and returns its path. It is copied
    /// out of the directory the program wrote to, so that no link it left is followed.
    async fn draw(
        &self,
        input: &Path,
        drawing: Drawing,
        cancelled: BoxFuture<'static, ()>,
    ) -> Step<std::path::PathBuf> {
        let root = input.parent().ok_or("scratch")?;
        let output = root.join("drawn");
        tokio::fs::create_dir(&output)
            .await
            .map_err(|_| "scratch")?;
        let directory =
            stube_sandbox::output::OutputDirectory::open(&output).map_err(|_| "scratch")?;
        match drawing {
            Drawing::FirstPage => self.decode.first_page(input, &output, cancelled).await,
            Drawing::Frame(container) => {
                let frame = self.decode.frame(input, container, &output, cancelled);
                frame.await
            }
        }
        .map_err(|failure| {
            tracing::warn!(?failure, "drawing a PDF or a video failed");
            DECODE_FAILED
        })?;
        let page = directory
            .read_regular_file(PAGE, PAGE_LIMIT)
            .await
            .map_err(|_| DECODE_FAILED)?;
        // The program read a stranger's file, so what it wrote is checked before `vips` reads it.
        let expected = page.starts_with(b"\x89PNG\r\n\x1a\n")
            && stube_image_size::size(&page)
                .is_some_and(|(width, height)| width.max(height) <= PAGE_SIDE);
        if !expected {
            return Err(DECODE_FAILED);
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
        while let Some(chunk) = rest.try_next().await.map_err(|_| SOURCE_UNAVAILABLE)? {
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
        .bind(i32::try_from(width).map_err(|_| DECODE_FAILED)?)
        .bind(i32::try_from(height).map_err(|_| DECODE_FAILED)?)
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

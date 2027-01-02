use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bytes::Bytes;
use futures_util::TryStreamExt as _;
use stube_blobs::store::BlobStore;
use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::authz::Authz;
use stube_sdk::jobs::{EnqueueRequest, Jobs as _};
use stube_sdk::scope::{Actor, HouseholdTx, TxScope};
use stube_sdk::{
    BlobError, BlobHash, Blobs, BoxFuture, ByteRange, CORE_ID, ContentGrant, GlobalId, Problem,
    QuotaScope, Thumbnail, ThumbnailSize, Thumbnails,
};
use tokio::sync::{Mutex, OwnedMutexGuard};
use uuid::Uuid;

use crate::decode::output_limit;
use crate::job::{
    GUEST_HEADER, Payload, RENDER_GUEST_JOB, RENDER_JOB, ThumbnailsHandle, is_for_guests, kinds,
};

/// The most previews waiting to be made for one account, for all requests without an account
/// together, and on the whole server. The first cap is per account so that reaching it says
/// nothing about what others do.
const PER_ACCOUNT: i64 = 200;
const WITHOUT_ACCOUNT: i64 = 50;
/// How many of those may be small ones, so that a long list leaves room for an opened photo.
const SMALL_WITHOUT_ACCOUNT: i64 = 30;
const ON_SERVER: i64 = 1000;

/// One request at a time counts the waiting previews and queues another, so that the caps
/// above hold under a burst. Exact for one server process. Nothing waits for its turn while
/// it holds a database connection.
static QUEUEING: LazyLock<Arc<Mutex<()>>> = LazyLock::new(Arc::default);
/// Requests without an account stand in this line before that one, so that at most one of
/// them is ever ahead of a member.
static GUESTS: LazyLock<Arc<Mutex<()>>> = LazyLock::new(Arc::default);
/// A picture asked for within this time counts as on screen: a screen asks about a waiting
/// one again after [`Thumbnails`]' `Retry-After` of 3 seconds.
pub(crate) const FRESH: Duration = Duration::from_secs(5);
/// How long a request waits for its turn before it is told to ask again.
const TURN_WAIT: Duration = Duration::from_secs(5);

/// The files previews are made of: pictures, the first page of a PDF, and a frame of a video.
const MEDIA_TYPES: [&str; 14] = [
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/gif",
    "image/avif",
    "image/heic",
    "image/heif",
    "application/pdf",
    "video/mp4",
    "video/quicktime",
    "video/x-m4v",
    "video/3gpp",
    "video/webm",
    "video/x-matroska",
];

/// The [`Thumbnails`] service as one module sees it.
#[derive(Clone)]
pub struct ModuleThumbnails {
    store: BlobStore,
    module: &'static str,
    jobs: Arc<ModuleJobs>,
    /// The core's own blobs, under which offered previews are stored.
    blobs: Arc<dyn Blobs>,
    /// [`GUESTS`].
    pub(crate) guests: Arc<Mutex<()>>,
    /// [`QUEUEING`].
    pub(crate) queueing: Arc<Mutex<()>>,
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

/// `size` as the table names it.
fn column(size: ThumbnailSize) -> i32 {
    size.pixels().into()
}

/// `preview` without metadata and its size, when it is a WebP image small enough to keep
/// as the small preview.
fn offered(preview: &[u8]) -> Option<(Vec<u8>, (i32, i32))> {
    if preview.len() as u64 > output_limit(ThumbnailSize::Small) {
        return None;
    }
    let image = stube_image_size::webp::without_metadata(preview)?;
    let (width, height) = stube_image_size::size(&image)?;
    let largest = u32::from(ThumbnailSize::Small.pixels());
    if width > largest || height > largest {
        return None;
    }
    let size = (i32::try_from(width).ok()?, i32::try_from(height).ok()?);
    Some((image, size))
}

/// A request's place at the head of the lines: the guests' one, for a guest, and the shared
/// one.
type Turn = (Option<OwnedMutexGuard<()>>, OwnedMutexGuard<()>);

/// What became of a pending row.
enum Queued {
    /// A job is waiting or running.
    Waiting,
    /// No room for another pending preview.
    Capped,
    /// Its job ended without a preview; the row is marked failed.
    GivenUp,
    /// The caps decide, and they have not been counted in this request's turn.
    Uncounted,
}

impl ModuleThumbnails {
    /// The handle of module `module`.
    #[must_use]
    pub fn new(store: BlobStore, module: &'static str, authz: Arc<dyn Authz>) -> Self {
        // The kinds alone, to enqueue by; the core's contribution runs them.
        let mut registry = KindRegistry::default();
        for kind in kinds(&ThumbnailsHandle::default()) {
            registry.register(CORE_ID, kind);
        }
        let jobs = Arc::new(ModuleJobs::new(CORE_ID, Arc::new(registry)));
        let blobs = Arc::new(store.for_module(CORE_ID, authz));
        Self {
            store,
            module,
            jobs,
            blobs,
            guests: Arc::clone(&GUESTS),
            queueing: Arc::clone(&QUEUEING),
        }
    }

    async fn answer(
        &self,
        scope: &TxScope,
        owner: &GlobalId,
        hash: &BlobHash,
        media_type: &str,
        size: ThumbnailSize,
    ) -> Result<Thumbnail, BlobError> {
        if owner.module() != self.module {
            return Err(BlobError::ForeignOwner);
        }
        let (account, guest) = match scope.actor() {
            Actor::Principal(principal) => {
                let account = principal.account_id().map(|account| account.uuid());
                (account, account.is_none())
            }
            _ => (None, false),
        };
        // Before the row is read: a member may have had the picture made already.
        if guest && !self.for_guests(scope, owner, hash, size).await? {
            return Err(BlobError::NotFound);
        }
        // Whether the caps are reached, and this request's turn to queue.
        let mut counted: Option<(bool, Turn)> = None;
        let (tx, row) = loop {
            let mut tx = self.store.begin(scope).await?;
            if !self.store.referenced(&mut tx, hash, owner).await? {
                return Err(BlobError::NotFound);
            }
            if !MEDIA_TYPES.contains(&media_type) {
                return Ok(Thumbnail::Unavailable);
            }
            // A failure with a time is the server's, and is forgotten once that time passed.
            let row: Row = sqlx::query_as(
                "INSERT INTO core.thumbnails AS t \
                   (household_id, id, owner_module, owner_type, owner_id, source_hash, size, state, \
                    requested_by) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending', $8) \
                 ON CONFLICT (household_id, owner_module, owner_type, owner_id, source_hash, size) \
                 DO UPDATE SET asked_at = now(), \
                   state = CASE WHEN t.state = 'failed' AND t.retry_at <= now() THEN 'pending' \
                           ELSE t.state END, \
                   job_id = CASE WHEN t.state = 'failed' AND t.retry_at <= now() THEN NULL \
                            ELSE t.job_id END \
                 RETURNING id, state, thumb_hash, width, height, job_id",
            )
            .bind(tx.household())
            .bind(Uuid::now_v7())
            .bind(owner.module())
            .bind(owner.type_name())
            .bind(owner.uuid())
            .bind(hash.as_bytes().as_slice())
            .bind(column(size))
            .bind(account)
            .fetch_one(tx.conn())
            .await
            .map_err(backend)?;
            if row.state == "pending" {
                let full = counted.as_ref().map(|(full, _)| *full);
                let who = (account, guest);
                match self.queue(&mut tx, &row, who, size, full).await? {
                    Queued::Waiting => {}
                    // Over a cap: the transaction is dropped, so nothing is left behind.
                    Queued::Capped => return Ok(Thumbnail::Pending),
                    Queued::GivenUp => {
                        tx.commit().await.map_err(problem)?;
                        return Ok(Thumbnail::Unavailable);
                    }
                    // Starts over, so that no connection is held while waiting.
                    Queued::Uncounted => {
                        drop(tx);
                        let turn = async {
                            let line = if guest {
                                Some(Arc::clone(&self.guests).lock_owned().await)
                            } else {
                                None
                            };
                            (line, Arc::clone(&self.queueing).lock_owned().await)
                        };
                        let Ok(turn) = tokio::time::timeout(TURN_WAIT, turn).await else {
                            return Ok(Thumbnail::Pending);
                        };
                        counted = Some((self.full(account, size).await?, turn));
                        continue;
                    }
                }
            }
            break (tx, row);
        };
        tx.commit().await.map_err(problem)?;
        drop(counted);
        match row.state.as_str() {
            "ready" => self.ready(scope, &row).await,
            "failed" => Ok(Thumbnail::Unavailable),
            _ => Ok(Thumbnail::Pending),
        }
    }

    /// Whether a visitor without an account gets a picture of `size` of the content `hash` of
    /// `owner`, by its first bytes.
    async fn for_guests(
        &self,
        scope: &TxScope,
        owner: &GlobalId,
        hash: &BlobHash,
        size: ThumbnailSize,
    ) -> Result<bool, BlobError> {
        let mut tx = self.store.begin(scope).await?;
        let held = self.store.referenced(&mut tx, hash, owner).await?;
        tx.commit().await.map_err(problem)?;
        if !held {
            return Ok(false);
        }
        let first = ByteRange::Bounded {
            first: 0,
            last: GUEST_HEADER as u64 - 1,
        };
        let read = match self.store.read(scope, hash, first).await {
            // An empty file has no first byte.
            Err(BlobError::RangeNotSatisfiable { .. }) => return Ok(false),
            read => read?,
        };
        let chunks: Vec<Bytes> = read.body.try_collect().await.map_err(backend)?;
        Ok(is_for_guests(&chunks.concat(), size))
    }

    /// Stores `image` as the preview of the content `grant` names, unless the file has a
    /// row for it, made, waiting or failed, or no longer holds it.
    async fn keep_offered(
        &self,
        scope: &TxScope,
        grant: &ContentGrant,
        image: Vec<u8>,
        (width, height): (i32, i32),
    ) -> Result<(), BlobError> {
        let body = futures_util::stream::iter([Ok(Bytes::from(image))]);
        let (meta, receipt) = self
            .blobs
            .put(scope, Box::pin(body), None, Some("image/webp"))
            .await?;
        let (owner, hash) = (grant.object(), grant.hash());
        let mut tx = self.store.begin(scope).await?;
        // A release takes this row first, so the content cannot leave under the insert.
        sqlx::query("SELECT 1 FROM core.blobs WHERE household_id = $1 AND hash = $2 FOR UPDATE")
            .bind(tx.household())
            .bind(hash.as_bytes().as_slice())
            .execute(tx.conn())
            .await
            .map_err(backend)?;
        if !self.store.referenced(&mut tx, hash, owner).await? {
            return Ok(());
        }
        let id: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO core.thumbnails \
               (household_id, id, owner_module, owner_type, owner_id, source_hash, size, state, \
                thumb_hash, width, height) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'ready', $8, $9, $10) \
             ON CONFLICT (household_id, owner_module, owner_type, owner_id, source_hash, size) \
             DO NOTHING RETURNING id",
        )
        .bind(tx.household())
        .bind(Uuid::now_v7())
        .bind(owner.module())
        .bind(owner.type_name())
        .bind(owner.uuid())
        .bind(hash.as_bytes().as_slice())
        .bind(column(ThumbnailSize::Small))
        .bind(meta.hash.as_bytes().as_slice())
        .bind(width)
        .bind(height)
        .fetch_optional(tx.conn())
        .await
        .map_err(backend)?;
        let Some(id) = id else {
            return Ok(());
        };
        let preview = GlobalId::from_parts(CORE_ID, "thumbnail", id).map_err(backend)?;
        self.blobs
            .reference_scoped(&mut tx, scope, &meta.hash, &preview, &receipt, None)
            .await?;
        tx.commit().await.map_err(problem)
    }

    async fn take(
        &self,
        scope: &TxScope,
        grant: &ContentGrant,
        preview: Bytes,
    ) -> Result<(), BlobError> {
        if grant.module() != self.module {
            return Err(BlobError::ForeignOwner);
        }
        if matches!(scope.actor(), Actor::Principal(_)) || grant.household() != scope.household() {
            return Err(BlobError::NotFound);
        }
        let Some((image, size)) = offered(&preview) else {
            tracing::warn!(
                module = self.module,
                "an offered preview is no small WebP image"
            );
            return Ok(());
        };
        if self.store.backend().staging_available() == 0 {
            return Ok(());
        }
        // The job that read the content must not fail for a preview it can do without.
        if let Err(error) = self.keep_offered(scope, grant, image, size).await {
            tracing::warn!(%error, "keeping an offered preview failed");
        }
        Ok(())
    }

    /// Whether no further preview of `size` may wait for `account`, or for anyone without one.
    async fn full(&self, account: Option<Uuid>, size: ThumbnailSize) -> Result<bool, BlobError> {
        let mut tx = self.store.instance_tx().await?;
        let full = sqlx::query_scalar(
            "SELECT count(*) FILTER (WHERE t.requested_by IS NOT DISTINCT FROM $1) >= $2 \
               OR count(*) >= $3 \
               OR $4 AND count(*) FILTER (WHERE t.requested_by IS NULL AND t.size = $5) >= $6 \
             FROM core.thumbnails t JOIN core.jobs j ON j.id = t.job_id \
             WHERE t.state = 'pending' AND j.state IN ('scheduled', 'pending', 'running')",
        )
        .bind(account)
        .bind(if account.is_some() {
            PER_ACCOUNT
        } else {
            WITHOUT_ACCOUNT
        })
        .bind(ON_SERVER)
        .bind(account.is_none() && size == ThumbnailSize::Small)
        .bind(column(size))
        .bind(SMALL_WITHOUT_ACCOUNT)
        .fetch_one(tx.conn())
        .await
        .map_err(backend)?;
        tx.commit().await.map_err(backend)?;
        Ok(full)
    }

    /// Queues the render job of `row`, unless one is waiting or running. The upsert holds
    /// the row, so two requests cannot both queue one. A job that ended without finishing
    /// the row, as when the server died on every attempt, is the server's failure.
    async fn queue(
        &self,
        tx: &mut HouseholdTx,
        row: &Row,
        (account, guest): (Option<Uuid>, bool),
        size: ThumbnailSize,
        full: Option<bool>,
    ) -> Result<Queued, BlobError> {
        // `None` for a row never queued, and for a job cleaned up since.
        let job: Option<(bool, bool)> = sqlx::query_as(
            "SELECT state IN ('dead', 'cancelled'), \
                    kind = $2 AND state IN ('scheduled', 'pending') FROM core.jobs \
             WHERE id = $1 AND state IN ('scheduled', 'pending', 'running', 'dead', 'cancelled')",
        )
        .bind(row.job_id)
        .bind(RENDER_GUEST_JOB)
        .fetch_optional(tx.conn())
        .await
        .map_err(backend)?;
        match job {
            Some((false, for_a_guest)) => {
                if account.is_some() && for_a_guest {
                    match full {
                        None => return Ok(Queued::Uncounted),
                        Some(false) => self.take_over(tx, row, account).await?,
                        Some(true) => {}
                    }
                }
                return Ok(Queued::Waiting);
            }
            Some((true, _)) => {
                sqlx::query(
                    "UPDATE core.thumbnails SET state = 'failed', failure = 'job-ended', \
                       retry_at = now() + interval '24 hours', requested_by = NULL \
                     WHERE household_id = $1 AND id = $2",
                )
                .bind(tx.household())
                .bind(row.id)
                .execute(tx.conn())
                .await
                .map_err(backend)?;
                return Ok(Queued::GivenUp);
            }
            None => {}
        }
        // Uploads come first: nothing is queued or remembered on a full disk.
        if self.store.backend().staging_available() == 0 {
            return Err(BlobError::InsufficientStorage {
                scope: QuotaScope::Instance,
            });
        }
        match full {
            None => return Ok(Queued::Uncounted),
            Some(true) if guest && self.replace_unasked(tx, row, size).await? => {
                return Ok(Queued::Waiting);
            }
            Some(true) => return Ok(Queued::Capped),
            Some(false) => {}
        }
        let payload = serde_json::to_string(&Payload { thumbnail: row.id }).map_err(backend)?;
        let kind = if guest { RENDER_GUEST_JOB } else { RENDER_JOB };
        // No dedup key: jobs and rows change places, and the held row lets no second one in.
        let request = EnqueueRequest::new(kind, payload);
        let job = self.jobs.enqueue(tx, request).await.map_err(backend)?;
        sqlx::query(
            "UPDATE core.thumbnails SET job_id = $3, requested_by = $4 \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(tx.household())
        .bind(row.id)
        .bind(job.uuid())
        .bind(account)
        .execute(tx.conn())
        .await
        .map_err(backend)?;
        Ok(Queued::Waiting)
    }

    /// Gives `row`, which a guest asks for while a cap is reached, the place of the
    /// household's guest picture unasked longest, if one probably left the screen. It is
    /// queued again when somebody asks. A small picture only replaces a small one, which
    /// counts against both caps of guests.
    async fn replace_unasked(
        &self,
        tx: &mut HouseholdTx,
        row: &Row,
        size: ThumbnailSize,
    ) -> Result<bool, BlobError> {
        let stalest: Option<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT t.id, j.id FROM core.thumbnails t \
             JOIN core.jobs j ON j.household_id = t.household_id AND j.id = t.job_id \
             WHERE t.household_id = $1 AND t.state = 'pending' AND t.requested_by IS NULL \
               AND ($2 <> $3 OR t.size = $3) \
               AND t.asked_at < now() - make_interval(secs => $4) \
               AND j.kind = $5 AND j.state IN ('scheduled', 'pending') \
             ORDER BY t.asked_at LIMIT 1 FOR UPDATE OF t, j SKIP LOCKED",
        )
        .bind(tx.household())
        .bind(column(size))
        .bind(column(ThumbnailSize::Small))
        .bind(FRESH.as_secs_f64())
        .bind(RENDER_GUEST_JOB)
        .fetch_optional(tx.conn())
        .await
        .map_err(backend)?;
        let Some((stale, job)) = stalest else {
            return Ok(false);
        };
        sqlx::query("DELETE FROM core.thumbnails WHERE household_id = $1 AND id = $2")
            .bind(tx.household())
            .bind(stale)
            .execute(tx.conn())
            .await
            .map_err(backend)?;
        sqlx::query(
            "UPDATE core.thumbnails SET job_id = $3, requested_by = NULL \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(tx.household())
        .bind(row.id)
        .bind(job)
        .execute(tx.conn())
        .await
        .map_err(backend)?;
        Ok(true)
    }

    /// Moves a picture that waits for a guest to the members' line. The job stays the same
    /// one, and one that runs already is left alone, so the picture is made once.
    async fn take_over(
        &self,
        tx: &mut HouseholdTx,
        row: &Row,
        account: Option<Uuid>,
    ) -> Result<(), BlobError> {
        sqlx::query(
            "WITH moved AS ( \
               UPDATE core.jobs SET kind = $4, priority = 0, state = 'scheduled', \
                      updated_at = now() \
               WHERE household_id = $1 AND id = $2 AND kind = $3 \
                 AND state IN ('scheduled', 'pending') RETURNING id) \
             UPDATE core.thumbnails t SET requested_by = $5 FROM moved \
             WHERE t.household_id = $1 AND t.job_id = moved.id",
        )
        .bind(tx.household())
        .bind(row.job_id)
        .bind(RENDER_GUEST_JOB)
        .bind(RENDER_JOB)
        .bind(account)
        .execute(tx.conn())
        .await
        .map_err(backend)?;
        Ok(())
    }

    /// The preview of a ready row. One that is gone or cannot be read is made again, but
    /// not while the storage is away.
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
        let held = self.store.referenced(&mut tx, &hash, &owner).await?;
        tx.commit().await.map_err(problem)?;
        let data = if held {
            self.bytes(scope, &hash)
                .await
                .inspect_err(|error| tracing::warn!(%error, "a preview cannot be read"))
                .ok()
        } else {
            None
        };
        let Some(data) = data else {
            if self.store.check_storage().await.is_err() {
                return Ok(Thumbnail::Pending);
            }
            self.remake(scope, row.id, &owner).await?;
            return Ok(Thumbnail::Pending);
        };
        Ok(Thumbnail::Ready {
            hash,
            width: u32::try_from(width).map_err(backend)?,
            height: u32::try_from(height).map_err(backend)?,
            data,
        })
    }

    async fn bytes(&self, scope: &TxScope, hash: &BlobHash) -> Result<Bytes, BlobError> {
        let read = self.store.read(scope, hash, ByteRange::Full).await?;
        let chunks: Vec<Bytes> = read.body.try_collect().await.map_err(backend)?;
        Ok(Bytes::from(chunks.concat()))
    }

    /// Drops the image of row `id`; the next request queues it again.
    async fn remake(&self, scope: &TxScope, id: Uuid, owner: &GlobalId) -> Result<(), BlobError> {
        let mut tx = self.store.begin(scope).await?;
        self.store.release(&mut tx, owner).await?;
        sqlx::query(
            "UPDATE core.thumbnails SET state = 'pending', thumb_hash = NULL, width = NULL, \
               height = NULL, job_id = NULL \
             WHERE household_id = $1 AND id = $2 AND state = 'ready'",
        )
        .bind(tx.household())
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(backend)?;
        tx.commit().await.map_err(problem)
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
        self.request_sized(scope, owner, hash, media_type, ThumbnailSize::Small)
    }

    fn request_sized<'a>(
        &'a self,
        scope: &'a TxScope,
        owner: &'a GlobalId,
        hash: &'a BlobHash,
        media_type: &'a str,
        size: ThumbnailSize,
    ) -> BoxFuture<'a, Result<Thumbnail, BlobError>> {
        Box::pin(self.answer(scope, owner, hash, media_type, size))
    }

    fn offer<'a>(
        &'a self,
        scope: &'a TxScope,
        grant: &'a ContentGrant,
        preview: Bytes,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        Box::pin(self.take(scope, grant, preview))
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

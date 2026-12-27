use bytes::Bytes;
use futures_util::TryStreamExt as _;
use stube_blobs::store::BlobStore;
use stube_sdk::scope::{Actor, TxScope};
use stube_sdk::{
    BlobError, BlobHash, BoxFuture, ByteRange, CORE_ID, GlobalId, Problem, Thumbnail, Thumbnails,
};
use uuid::Uuid;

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
}

impl ModuleThumbnails {
    /// The handle of module `module`.
    #[must_use]
    pub const fn new(store: BlobStore, module: &'static str) -> Self {
        Self { store, module }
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
             RETURNING id, state, thumb_hash, width, height",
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
        tx.commit().await.map_err(problem)?;
        match row.state.as_str() {
            "ready" => self.ready(scope, &row).await,
            "failed" => Ok(Thumbnail::Unavailable),
            _ => Ok(Thumbnail::Pending),
        }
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

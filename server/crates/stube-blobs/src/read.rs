//! Reading a blob's bytes (design decision 6, "Read verification"): the stored row
//! decides whether the blob may be served, the requested range is resolved against the
//! stored size, and the object's bytes are streamed back.

use futures_util::StreamExt;
use object_store::{GetOptions, GetRange};
use stube_sdk::{BlobError, BlobHash, BlobMeta, BlobRead, ByteRange, ByteStream, TxScope};
use time::OffsetDateTime;

use crate::layout::object_key;
use crate::store::BlobStore;

/// A `core.blobs` row as the read needs it: size, sha-256, media type, creation time and
/// state.
type MetaRow = (i64, Vec<u8>, Option<String>, OffsetDateTime, String);

impl BlobStore {
    /// Reads the bytes `range` selects from `hash` in `scope`'s household (see
    /// [`stube_sdk::Blobs::read`]). The caller has already established that the caller
    /// may see the blob.
    ///
    /// # Errors
    ///
    /// [`BlobError::NotFound`] when there is no present blob `hash`;
    /// [`BlobError::Corrupted`] when it was marked corrupt or its object is gone;
    /// [`BlobError::RangeNotSatisfiable`] when `range` selects no byte.
    pub async fn read(
        &self,
        scope: &TxScope,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<BlobRead, BlobError> {
        let (meta, state) = self.read_meta(scope, hash).await?;
        match state.as_str() {
            "present" => {}
            "corrupt" => return Err(BlobError::Corrupted),
            _ => return Err(BlobError::NotFound),
        }
        let Some(bytes) = range.resolve(meta.size) else {
            return Err(BlobError::RangeNotSatisfiable { size: meta.size });
        };
        let body = self.stream(scope, hash, &bytes, meta.size).await?;
        Ok(BlobRead::new(meta, bytes, body))
    }

    /// The stored metadata of `hash` and its state.
    ///
    /// # Errors
    ///
    /// [`BlobError::NotFound`] when there is no row for `hash` in the household;
    /// [`BlobError::Backend`] when the database fails.
    pub async fn read_meta(
        &self,
        scope: &TxScope,
        hash: &BlobHash,
    ) -> Result<(BlobMeta, String), BlobError> {
        let mut tx = self.begin(scope).await?;
        let row: Option<MetaRow> = sqlx::query_as(
            "SELECT size, sha256, media_type, created_at, state FROM core.blobs \
             WHERE household_id = $1 AND hash = $2",
        )
        .bind(scope.household().uuid())
        .bind(hash.as_bytes().as_slice())
        .fetch_optional(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        tx.commit().await.map_err(crate::store::problem)?;
        let (size, sha256, media_type, created_at, state) = row.ok_or(BlobError::NotFound)?;
        let sha256 = <[u8; 32]>::try_from(sha256.as_slice())
            .map_err(|_| BlobError::Backend("stored sha256 is not 32 bytes".into()))?;
        Ok((
            BlobMeta::new(
                *hash,
                u64::try_from(size).unwrap_or(0),
                sha256,
                media_type,
                created_at,
            ),
            state,
        ))
    }

    /// The object's bytes in `bytes`, streamed from the backend.
    async fn stream(
        &self,
        scope: &TxScope,
        hash: &BlobHash,
        bytes: &std::ops::Range<u64>,
        size: u64,
    ) -> Result<ByteStream, BlobError> {
        let key = object_key(scope.household(), hash);
        let options = if *bytes == (0..size) {
            GetOptions::default()
        } else {
            GetOptions {
                range: Some(GetRange::Bounded(bytes.clone())),
                ..GetOptions::default()
            }
        };
        let object = self
            .backend()
            .store()
            .get_opts(&key, options)
            .await
            .map_err(|e| match e {
                // The row says present, so a gone object is a lost blob.
                object_store::Error::NotFound { .. } => BlobError::Corrupted,
                e => BlobError::Backend(e.to_string()),
            })?;
        Ok(Box::pin(object.into_stream().map(|chunk| {
            chunk.map_err(|e| std::io::Error::other(e.to_string()))
        })))
    }
}

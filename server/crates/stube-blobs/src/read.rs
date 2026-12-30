//! Reading a blob's bytes (design decision 6, "Read verification"): the stored row
//! decides whether the blob may be served, the requested range is resolved against the
//! stored size, and the object's bytes are streamed back.
//!
//! A full read hashes what it sends. It holds the last chunk back until the hash matches,
//! so a client never receives a complete body under a blob's `ETag` that is not that
//! blob; a mismatch aborts the stream, marks the row `corrupt` and publishes
//! `dev.stube.core.blob.corrupted`. Range reads are not verified, because a range says
//! nothing about the rest of the blob; scrub covers them.

use futures_util::StreamExt;
use object_store::{GetOptions, GetRange, ObjectStoreExt as _};
use stube_sdk::{BlobError, BlobHash, BlobMeta, BlobRead, ByteRange, ByteStream, TxScope};
use time::OffsetDateTime;

use crate::layout::object_key;
use crate::store::BlobStore;

/// A `core.blobs` row as the read needs it: size, sha-256, media type, creation time and
/// state.
type MetaRow = (
    i64,
    Vec<u8>,
    Option<String>,
    OffsetDateTime,
    String,
    Option<OffsetDateTime>,
);

impl BlobStore {
    /// Reads the bytes `range` selects from `hash` in `scope`'s household (see
    /// [`stube_sdk::Blobs::read`]). The caller has already established that the caller
    /// may see the blob.
    ///
    /// # Errors
    ///
    /// [`BlobError::NotFound`] when there is no present blob `hash`;
    /// [`BlobError::Corrupted`] when it was marked corrupt or its object is gone;
    /// [`BlobError::Backend`] when the storage is away or cannot be read;
    /// [`BlobError::RangeNotSatisfiable`] when `range` selects no byte.
    pub async fn read(
        &self,
        scope: &TxScope,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<BlobRead, BlobError> {
        let (meta, state, verified_at) = self.read_meta(scope, hash).await?;
        match state.as_str() {
            "present" => {}
            "corrupt" => return Err(BlobError::Corrupted),
            _ => return Err(BlobError::NotFound),
        }
        let Some(bytes) = range.resolve(meta.size) else {
            return Err(BlobError::RangeNotSatisfiable { size: meta.size });
        };
        let object = self.object(scope, hash, &bytes, meta.size).await?;
        let body = if bytes == (0..meta.size) {
            let store = self.clone();
            let household = scope.household();
            let blob = *hash;
            verified(object, blob, meta.size, move || {
                let store = store.clone();
                Box::pin(async move {
                    if let Err(error) = store.corrupt(household, &blob, verified_at).await {
                        tracing::warn!(%household, %blob, %error, "could not mark a blob corrupt");
                    }
                })
            })
        } else {
            object
        };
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
    ) -> Result<(BlobMeta, String, Option<OffsetDateTime>), BlobError> {
        let mut tx = self.begin(scope).await?;
        let result = Self::metadata_in(&mut tx, hash).await?;
        tx.commit().await.map_err(crate::store::problem)?;
        Ok(result)
    }

    pub(crate) async fn metadata_in(
        tx: &mut stube_sdk::HouseholdTx,
        hash: &BlobHash,
    ) -> Result<(BlobMeta, String, Option<OffsetDateTime>), BlobError> {
        let row: Option<MetaRow> = sqlx::query_as(
            "SELECT size, sha256, media_type, created_at, state, last_verified_at \
             FROM core.blobs WHERE household_id = $1 AND hash = $2",
        )
        .bind(tx.household().uuid())
        .bind(hash.as_bytes().as_slice())
        .fetch_optional(tx.conn())
        .await
        .map_err(crate::usage::backend)?;
        let (size, sha256, media_type, created_at, state, verified_at) =
            row.ok_or(BlobError::NotFound)?;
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
            verified_at,
        ))
    }

    /// The object's bytes in `bytes`, streamed from the backend.
    async fn object(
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
        let object = match self.backend().store().get_opts(&key, options).await {
            Ok(object) => object,
            // The row says present, so the blob is lost, unless the whole storage is away.
            Err(object_store::Error::NotFound { .. }) => {
                self.confirm_lost(&key).await?;
                return Err(BlobError::Corrupted);
            }
            Err(e) => return Err(BlobError::Backend(e.to_string())),
        };
        Ok(Box::pin(object.into_stream().map(|chunk| {
            chunk.map_err(|e| std::io::Error::other(e.to_string()))
        })))
    }
}

impl BlobStore {
    /// Whether the stored object of `hash` is still `size` bytes long and hashes to
    /// `hash`; for re-checking under the blob's lock before marking it corrupt.
    pub(crate) async fn object_matches(
        &self,
        household: stube_sdk::HouseholdId,
        hash: &BlobHash,
        size: u64,
    ) -> Result<bool, BlobError> {
        let store = self.backend().store();
        let key = object_key(household, hash);
        let mut hasher = blake3::Hasher::new();
        let mut read = 0u64;
        let mut object = match store.get(&key).await {
            Ok(object) => object.into_stream(),
            Err(object_store::Error::NotFound { .. }) => {
                self.confirm_lost(&key).await?;
                return Ok(false);
            }
            Err(e) => return Err(BlobError::Backend(e.to_string())),
        };
        while let Some(chunk) = object.next().await {
            let chunk = chunk.map_err(|e| BlobError::Backend(e.to_string()))?;
            read = read.saturating_add(chunk.len() as u64);
            if read > size {
                return Ok(false);
            }
            hasher.update(&chunk);
        }
        Ok(read == size && hasher.finalize().as_bytes() == hash.as_bytes())
    }
}

/// `source`, hashed as it is sent, with its last chunk held back until the hash matches
/// `hash`; a mismatch passes `corrupt` an error instead of that chunk.
fn verified(
    source: ByteStream,
    hash: BlobHash,
    size: u64,
    corrupt: impl Fn() -> stube_sdk::BoxFuture<'static, ()> + Send + 'static,
) -> ByteStream {
    struct State<C> {
        hasher: blake3::Hasher,
        held: Option<bytes::Bytes>,
        read: u64,
        done: bool,
        corrupt: C,
    }
    let state = State {
        hasher: blake3::Hasher::new(),
        held: None,
        read: 0,
        done: false,
        corrupt,
    };
    let stream = futures_util::stream::unfold(
        (source, state, hash, size),
        |(mut source, mut state, hash, size)| async move {
            if state.done {
                return None;
            }
            loop {
                match source.next().await {
                    Some(Ok(chunk)) => {
                        // An empty frame says nothing and must not release the chunk
                        // before it.
                        if chunk.is_empty() {
                            continue;
                        }
                        state.hasher.update(&chunk);
                        state.read = state.read.saturating_add(chunk.len() as u64);
                        // A longer object would fill the advertised `Content-Length` with
                        // bytes that are not the blob, so it aborts before any more go out.
                        if state.read > size {
                            state.done = true;
                            (state.corrupt)().await;
                            return Some((
                                Err(std::io::Error::other(
                                    "the stored blob does not match its hash",
                                )),
                                (source, state, hash, size),
                            ));
                        }
                        // The newest chunk is held; the one before it is safe to send.
                        if let Some(previous) = state.held.replace(chunk) {
                            return Some((Ok(previous), (source, state, hash, size)));
                        }
                    }
                    Some(Err(error)) => {
                        state.done = true;
                        return Some((Err(error), (source, state, hash, size)));
                    }
                    None => {
                        state.done = true;
                        let matches = state.read == size
                            && state.hasher.finalize().as_bytes() == hash.as_bytes();
                        if !matches {
                            (state.corrupt)().await;
                            return Some((
                                Err(std::io::Error::other(
                                    "the stored blob does not match its hash",
                                )),
                                (source, state, hash, size),
                            ));
                        }
                        return state
                            .held
                            .take()
                            .map(|last| (Ok(last), (source, state, hash, size)));
                    }
                }
            }
        },
    );
    // Response compression polls past the end, where a bare `unfold` panics.
    Box::pin(stream.fuse())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// A source of `chunks` chunks of `size` bytes that counts what it has produced.
    fn counting(chunks: usize, size: usize, produced: Arc<AtomicUsize>) -> ByteStream {
        Box::pin(futures_util::stream::iter((0..chunks).map(move |_| {
            produced.fetch_add(1, Ordering::SeqCst);
            Ok(bytes::Bytes::from(vec![7; size]))
        })))
    }

    /// Response compression polls a body again after it has ended.
    #[tokio::test]
    async fn a_read_polled_after_its_end_stays_ended() {
        let content: Vec<u8> = vec![7; 64];
        let hash = BlobHash::from_bytes(*blake3::hash(&content).as_bytes());
        let source = counting(4, 16, Arc::new(AtomicUsize::new(0)));
        let mut body = verified(source, hash, 64, || Box::pin(async {}));
        while body.next().await.is_some() {}
        assert!(body.next().await.is_none());
    }

    #[tokio::test]
    async fn a_slow_reader_keeps_the_read_ahead_to_one_chunk() {
        let content: Vec<u8> = (0..64).map(|_| 7).collect();
        let hash = BlobHash::from_bytes(*blake3::hash(&content).as_bytes());
        let produced = Arc::new(AtomicUsize::new(0));
        let mut body = verified(counting(4, 16, Arc::clone(&produced)), hash, 64, || {
            Box::pin(async {})
        });

        // One chunk out means at most one chunk was read ahead of the reader.
        let first = body.next().await.unwrap().unwrap();
        assert_eq!(first.len(), 16);
        assert!(
            produced.load(Ordering::SeqCst) <= 2,
            "read {} chunks ahead",
            produced.load(Ordering::SeqCst)
        );
        drop(body);
    }

    #[tokio::test]
    async fn an_empty_frame_does_not_release_the_last_chunk() {
        let content = [7u8; 16];
        let mut altered = content;
        altered[0] = 8;
        let hash = BlobHash::from_bytes(*blake3::hash(&content).as_bytes());
        // One altered chunk, then the empty frame a backend may append.
        let source: ByteStream = Box::pin(futures_util::stream::iter([
            Ok(bytes::Bytes::from(altered.to_vec())),
            Ok(bytes::Bytes::new()),
        ]));
        let mut body = verified(source, hash, 16, || Box::pin(async {}));

        assert!(
            body.next().await.unwrap().is_err(),
            "the altered chunk went out before the hash check"
        );
    }

    #[tokio::test]
    async fn an_oversized_object_never_completes_the_body() {
        let content = [7u8; 16];
        let hash = BlobHash::from_bytes(*blake3::hash(&content).as_bytes());
        // The right 16 bytes followed by one more: the advertised length would be filled
        // by a body that is not the blob.
        let source: ByteStream = Box::pin(futures_util::stream::iter([
            Ok(bytes::Bytes::from_static(&[7u8; 16])),
            Ok(bytes::Bytes::from_static(&[7u8; 1])),
        ]));
        let mut body = verified(source, hash, 16, || Box::pin(async {}));

        assert!(body.next().await.unwrap().is_err());
    }

    #[tokio::test]
    async fn a_full_read_with_the_right_hash_sends_every_byte() {
        let produced = Arc::new(AtomicUsize::new(0));
        let content = [7u8; 64];
        let hash = BlobHash::from_bytes(*blake3::hash(&content).as_bytes());
        let mut body = verified(counting(4, 16, Arc::clone(&produced)), hash, 64, || {
            Box::pin(async {})
        });

        let mut sent = Vec::new();
        while let Some(chunk) = body.next().await {
            sent.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(sent, content);
    }
}

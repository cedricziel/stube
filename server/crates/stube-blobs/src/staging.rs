//! Staging: every blob is streamed to a local file and hashed as it arrives before it is
//! published (design decision 5, step 1).
//!
//! Each chunk is written before the next one is read, which gives backpressure: the
//! writer holds at most one incoming chunk (a 64 KiB frame from the HTTP layer), so a
//! slow disk slows the sender instead of growing a buffer.

use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use sha2::Digest;
use stube_sdk::{BlobHash, ByteStream, HouseholdId};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

/// Why staging failed.
#[derive(Debug, thiserror::Error)]
pub enum StageError {
    /// The content grew past `max` bytes; the staged file is left at that size or less.
    #[error("the content is larger than {max} bytes")]
    TooLarge {
        /// The largest size accepted.
        max: u64,
    },
    /// The body stream failed (the client went away).
    #[error("reading the body: {0}")]
    Body(#[source] std::io::Error),
    /// The staging disk failed.
    #[error("writing the staging file: {0}")]
    Disk(#[source] std::io::Error),
}

/// The digests of staged content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Digests {
    /// The BLAKE3 hash, which names the blob.
    pub blake3: BlobHash,
    /// The SHA-256, for `Repr-Digest`.
    pub sha256: [u8; 32],
}

/// The staging file of upload `upload` in `household`: `<dir>/<household>/<upload>.part`.
#[must_use]
pub fn staging_path(dir: &Path, household: HouseholdId, upload: Uuid) -> PathBuf {
    dir.join(household.uuid().to_string())
        .join(format!("{upload}.part"))
}

/// A staging file being written, with the running digests of what it holds.
#[derive(Debug)]
pub struct StagedWriter {
    path: PathBuf,
    file: tokio::fs::File,
    len: u64,
    blake3: blake3::Hasher,
    sha256: sha2::Sha256,
}

impl StagedWriter {
    /// Creates (or empties) the staging file at `path`, and its directory.
    ///
    /// # Errors
    ///
    /// [`StageError::Disk`] when the file cannot be created.
    pub async fn create(path: PathBuf) -> Result<Self, StageError> {
        if let Some(dir) = path.parent() {
            tokio::fs::create_dir_all(dir)
                .await
                .map_err(StageError::Disk)?;
        }
        let file = tokio::fs::File::create(&path)
            .await
            .map_err(StageError::Disk)?;
        Ok(Self::new(path, file))
    }

    /// Module puts have no upload row. Keep the returned descriptor alive through
    /// publication, even after the writer has finished and closed its copy.
    pub(crate) async fn create_for_put(path: PathBuf) -> Result<(Self, std::fs::File), StageError> {
        use std::os::unix::fs::MetadataExt as _;

        tokio::task::spawn_blocking(move || {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            loop {
                let file = std::fs::File::create_new(&path)?;
                file.lock()?;
                // With zero grace a sweep can win between creation and locking.
                // Retry before polling the stream if it already unlinked the file.
                if file.metadata()?.nlink() != 0 {
                    let writer = Self::new(path, tokio::fs::File::from_std(file.try_clone()?));
                    return Ok((writer, file));
                }
            }
        })
        .await
        .map_err(|e| StageError::Disk(std::io::Error::other(e)))?
        .map_err(StageError::Disk)
    }

    fn new(path: PathBuf, file: tokio::fs::File) -> Self {
        Self {
            path,
            file,
            len: 0,
            blake3: blake3::Hasher::new(),
            sha256: sha2::Sha256::new(),
        }
    }

    /// Appends `body`, hashing it, until it ends; returns the bytes appended. With `max`,
    /// fails once the file would grow past `max` bytes in total.
    ///
    /// # Errors
    ///
    /// [`StageError`] when the body, the disk or the limit fails; the bytes written so far
    /// stay staged and hashed.
    pub async fn append(
        &mut self,
        mut body: ByteStream,
        max: Option<u64>,
    ) -> Result<u64, StageError> {
        let start = self.len;
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(StageError::Body)?;
            if let Some(max) = max
                && self.len.saturating_add(chunk.len() as u64) > max
            {
                return Err(StageError::TooLarge { max });
            }
            self.write(&chunk).await?;
        }
        Ok(self.len - start)
    }

    /// Appends one chunk, hashing it.
    ///
    /// # Errors
    ///
    /// [`StageError::Disk`] when the disk fails.
    pub async fn write(&mut self, chunk: &[u8]) -> Result<(), StageError> {
        self.file.write_all(chunk).await.map_err(StageError::Disk)?;
        self.blake3.update(chunk);
        self.sha256.update(chunk);
        self.len += chunk.len() as u64;
        Ok(())
    }

    /// Flushes and `fsync`s the file, so the bytes staged so far survive a crash.
    ///
    /// # Errors
    ///
    /// [`StageError::Disk`] when the disk fails.
    pub async fn sync(&mut self) -> Result<(), StageError> {
        self.file.flush().await.map_err(StageError::Disk)?;
        self.file.sync_all().await.map_err(StageError::Disk)
    }

    /// The bytes staged so far.
    #[must_use]
    pub const fn len(&self) -> u64 {
        self.len
    }

    /// Whether nothing is staged yet.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The digests of the bytes staged so far.
    #[must_use]
    pub fn digests(&self) -> Digests {
        Digests {
            blake3: BlobHash::from_bytes(*self.blake3.finalize().as_bytes()),
            sha256: self.sha256.clone().finalize().into(),
        }
    }

    /// Syncs the file and closes it, returning the staged content.
    ///
    /// # Errors
    ///
    /// [`StageError::Disk`] when the disk fails.
    pub async fn finish(mut self) -> Result<Staged, StageError> {
        self.sync().await?;
        Ok(Staged {
            digests: self.digests(),
            len: self.len,
            path: self.path,
        })
    }
}

/// Content staged on local disk, ready to commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Staged {
    /// The staging file.
    pub path: PathBuf,
    /// Its size.
    pub len: u64,
    /// Its digests.
    pub digests: Digests,
}

/// The staged file at `path`, hashed from scratch: an upload resumed after a restart has
/// no running hashers, only its bytes.
///
/// # Errors
///
/// [`StageError::Disk`] when the file cannot be read.
pub async fn staged_file(path: PathBuf) -> Result<Staged, StageError> {
    let mut file = tokio::fs::File::open(&path)
        .await
        .map_err(StageError::Disk)?;
    let mut blake3 = blake3::Hasher::new();
    let mut sha256 = sha2::Sha256::new();
    let mut len = 0u64;
    let mut buffer = vec![0; 1024 * 1024];
    loop {
        let n = tokio::io::AsyncReadExt::read(&mut file, &mut buffer)
            .await
            .map_err(StageError::Disk)?;
        if n == 0 {
            break;
        }
        blake3.update(&buffer[..n]);
        sha256.update(&buffer[..n]);
        len = len.saturating_add(n as u64);
    }
    Ok(Staged {
        path,
        len,
        digests: Digests {
            blake3: BlobHash::from_bytes(*blake3.finalize().as_bytes()),
            sha256: sha256.finalize().into(),
        },
    })
}

impl Staged {
    /// Deletes the staging file; a file already gone is not an error.
    ///
    /// # Errors
    ///
    /// [`StageError::Disk`] when the file cannot be removed.
    pub async fn remove(&self) -> Result<(), StageError> {
        match tokio::fs::remove_file(&self.path).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(StageError::Disk(e)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    /// The frame size the HTTP layer delivers.
    const FRAME: usize = 64 * 1024;

    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use bytes::Bytes;

    use super::*;

    /// Deterministic, incompressible-looking test content.
    fn content(len: usize) -> Vec<u8> {
        let mut state = 0x9e37_79b9_u32;
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state.to_le_bytes()[0]
            })
            .collect()
    }

    fn chunks(data: &[u8], size: usize) -> ByteStream {
        let chunks: Vec<Result<Bytes, std::io::Error>> = data
            .chunks(size)
            .map(|c| Ok(Bytes::copy_from_slice(c)))
            .collect();
        Box::pin(futures_util::stream::iter(chunks))
    }

    #[tokio::test]
    async fn staged_write_hashes_match_reference_implementations() {
        let dir = tempfile::tempdir().unwrap();
        let data = content(3 * FRAME + 17);
        let path = staging_path(dir.path(), HouseholdId::new(), Uuid::now_v7());

        let mut writer = StagedWriter::create(path.clone()).await.unwrap();
        // Two appends, as two upload requests would.
        assert_eq!(
            writer
                .append(chunks(&data[..1000], 333), None)
                .await
                .unwrap(),
            1000
        );
        writer
            .append(chunks(&data[1000..], 70_000), None)
            .await
            .unwrap();
        let staged = writer.finish().await.unwrap();

        assert_eq!(staged.len, data.len() as u64);
        assert_eq!(
            staged.digests.blake3,
            BlobHash::from_bytes(*blake3::hash(&data).as_bytes())
        );
        assert_eq!(
            staged.digests.sha256,
            <[u8; 32]>::from(sha2::Sha256::digest(&data))
        );
        assert_eq!(tokio::fs::read(&path).await.unwrap(), data);
    }

    #[tokio::test]
    async fn staged_write_rejects_content_past_max() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.part");
        let mut writer = StagedWriter::create(path).await.unwrap();

        let error = writer
            .append(chunks(&content(100), 10), Some(55))
            .await
            .unwrap_err();

        assert!(matches!(error, StageError::TooLarge { max: 55 }), "{error}");
        assert_eq!(writer.len(), 50);
    }

    #[tokio::test]
    async fn staged_write_never_buffers_more_than_1_mib() {
        const LIMIT: u64 = 1024 * 1024;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.part");
        let data = Arc::new(content(16 * 1024 * 1024));
        let yielded = Arc::new(AtomicU64::new(0));
        let worst = Arc::new(AtomicU64::new(0));

        // Before yielding each chunk, compare what the writer has pulled from the body
        // with what has reached the file: the difference is what it holds in memory.
        let body: ByteStream = {
            let (data, yielded, worst, path) = (
                Arc::clone(&data),
                Arc::clone(&yielded),
                Arc::clone(&worst),
                path.clone(),
            );
            Box::pin(futures_util::stream::unfold(0_usize, move |at| {
                let (data, yielded, worst, path) = (
                    Arc::clone(&data),
                    Arc::clone(&yielded),
                    Arc::clone(&worst),
                    path.clone(),
                );
                async move {
                    if at >= data.len() {
                        return None;
                    }
                    let on_disk = tokio::fs::metadata(&path).await.map_or(0, |m| m.len());
                    let held = yielded.load(Ordering::SeqCst).saturating_sub(on_disk);
                    worst.fetch_max(held, Ordering::SeqCst);
                    let end = (at + FRAME).min(data.len());
                    yielded.fetch_add((end - at) as u64, Ordering::SeqCst);
                    Some((Ok(Bytes::copy_from_slice(&data[at..end])), end))
                }
            }))
        };

        let mut writer = StagedWriter::create(path).await.unwrap();
        writer.append(body, None).await.unwrap();
        writer.finish().await.unwrap();

        let worst = worst.load(Ordering::SeqCst);
        assert!(worst <= LIMIT, "held {worst} bytes");
    }
}

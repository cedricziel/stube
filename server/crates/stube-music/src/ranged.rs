//! `std::io::Read + Seek` over the content service (music design D3): tag parsers such as
//! `lofty` walk a file's structure with seeks, so this adapter fetches 256 KiB blocks on
//! demand and caches the last few, reading the head and tail of a file instead of all of
//! it. It makes at most [`MAX_READS`] range reads per file.
//!
//! [`RangedSource::open`] must run inside a Tokio runtime; [`Read`] and [`Seek`] block on
//! that runtime, so call them from a blocking task (the tag job runs the parse in
//! `spawn_blocking`).

use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::io::{self, Read, Seek, SeekFrom};
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt as _;
use stube_sdk::blobs::{ByteRange, RANGE_NOT_SATISFIABLE};
use stube_sdk::{CoreProblem, GlobalId, ModuleCtx, Problem, TxScope};
use tokio::runtime::Handle;

/// The size of the blocks the adapter reads and caches.
pub const BLOCK_SIZE: u64 = 256 * 1024;

/// The most range reads one source makes before it fails.
pub const MAX_READS: u32 = 64;

/// How many fetched blocks stay cached.
const BLOCK_CACHE_BLOCKS: u64 = 16;

/// Maximum time one content-service read or body chunk may block a parser thread.
const RANGE_READ_TIMEOUT: Duration = Duration::from_secs(5);

/// The error a source returns once it reached [`MAX_READS`].
const CAP_EXCEEDED: &str = "too many range reads";

/// A [`Problem`] carried as an [`io::Error`]'s source, so a caller can tell an offline
/// mount from a corrupt file.
#[derive(Debug)]
struct ProblemError(Problem);

impl fmt::Display for ProblemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.title())
    }
}

impl std::error::Error for ProblemError {}

/// The content-service problem `error` carries, if it came from a read.
#[must_use]
pub fn problem(error: &io::Error) -> Option<&Problem> {
    error
        .get_ref()?
        .downcast_ref::<ProblemError>()
        .map(|e| &e.0)
}

fn io_error(problem: Problem) -> io::Error {
    let kind = match problem.type_uri() {
        uri if uri == CoreProblem::NotFound.type_uri() => io::ErrorKind::NotFound,
        _ => io::ErrorKind::Other,
    };
    io::Error::new(kind, ProblemError(problem))
}

/// A seekable view of one file's content, fetched in [`BLOCK_SIZE`] blocks.
#[derive(Debug)]
pub struct RangedSource {
    ctx: ModuleCtx,
    scope: TxScope,
    file: GlobalId,
    handle: Handle,
    size: u64,
    etag: String,
    /// Whether Files keeps the content itself, and not a mounted folder.
    stored: bool,
    position: u64,
    blocks: BTreeMap<u64, Bytes>,
    /// Blocks in fetch order, for eviction.
    order: Vec<u64>,
    reads: u32,
}

impl RangedSource {
    /// Opens `file` for `scope`, fetching its first block.
    ///
    /// # Errors
    ///
    /// The content service's problem, as an [`io::Error`]: `not-found`, `forbidden`,
    /// [`crate::content::SOURCE_UNAVAILABLE`] and so on. Call [`problem`] to tell them
    /// apart.
    ///
    /// # Panics
    ///
    /// Outside a Tokio runtime ([`Handle::current`]). [`Read`] and [`Seek`] block on that
    /// runtime and must not be called from an async context.
    pub async fn open(ctx: ModuleCtx, scope: TxScope, file: GlobalId) -> io::Result<Self> {
        let mut source = Self {
            ctx,
            scope,
            file,
            handle: Handle::current(),
            size: 0,
            etag: String::new(),
            stored: false,
            position: 0,
            blocks: BTreeMap::new(),
            order: Vec::new(),
            reads: 0,
        };
        let probe = ByteRange::Bounded {
            first: 0,
            last: BLOCK_SIZE - 1,
        };
        match crate::content::read(&source.ctx, &source.scope, &source.file, probe).await {
            Ok(read) => {
                source.size = read.meta.size;
                source.etag.clone_from(&read.meta.etag);
                source.stored = read.meta.hash.is_some();
                source.reads = 1;
                source.store(0, body(read).await?);
            }
            // An empty file: the first byte does not exist.
            Err(problem) if problem.type_uri() == RANGE_NOT_SATISFIABLE => source.reads = 1,
            Err(problem) => return Err(io_error(problem)),
        }
        Ok(source)
    }

    /// The file's size in bytes.
    #[must_use]
    pub const fn size(&self) -> u64 {
        self.size
    }

    /// The content validator the file's bytes are keyed on.
    ///
    /// It is read when the file is opened, so a file replaced mid-parse can mix blocks; a
    /// caller that needs a stable version revalidates with this etag and reopens. An empty
    /// file has no validator and reports `""`, which callers must not key a cache on.
    #[must_use]
    pub fn etag(&self) -> &str {
        &self.etag
    }

    /// Whether Files keeps the content itself: only then does it name a hash.
    #[must_use]
    pub const fn stored(&self) -> bool {
        self.stored
    }

    /// How many range reads the source made so far.
    #[must_use]
    pub const fn range_reads(&self) -> u32 {
        self.reads
    }

    /// Fetches blocks `first..=last` in one range read.
    fn fetch(&mut self, first: u64, last: u64) -> io::Result<()> {
        if self.reads >= MAX_READS {
            return Err(io::Error::new(io::ErrorKind::InvalidData, CAP_EXCEEDED));
        }
        self.reads += 1;
        let start = first * BLOCK_SIZE;
        let end = self.size.min((last + 1) * BLOCK_SIZE);
        let range = ByteRange::Bounded {
            first: start,
            last: end - 1,
        };
        let handle = self.handle.clone();
        let read = block_on_timeout(
            &handle,
            crate::content::read(&self.ctx, &self.scope, &self.file, range),
            RANGE_READ_TIMEOUT,
        )?
        .map_err(io_error)?;
        if read.meta.etag != self.etag {
            return Err(io::Error::other("source changed during ranged read"));
        }
        let mut stream = read.body;
        let expected = usize::try_from(end - start).unwrap_or(usize::MAX);
        let mut bytes = Vec::with_capacity(expected);
        while let Some(chunk) = block_on_timeout(&handle, stream.next(), RANGE_READ_TIMEOUT)? {
            let chunk = chunk?;
            bytes.extend_from_slice(&chunk);
        }
        if bytes.len() != expected {
            return Err(io::Error::other(format!(
                "the source returned {} bytes for a {expected}-byte read",
                bytes.len()
            )));
        }
        let chunks = bytes.chunks(usize::try_from(BLOCK_SIZE).unwrap_or(usize::MAX));
        for (block, chunk) in (first..).zip(chunks) {
            self.store(block, Bytes::copy_from_slice(chunk));
        }
        Ok(())
    }

    fn store(&mut self, block: u64, bytes: Bytes) {
        if self.blocks.insert(block, bytes).is_none() {
            self.order.push(block);
        }
        while self.order.len() > usize::try_from(BLOCK_CACHE_BLOCKS).unwrap_or(usize::MAX) {
            let oldest = self.order.remove(0);
            self.blocks.remove(&oldest);
        }
    }
}

fn block_on_timeout<F: Future>(
    handle: &Handle,
    future: F,
    timeout: Duration,
) -> io::Result<F::Output> {
    handle.block_on(async {
        tokio::time::timeout(timeout, future)
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "content read timed out"))
    })
}

impl Read for RangedSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.position >= self.size || buf.is_empty() {
            return Ok(0);
        }
        let end = (self.position + buf.len() as u64).min(self.size);
        let last_needed = (end - 1) / BLOCK_SIZE;
        let mut written = 0;
        let mut position = self.position;
        while position < end {
            let block = position / BLOCK_SIZE;
            if !self.blocks.contains_key(&block) {
                // Fetch a run no longer than the cache, so the block just fetched is still
                // cached when the copy below reaches it.
                let run_end = last_needed.min(block + BLOCK_CACHE_BLOCKS - 1);
                self.fetch(block, run_end)?;
            }
            let offset = usize::try_from(position % BLOCK_SIZE).unwrap_or(0);
            let bytes = self
                .blocks
                .get(&block)
                .ok_or_else(|| io::Error::other("the source lost a fetched block"))?;
            let take = bytes
                .len()
                .saturating_sub(offset)
                .min(usize::try_from(end - position).unwrap_or(0));
            if take == 0 {
                return Err(io::Error::other("the source returned a short block"));
            }
            buf[written..written + take].copy_from_slice(&bytes[offset..offset + take]);
            written += take;
            position += take as u64;
        }
        self.position = position;
        Ok(written)
    }
}

impl Seek for RangedSource {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let (base, offset) = match from {
            SeekFrom::Start(offset) => (0, i128::from(offset)),
            SeekFrom::Current(offset) => (i128::from(self.position), i128::from(offset)),
            SeekFrom::End(offset) => (i128::from(self.size), i128::from(offset)),
        };
        let position = base + offset;
        if position < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "cannot seek before the start",
            ));
        }
        self.position = u64::try_from(position).unwrap_or(u64::MAX);
        Ok(self.position)
    }
}

/// Collects a read's body.
async fn body(read: stube_sdk::content::ContentRead) -> io::Result<Bytes> {
    let mut stream = read.body;
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(&chunk?);
    }
    Ok(Bytes::from(bytes))
}

#[cfg(test)]
mod tests {
    use std::io::ErrorKind;

    use super::block_on_timeout;
    use tokio::runtime::Handle;

    #[tokio::test(flavor = "multi_thread")]
    async fn stalled_content_read_expires() {
        let handle = Handle::current();
        let error = tokio::task::spawn_blocking(move || {
            block_on_timeout(
                &handle,
                tokio::time::sleep(std::time::Duration::from_millis(50)),
                std::time::Duration::from_millis(5),
            )
            .unwrap_err()
        })
        .await
        .unwrap();

        assert_eq!(error.kind(), ErrorKind::TimedOut);
    }
}

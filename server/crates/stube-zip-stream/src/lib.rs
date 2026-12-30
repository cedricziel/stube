//! A ZIP archive of stored entries, streamed to a client as it is written.
//!
//! The archive is the plain kind unless it has to be ZIP64: only a size, an offset or a count that
//! does not fit 32 (or 16) bits gets a ZIP64 field, so macOS's own unpacker and `unzip` read the
//! archives of small files, and entries carry Unix modes (files 0644, folders 0755) and their
//! modification time in UTC, which the DOS time of ZIP cannot say.
//!
//! A producer writes entries into a small pipe; the reader side is a byte stream for an HTTP
//! body. Nothing is kept on disk, memory is one buffer, and the producer stops when the client
//! goes away. A producer that fails ends the stream with an error, so a truncated archive never
//! looks complete. The helper knows nothing about who may read what: callers check that before
//! each entry.

mod archive;
mod numbering;

use std::io;

use bytes::Bytes;
use futures_util::Stream;
use time::OffsetDateTime;
use tokio::io::{AsyncReadExt, AsyncWrite, DuplexStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

pub use archive::Archive;
pub use numbering::{Names, safe_component, skipped_report_path};

/// The writer a producer gets.
pub type Writer = Archive<DuplexStream>;

const PIPE: usize = 64 * 1024;

/// Aborts the producer when the stream is dropped, because the client left.
struct ProducerGuard(JoinHandle<()>);

impl Drop for ProducerGuard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Starts `produce` on its own task and returns the archive it writes as a byte stream. The
/// producer closes the writer itself; its error ends the stream with an error.
pub fn stream<F, Fut>(produce: F) -> impl Stream<Item = Result<Bytes, io::Error>> + Send + 'static
where
    F: FnOnce(Writer) -> Fut + Send + 'static,
    Fut: Future<Output = Result<(), io::Error>> + Send + 'static,
{
    let (writer, reader) = tokio::io::duplex(PIPE);
    let (done_tx, done_rx) = oneshot::channel();
    let task = tokio::spawn(async move {
        let result = produce(Archive::new(writer)).await;
        let _ = done_tx.send(result);
    });
    futures_util::stream::try_unfold(
        (reader, Some(done_rx), ProducerGuard(task)),
        |(mut reader, mut done, producer)| async move {
            let mut buffer = vec![0; PIPE];
            match reader.read(&mut buffer).await {
                Ok(0) => {
                    done.take()
                        .ok_or_else(|| io::Error::other("archive stream ended unexpectedly"))?
                        .await
                        .map_err(|_| io::Error::other("archive generation stopped"))??;
                    Ok(None)
                }
                Ok(length) => Ok(Some((
                    Bytes::copy_from_slice(&buffer[..length]),
                    (reader, done, producer),
                ))),
                Err(error) => Err(error),
            }
        },
    )
}

/// Writes an entry of no content: a folder when `path` ends in `/`, otherwise an empty file.
///
/// # Errors
///
/// The pipe failed, or the name is empty or longer than 65535 bytes.
pub async fn write_empty<W: AsyncWrite + Unpin>(
    zip: &mut Archive<W>,
    path: &str,
    modified_at: OffsetDateTime,
) -> io::Result<()> {
    zip.add_known(path, modified_at, b"").await
}

/// Writes an entry of `content`.
///
/// # Errors
///
/// The pipe failed, or the name is empty or longer than 65535 bytes.
pub async fn write_text<W: AsyncWrite + Unpin>(
    zip: &mut Archive<W>,
    path: &str,
    modified_at: OffsetDateTime,
    content: &str,
) -> io::Result<()> {
    zip.add_known(path, modified_at, content.as_bytes()).await
}

/// Writes an entry from `body`, chunk by chunk, whose length the caller knows to be `size`. The
/// sizes in the entry's headers are 64-bit only when `size` is 4 GiB or more, so a body that turns
/// out longer than 4 GiB - 1 when `size` said less ends the entry with an error and leaves the
/// archive unfinished, as does a chunk that fails.
///
/// # Errors
///
/// The body, the pipe or the length failed.
pub async fn write_body<W, S, E>(
    zip: &mut Archive<W>,
    path: &str,
    modified_at: OffsetDateTime,
    size: u64,
    body: S,
) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
    S: Stream<Item = Result<Bytes, E>> + Unpin,
    E: std::error::Error + Send + Sync + 'static,
{
    zip.add_streamed(path, modified_at, size, body).await
}

/// Writes an entry from `body` whose length is not known beforehand, chunk by chunk. The entry
/// uses a ZIP64 local header and a 64-bit descriptor so a body of any size fits; the central
/// directory keeps 32-bit fields where the final size and offset fit. A chunk that fails ends
/// the entry with an error and leaves the archive unfinished.
///
/// # Errors
///
/// The body or the pipe failed.
pub async fn write_stream<W, S, E>(
    zip: &mut Archive<W>,
    path: &str,
    modified_at: OffsetDateTime,
    body: S,
) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
    S: Stream<Item = Result<Bytes, E>> + Unpin,
    E: std::error::Error + Send + Sync + 'static,
{
    zip.add_streamed_unknown(path, modified_at, body).await
}

/// Finishes the archive.
///
/// # Errors
///
/// The pipe failed.
pub async fn finish<W: AsyncWrite + Unpin>(zip: Archive<W>) -> io::Result<()> {
    zip.close().await
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt as _;

    use super::*;

    async fn collect(
        stream: impl Stream<Item = Result<Bytes, io::Error>> + Send + 'static,
    ) -> Result<Vec<u8>, io::Error> {
        let mut stream = Box::pin(stream);
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            bytes.extend_from_slice(&chunk?);
        }
        Ok(bytes)
    }

    #[tokio::test]
    async fn a_producer_that_fails_ends_the_stream_with_an_error() {
        let result = collect(stream(|mut zip| async move {
            write_text(&mut zip, "a.txt", OffsetDateTime::now_utc(), "a").await?;
            Err(io::Error::other("the source went away"))
        }))
        .await;
        assert!(
            result.is_err(),
            "a truncated archive must not look complete"
        );
    }

    #[tokio::test]
    async fn a_body_error_stops_the_entry() {
        let body = futures_util::stream::iter([
            Ok(Bytes::from_static(b"abc")),
            Err(io::Error::other("read failed")),
        ]);
        let result = collect(stream(|mut zip| async move {
            write_body(&mut zip, "b.bin", OffsetDateTime::now_utc(), 6, body).await?;
            finish(zip).await
        }))
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn leaving_stops_the_producer() {
        let (alive_tx, alive_rx) = oneshot::channel::<()>();
        let stream = stream(|mut zip| async move {
            let _guard = alive_tx;
            loop {
                write_text(
                    &mut zip,
                    "x",
                    OffsetDateTime::now_utc(),
                    &"y".repeat(1 << 20),
                )
                .await?;
            }
        });
        let mut stream = Box::pin(stream);
        let _ = stream.next().await;
        drop(stream);
        // The producer task is aborted, which drops what it held.
        assert!(alive_rx.await.is_err());
    }
}

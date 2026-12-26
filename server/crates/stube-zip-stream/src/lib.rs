//! A ZIP64 archive of stored entries, streamed to a client as it is written.
//!
//! A producer writes entries into a small pipe; the reader side is a byte stream for an HTTP
//! body. Nothing is kept on disk, memory is one buffer, and the producer stops when the client
//! goes away. A producer that fails ends the stream with an error, so a truncated archive never
//! looks complete. The helper knows nothing about who may read what: callers check that before
//! each entry.

mod numbering;

use std::io;

use async_zip::base::write::ZipFileWriter as BaseZipFileWriter;
use async_zip::{Compression, ZipDateTimeBuilder, ZipEntryBuilder};
use bytes::Bytes;
use futures_lite::io::AsyncWriteExt;
use futures_util::{Stream, StreamExt};
use time::{OffsetDateTime, UtcOffset};
use tokio::io::{AsyncReadExt, DuplexStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

pub use numbering::{Names, safe_component, skipped_report_path};

/// The writer a producer gets.
pub type Writer = async_zip::tokio::write::ZipFileWriter<DuplexStream>;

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
        let result = produce(BaseZipFileWriter::with_tokio(writer)).await;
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

/// An entry with the stored method and `modified_at` (UTC, clamped to what ZIP can hold).
#[must_use]
pub fn entry(path: &str, modified_at: OffsetDateTime) -> ZipEntryBuilder {
    let at = modified_at.to_offset(UtcOffset::UTC);
    let date = ZipDateTimeBuilder::new()
        .year(at.year().clamp(1980, 2107))
        .month(at.month() as u32)
        .day(u32::from(at.day()))
        .hour(u32::from(at.hour()))
        .minute(u32::from(at.minute()))
        .second(u32::from(at.second()))
        .build();
    ZipEntryBuilder::new(path.to_owned().into(), Compression::Stored).last_modification_date(date)
}

fn other(error: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(error)
}

/// Writes an entry of no content, such as a folder (`path` ends in `/`).
///
/// # Errors
///
/// The pipe or the archive writer failed.
pub async fn write_empty(
    zip: &mut Writer,
    path: &str,
    modified_at: OffsetDateTime,
) -> io::Result<()> {
    let entry = zip
        .write_entry_stream(entry(path, modified_at))
        .await
        .map_err(other)?;
    entry.close().await.map_err(other)
}

/// Writes an entry of `content`.
///
/// # Errors
///
/// The pipe or the archive writer failed.
pub async fn write_text(
    zip: &mut Writer,
    path: &str,
    modified_at: OffsetDateTime,
    content: &str,
) -> io::Result<()> {
    let mut entry = zip
        .write_entry_stream(entry(path, modified_at))
        .await
        .map_err(other)?;
    entry.write_all(content.as_bytes()).await.map_err(other)?;
    entry.close().await.map_err(other)
}

/// Writes an entry from `body`, chunk by chunk. A chunk that fails ends the entry with that
/// error and leaves the archive unfinished.
///
/// # Errors
///
/// The body, the pipe or the archive writer failed.
pub async fn write_body<S, E>(
    zip: &mut Writer,
    path: &str,
    modified_at: OffsetDateTime,
    mut body: S,
) -> io::Result<()>
where
    S: Stream<Item = Result<Bytes, E>> + Unpin,
    E: std::error::Error + Send + Sync + 'static,
{
    let mut entry = zip
        .write_entry_stream(entry(path, modified_at))
        .await
        .map_err(other)?;
    while let Some(chunk) = body.next().await {
        entry
            .write_all(&chunk.map_err(other)?)
            .await
            .map_err(other)?;
    }
    entry.close().await.map_err(other)
}

/// Finishes the archive.
///
/// # Errors
///
/// The pipe or the archive writer failed.
pub async fn finish(zip: Writer) -> io::Result<()> {
    zip.close().await.map_err(other).map(|_| ())
}

#[cfg(test)]
mod tests {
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
    async fn streamed_zip64_descriptor_contains_actual_eight_byte_sizes() {
        let bytes = collect(stream(|mut zip| async move {
            write_text(
                &mut zip,
                "note.txt",
                OffsetDateTime::now_utc(),
                "archive bytes",
            )
            .await?;
            finish(zip).await
        }))
        .await
        .unwrap();

        let name_length = usize::from(u16::from_le_bytes(bytes[26..28].try_into().unwrap()));
        let extra_length = usize::from(u16::from_le_bytes(bytes[28..30].try_into().unwrap()));
        let data_start = 30 + name_length + extra_length;
        let data_end = data_start + b"archive bytes".len();
        assert_eq!(&bytes[data_end..data_end + 4], b"PK\x07\x08");
        assert_eq!(
            u64::from_le_bytes(bytes[data_end + 8..data_end + 16].try_into().unwrap()),
            13
        );
        assert_eq!(
            u64::from_le_bytes(bytes[data_end + 16..data_end + 24].try_into().unwrap()),
            13
        );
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
            write_body(&mut zip, "b.bin", OffsetDateTime::now_utc(), body).await?;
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

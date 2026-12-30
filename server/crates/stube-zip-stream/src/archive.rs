//! The bytes of a ZIP archive of stored entries, written in order to anything that takes bytes.
//!
//! Every field is as wide as its value needs and no wider: a size, an offset or a count that fits
//! 32 (or 16) bits is written that way, and a ZIP64 field appears only for the value that does
//! not fit. Readers that stop at a ZIP64 field they did not expect, macOS's `ditto` among them,
//! read the archives of small files; readers that need ZIP64 find it where it is needed.

use std::io;

use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use time::{OffsetDateTime, UtcOffset};
use tokio::io::{AsyncWrite, AsyncWriteExt};

const LOCAL_HEADER: u32 = 0x0403_4b50;
const DESCRIPTOR: u32 = 0x0807_4b50;
const CENTRAL_HEADER: u32 = 0x0201_4b50;
const END_RECORD: u32 = 0x0605_4b50;
const END_RECORD_64: u32 = 0x0606_4b50;
const END_LOCATOR_64: u32 = 0x0706_4b50;
const ZIP64_FIELD: u16 = 0x0001;
/// The extended timestamp of Info-ZIP.
const TIME_FIELD: u16 = 0x5455;
/// Its flags: the modification time follows.
const MODIFIED: u8 = 1;
/// The older Unix field of Info-ZIP, the only time Apple's `ditto` and Archive Utility read.
const UNIX_FIELD: u16 = 0x5855;

/// A 32-bit field that holds this says: look in the ZIP64 field.
const MAX32: u64 = 0xFFFF_FFFF;
/// A 16-bit count that holds this says: look in the ZIP64 end record.
const MAX16: u64 = 0xFFFF;

/// The names are UTF-8, and the sizes and the checksum follow the data.
const UTF8: u16 = 0x0800;
const DESCRIPTOR_FOLLOWS: u16 = 0x0008;

const VERSION: u16 = 20;
const VERSION_ZIP64: u16 = 45;
/// "Made by Unix": the upper byte of the version made by, so that the mode below is read.
const UNIX: u16 = 3 << 8;
const MODE_FILE: u32 = 0o100_644;
const MODE_FOLDER: u32 = 0o040_755;
const DOS_FOLDER: u32 = 0x10;

const NAME_LIMIT: usize = 0xFFFF;

/// What the central directory needs to know of an entry once it is written.
#[derive(Debug)]
struct Member {
    name: Vec<u8>,
    stamp: Stamp,
    crc: u32,
    size: u64,
    offset: u64,
    /// Whether the local header and the descriptor carry 64-bit sizes.
    wide: bool,
    /// Whether the sizes and the checksum follow the data instead of being in the local header.
    descriptor: bool,
    folder: bool,
}

/// An archive being written to `W`. The entries go out as they are given, nothing is kept but what
/// the central directory at the end needs of each.
#[derive(Debug)]
pub struct Archive<W> {
    out: W,
    offset: u64,
    members: Vec<Member>,
}

fn other(error: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(error)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned())
}

/// When an entry was modified, as its headers say it.
#[derive(Debug, Clone, Copy)]
struct Stamp {
    /// The DOS fields, in UTC, with the year clamped to what they can hold. A DOS time has no
    /// time zone, so a reader that has nothing else takes it for local time.
    time: u16,
    date: u16,
    /// Seconds since 1970 UTC for the extra fields, when they fit their 32 bits.
    unix: Option<i32>,
}

impl Stamp {
    fn of(at: OffsetDateTime) -> Self {
        let unix = i32::try_from(at.unix_timestamp()).ok();
        let at = at.to_offset(UtcOffset::UTC);
        let year = u16::try_from(at.year().clamp(1980, 2107) - 1980).unwrap_or(0);
        Self {
            date: (year << 9) | (u16::from(u8::from(at.month())) << 5) | u16::from(at.day()),
            time: (u16::from(at.hour()) << 11)
                | (u16::from(at.minute()) << 5)
                | (u16::from(at.second()) / 2),
            unix,
        }
    }

    /// The two time fields, which are the same in the local header and the directory: the
    /// extended timestamp, and the access and modification times of the older field.
    fn extra(self) -> Vec<u8> {
        let mut field = Vec::new();
        if let Some(unix) = self.unix {
            put16(&mut field, TIME_FIELD);
            put16(&mut field, 5);
            field.push(MODIFIED);
            field.extend_from_slice(&unix.to_le_bytes());
            put16(&mut field, UNIX_FIELD);
            put16(&mut field, 8);
            // No access time is kept, so it says the modification time.
            field.extend_from_slice(&unix.to_le_bytes());
            field.extend_from_slice(&unix.to_le_bytes());
        }
        field
    }
}

fn put16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

/// `value` for a 32-bit field, or the mark that says to look in the ZIP64 field.
fn field32(value: u64) -> u32 {
    u32::try_from(value)
        .ok()
        .filter(|v| u64::from(*v) != MAX32)
        .unwrap_or(u32::MAX)
}

impl<W: AsyncWrite + Unpin> Archive<W> {
    /// An archive that starts at the first byte written to `out`.
    pub fn new(out: W) -> Self {
        Self {
            out,
            offset: 0,
            members: Vec::new(),
        }
    }

    async fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.out.write_all(bytes).await?;
        self.offset += bytes.len() as u64;
        Ok(())
    }

    /// The local header. `known` is the checksum and size when they are known, and then no
    /// descriptor follows the data.
    fn local(name: &[u8], at: Stamp, wide: bool, known: Option<(u32, u64)>) -> Vec<u8> {
        let mut extra = Vec::new();
        if wide {
            let size = known.map_or(0, |(_, size)| size);
            put16(&mut extra, ZIP64_FIELD);
            put16(&mut extra, 16);
            put64(&mut extra, size);
            put64(&mut extra, size);
        }
        extra.extend(at.extra());
        let mut header = Vec::with_capacity(30 + name.len() + extra.len());
        let (crc, size) = known.unwrap_or((0, 0));
        let mut flags = UTF8;
        if known.is_none() {
            flags |= DESCRIPTOR_FOLLOWS;
        }
        put32(&mut header, LOCAL_HEADER);
        put16(&mut header, if wide { VERSION_ZIP64 } else { VERSION });
        put16(&mut header, flags);
        put16(&mut header, 0);
        put16(&mut header, at.time);
        put16(&mut header, at.date);
        put32(&mut header, crc);
        put32(&mut header, if wide { u32::MAX } else { field32(size) });
        put32(&mut header, if wide { u32::MAX } else { field32(size) });
        put16(&mut header, u16::try_from(name.len()).unwrap_or(u16::MAX));
        put16(&mut header, u16::try_from(extra.len()).unwrap_or(u16::MAX));
        header.extend_from_slice(name);
        header.extend_from_slice(&extra);
        header
    }

    fn name_of(path: &str) -> io::Result<Vec<u8>> {
        if path.is_empty() || path.len() > NAME_LIMIT {
            return Err(invalid("an entry name is empty or longer than 65535 bytes"));
        }
        Ok(path.as_bytes().to_vec())
    }

    /// An entry whose whole content is at hand: its sizes are in the local header.
    pub(crate) async fn add_known(
        &mut self,
        path: &str,
        modified_at: OffsetDateTime,
        content: &[u8],
    ) -> io::Result<()> {
        let name = Self::name_of(path)?;
        let at = Stamp::of(modified_at);
        let size = content.len() as u64;
        let crc = crc32fast::hash(content);
        let wide = size >= MAX32;
        let offset = self.offset;
        self.put(&Self::local(&name, at, wide, Some((crc, size))))
            .await?;
        self.put(content).await?;
        self.members.push(Member {
            folder: content.is_empty() && path.ends_with('/'),
            name,
            stamp: at,
            crc,
            size,
            offset,
            wide,
            descriptor: false,
        });
        Ok(())
    }

    /// An entry read from `body`, whose length is `size` as far as the caller knows. The sizes
    /// are 64-bit only when `size` calls for it, so the length that is read must fit that choice.
    pub(crate) async fn add_streamed<S, E>(
        &mut self,
        path: &str,
        modified_at: OffsetDateTime,
        size: u64,
        body: S,
    ) -> io::Result<()>
    where
        S: Stream<Item = Result<Bytes, E>> + Unpin,
        E: std::error::Error + Send + Sync + 'static,
    {
        self.add_streamed_with(path, modified_at, size >= MAX32, body)
            .await
    }

    /// An entry read from `body` whose length is not known beforehand. It uses a ZIP64 local
    /// header and 64-bit descriptor so any length fits; the central directory still writes
    /// 32-bit fields for values that fit them.
    pub(crate) async fn add_streamed_unknown<S, E>(
        &mut self,
        path: &str,
        modified_at: OffsetDateTime,
        body: S,
    ) -> io::Result<()>
    where
        S: Stream<Item = Result<Bytes, E>> + Unpin,
        E: std::error::Error + Send + Sync + 'static,
    {
        self.add_streamed_with(path, modified_at, true, body).await
    }

    async fn add_streamed_with<S, E>(
        &mut self,
        path: &str,
        modified_at: OffsetDateTime,
        wide: bool,
        mut body: S,
    ) -> io::Result<()>
    where
        S: Stream<Item = Result<Bytes, E>> + Unpin,
        E: std::error::Error + Send + Sync + 'static,
    {
        let name = Self::name_of(path)?;
        let at = Stamp::of(modified_at);
        let offset = self.offset;
        self.put(&Self::local(&name, at, wide, None)).await?;
        let mut crc = crc32fast::Hasher::new();
        let mut length = 0_u64;
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(other)?;
            length += chunk.len() as u64;
            if !wide && length >= MAX32 {
                return Err(io::Error::other(
                    "an entry grew past 4 GiB after it was written as a small one",
                ));
            }
            crc.update(&chunk);
            self.out.write_all(&chunk).await?;
            self.offset += chunk.len() as u64;
        }
        let crc = crc.finalize();
        let descriptor = Self::descriptor(crc, length, wide);
        self.put(&descriptor).await?;
        self.members.push(Member {
            name,
            stamp: at,
            crc,
            size: length,
            offset,
            wide,
            descriptor: true,
            folder: false,
        });
        Ok(())
    }

    fn descriptor(crc: u32, length: u64, wide: bool) -> Vec<u8> {
        let mut descriptor = Vec::with_capacity(24);
        put32(&mut descriptor, DESCRIPTOR);
        put32(&mut descriptor, crc);
        if wide {
            put64(&mut descriptor, length);
            put64(&mut descriptor, length);
        } else {
            put32(&mut descriptor, field32(length));
            put32(&mut descriptor, field32(length));
        }
        descriptor
    }

    fn central(member: &Member) -> Vec<u8> {
        let size_is_wide = member.size >= MAX32;
        let offset_is_wide = member.offset >= MAX32;
        let version = if member.wide || size_is_wide || offset_is_wide {
            VERSION_ZIP64
        } else {
            VERSION
        };
        let mut wide_values = Vec::new();
        if size_is_wide {
            put64(&mut wide_values, member.size);
            put64(&mut wide_values, member.size);
        }
        if offset_is_wide {
            put64(&mut wide_values, member.offset);
        }
        let (mode, dos_attributes) = if member.folder {
            (MODE_FOLDER, DOS_FOLDER)
        } else {
            (MODE_FILE, 0)
        };
        let mut extra = Vec::new();
        if !wide_values.is_empty() {
            put16(&mut extra, ZIP64_FIELD);
            put16(
                &mut extra,
                u16::try_from(wide_values.len()).unwrap_or(u16::MAX),
            );
            extra.extend_from_slice(&wide_values);
        }
        extra.extend(member.stamp.extra());
        let mut entry = Vec::with_capacity(46 + member.name.len() + extra.len());
        put32(&mut entry, CENTRAL_HEADER);
        put16(&mut entry, UNIX | version);
        put16(&mut entry, version);
        let mut flags = UTF8;
        if member.descriptor {
            flags |= DESCRIPTOR_FOLLOWS;
        }
        put16(&mut entry, flags);
        put16(&mut entry, 0);
        put16(&mut entry, member.stamp.time);
        put16(&mut entry, member.stamp.date);
        put32(&mut entry, member.crc);
        put32(&mut entry, field32(member.size));
        put32(&mut entry, field32(member.size));
        put16(
            &mut entry,
            u16::try_from(member.name.len()).unwrap_or(u16::MAX),
        );
        put16(&mut entry, u16::try_from(extra.len()).unwrap_or(u16::MAX));
        put16(&mut entry, 0);
        put16(&mut entry, 0);
        put16(&mut entry, 0);
        put32(&mut entry, (mode << 16) | dos_attributes);
        put32(&mut entry, field32(member.offset));
        entry.extend_from_slice(&member.name);
        entry.extend_from_slice(&extra);
        entry
    }

    /// The end of the archive for a directory of `count` entries, `size` bytes, that starts at
    /// `offset` and ends at `at`. The ZIP64 end record is there when any of the three does not
    /// fit its field, and then the fields that do not fit say so and the others stay as they are.
    fn end_records(count: u64, size: u64, offset: u64, at: u64) -> Vec<u8> {
        let mut end = Vec::with_capacity(22 + 56 + 20);
        if count >= MAX16 || size >= MAX32 || offset >= MAX32 {
            put32(&mut end, END_RECORD_64);
            put64(&mut end, 44);
            put16(&mut end, UNIX | VERSION_ZIP64);
            put16(&mut end, VERSION_ZIP64);
            put32(&mut end, 0);
            put32(&mut end, 0);
            put64(&mut end, count);
            put64(&mut end, count);
            put64(&mut end, size);
            put64(&mut end, offset);
            put32(&mut end, END_LOCATOR_64);
            put32(&mut end, 0);
            put64(&mut end, at);
            put32(&mut end, 1);
        }
        let count16 = u16::try_from(count.min(MAX16)).unwrap_or(u16::MAX);
        put32(&mut end, END_RECORD);
        put16(&mut end, 0);
        put16(&mut end, 0);
        put16(&mut end, count16);
        put16(&mut end, count16);
        put32(&mut end, field32(size));
        put32(&mut end, field32(offset));
        put16(&mut end, 0);
        end
    }

    /// The central directory and the end records, and the end of the stream.
    pub(crate) async fn close(mut self) -> io::Result<()> {
        let directory_offset = self.offset;
        let members = std::mem::take(&mut self.members);
        for member in &members {
            self.put(&Self::central(member)).await?;
        }
        let directory_size = self.offset - directory_offset;
        let count = members.len() as u64;
        let end = Self::end_records(count, directory_size, directory_offset, self.offset);
        self.put(&end).await?;
        self.out.flush().await?;
        self.out.shutdown().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16_at(bytes: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([bytes[at], bytes[at + 1]])
    }

    fn u32_at(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
    }

    fn u64_at(bytes: &[u8], at: usize) -> u64 {
        u64::from_le_bytes([
            bytes[at],
            bytes[at + 1],
            bytes[at + 2],
            bytes[at + 3],
            bytes[at + 4],
            bytes[at + 5],
            bytes[at + 6],
            bytes[at + 7],
        ])
    }

    #[test]
    fn an_unknown_length_entry_uses_zip64_at_the_32_bit_boundary() {
        let stamp = Stamp::of(OffsetDateTime::UNIX_EPOCH);
        let name = b"rows.jsonl";
        let header = Archive::<tokio::io::DuplexStream>::local(name, stamp, true, None);
        assert_eq!(u16_at(&header, 4), VERSION_ZIP64);
        assert_eq!(u16_at(&header, 6) & DESCRIPTOR_FOLLOWS, DESCRIPTOR_FOLLOWS);
        assert_eq!(
            (u32_at(&header, 18), u32_at(&header, 22)),
            (u32::MAX, u32::MAX)
        );
        let header_extra = 30 + name.len();
        assert_eq!(u16_at(&header, header_extra), ZIP64_FIELD);
        assert_eq!(u16_at(&header, header_extra + 2), 16);
        assert_eq!(u64_at(&header, header_extra + 4), 0);
        assert_eq!(u64_at(&header, header_extra + 12), 0);

        for size in [MAX32 - 1, MAX32, MAX32 + 1] {
            let member = Member {
                name: name.to_vec(),
                stamp,
                crc: 7,
                size,
                offset: 0,
                wide: true,
                descriptor: true,
                folder: false,
            };
            let central = Archive::<tokio::io::DuplexStream>::central(&member);
            assert_eq!(u16_at(&central, 6), VERSION_ZIP64);
            let extra = 46 + name.len();
            let descriptor = Archive::<tokio::io::DuplexStream>::descriptor(7, size, true);
            assert_eq!(u32_at(&descriptor, 0), DESCRIPTOR);
            assert_eq!(u64_at(&descriptor, 8), size);
            assert_eq!(u64_at(&descriptor, 16), size);
            if size < MAX32 {
                let size32 = u32::try_from(size).unwrap_or(u32::MAX);
                assert_eq!(
                    (u32_at(&central, 20), u32_at(&central, 24)),
                    (size32, size32)
                );
                assert_eq!(usize::from(u16_at(&central, 30)), stamp.extra().len());
                assert_eq!(&central[extra..], stamp.extra().as_slice());
            } else {
                assert_eq!(
                    (u32_at(&central, 20), u32_at(&central, 24)),
                    (u32::MAX, u32::MAX)
                );
                assert_eq!(u16_at(&central, extra), ZIP64_FIELD);
                assert_eq!(u16_at(&central, extra + 2), 16);
                assert_eq!(u64_at(&central, extra + 4), size);
                assert_eq!(u64_at(&central, extra + 12), size);
                assert_eq!(usize::from(u16_at(&central, 30)), 20 + stamp.extra().len());
            }
        }
    }

    /// The end of central directory record is the last 22 bytes; the rest is the ZIP64 part.
    fn split(end: &[u8]) -> (&[u8], &[u8]) {
        end.split_at(end.len() - 22)
    }

    #[test]
    fn a_directory_that_fits_has_no_zip64_end_record() {
        let end = Archive::<tokio::io::DuplexStream>::end_records(3, 300, 4_000, 4_300);
        let (zip64, plain) = split(&end);
        assert_eq!(zip64, []);
        assert_eq!(u16_at(plain, 10), 3);
        assert_eq!(u32_at(plain, 12), 300);
        assert_eq!(u32_at(plain, 16), 4_000);
    }

    #[test]
    fn a_directory_of_4_gib_is_the_only_field_that_says_so() {
        let size = 0xFFFF_FFFF;
        let end = Archive::<tokio::io::DuplexStream>::end_records(3, size, 4_000, 4_000 + size);
        let (zip64, plain) = split(&end);
        assert_eq!(u32_at(zip64, 0), END_RECORD_64);
        assert_eq!(u16_at(plain, 10), 3);
        assert_eq!(u32_at(plain, 12), 0xFFFF_FFFF);
        assert_eq!(u32_at(plain, 16), 4_000);
    }

    #[test]
    fn a_directory_that_starts_past_4_gib_says_so_in_the_offset_only() {
        let offset = 0x1_0000_0000;
        let end = Archive::<tokio::io::DuplexStream>::end_records(3, 300, offset, offset + 300);
        let (zip64, plain) = split(&end);
        assert_eq!(u32_at(zip64, 0), END_RECORD_64);
        assert_eq!(u16_at(plain, 10), 3);
        assert_eq!(u32_at(plain, 12), 300);
        assert_eq!(u32_at(plain, 16), 0xFFFF_FFFF);
    }
}

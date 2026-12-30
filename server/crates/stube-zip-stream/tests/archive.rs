//! What the archive says about itself, read by a parser that has no part in writing it, and what
//! real unpackers make of it. Nothing here writes gigabytes to a disk: the big archives go into a
//! sink that counts what it is given and keeps the first and the last bytes.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::cast_possible_truncation,
    clippy::too_many_lines,
    reason = "tests and their parser fail by panicking, and keep small sizes in memory"
)]

mod support;

use std::io;
use std::pin::Pin;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use bytes::Bytes;
use futures_util::StreamExt as _;
use stube_zip_stream::{
    Archive, Names, finish, stream, write_body, write_empty, write_stream, write_text,
};
use support::{DESCRIPTOR, Kept, LOCAL, extra_fields, local, parse};
use time::{Date, Month, OffsetDateTime, Time, UtcOffset};
use tokio::io::AsyncWrite;

const MAX32: u64 = 0xFFFF_FFFF;
const MIB: usize = 1 << 20;
static ZEROS: [u8; MIB] = [0; MIB];

fn at() -> OffsetDateTime {
    OffsetDateTime::new_utc(
        Date::from_calendar_date(2026, Month::July, 12).unwrap(),
        Time::from_hms(10, 0, 30).unwrap(),
    )
}

async fn collect(
    stream: impl futures_util::Stream<Item = Result<Bytes, io::Error>> + Send + 'static,
) -> Vec<u8> {
    let mut stream = Box::pin(stream);
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(&chunk.unwrap());
    }
    bytes
}

/// The header id of the extended timestamp.
const TIME_FIELD: u16 = 0x5455;
/// The header id of the older Info-ZIP Unix field, the one Apple's unpacker reads.
const UNIX_FIELD: u16 = 0x5855;

fn only_the_time(extra: &[u8]) -> bool {
    let fields = extra_fields(extra);
    fields.len() == 2 && fields.contains_key(&TIME_FIELD) && fields.contains_key(&UNIX_FIELD)
}

/// Takes bytes and keeps the first and the last of them, and how many there were. Clones share
/// what was kept, so a test can read it once the archive is done with its writer.
#[derive(Clone, Default)]
struct Keep(Arc<Mutex<Inner>>);

#[derive(Default)]
struct Inner {
    length: u64,
    head: Vec<u8>,
    tail: Vec<u8>,
}

const HEAD: usize = 8 * 1024;
const TAIL: usize = 16 * 1024;

impl Keep {
    fn kept(&self) -> Kept {
        let inner = self.0.lock().unwrap();
        Kept::ends(inner.length, inner.head.clone(), inner.tail.clone())
    }
}

impl AsyncWrite for Keep {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let mut inner = self.0.lock().unwrap();
        let room = HEAD.saturating_sub(inner.head.len());
        inner.head.extend_from_slice(&buf[..room.min(buf.len())]);
        inner.length += buf.len() as u64;
        inner
            .tail
            .extend_from_slice(&buf[buf.len().saturating_sub(TAIL)..]);
        let excess = inner.tail.len().saturating_sub(TAIL);
        inner.tail.drain(..excess);
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// `size` zero bytes in chunks of 1 MiB, and the checksum they have.
fn zeros(
    size: u64,
) -> (
    impl futures_util::Stream<Item = Result<Bytes, io::Error>> + Unpin,
    u32,
) {
    let full = size >> 20;
    let rest = usize::try_from(size & ((1 << 20) - 1)).unwrap();
    let mut one = crc32fast::Hasher::new();
    one.update(&ZEROS);
    let mut crc = crc32fast::Hasher::new();
    for _ in 0..full {
        crc.combine(&one);
    }
    let mut last = crc32fast::Hasher::new();
    last.update(&ZEROS[..rest]);
    crc.combine(&last);
    let chunks = (0..full)
        .map(|_| Bytes::from_static(&ZEROS))
        .chain((rest > 0).then(|| Bytes::from_static(&ZEROS[..rest])));
    (
        futures_util::stream::iter(chunks.map(Ok).collect::<Vec<_>>()),
        crc.finalize(),
    )
}

async fn one_big_entry(declared: u64, real: u64) -> io::Result<(Kept, u32)> {
    let keep = Keep::default();
    let mut zip = Archive::new(keep.clone());
    let (body, crc) = zeros(real);
    write_body(&mut zip, "big.bin", at(), declared, body).await?;
    finish(zip).await?;
    Ok((keep.kept(), crc))
}

#[tokio::test]
async fn small_entries_have_plain_central_fields_and_unix_modes() {
    let bytes = collect(stream(|mut zip| async move {
        write_empty(&mut zip, "Folder/", at()).await?;
        write_text(&mut zip, "Folder/a.txt", at(), "hello").await?;
        finish(zip).await
    }))
    .await;

    let parsed = parse(&Kept::whole(bytes));

    assert!(
        parsed.end.zip64.is_none(),
        "two small entries need no ZIP64 end record"
    );
    assert_eq!(parsed.entries.len(), 2);
    let folder = &parsed.entries[0];
    let file = &parsed.entries[1];
    for entry in &parsed.entries {
        assert!(entry.is_unix(), "made by Unix: {:#x}", entry.made_by);
        assert!(
            entry.zip64.is_none() && only_the_time(&entry.extra),
            "{entry:?}"
        );
        assert_ne!(entry.compressed32, 0xFFFF_FFFF);
        assert_ne!(entry.size32, 0xFFFF_FFFF);
        assert_ne!(entry.offset32, 0xFFFF_FFFF);
        assert_eq!(entry.needed, 20);
        assert_eq!(entry.method, 0);
        assert_eq!(entry.flags & 0x0800, 0x0800, "UTF-8 names");
    }
    assert_eq!(folder.mode(), 0o040_755);
    assert_eq!(folder.dos() & 0x10, 0x10, "the DOS directory bit");
    assert_eq!(file.mode(), 0o100_644);
    assert_eq!(file.dos() & 0x10, 0);
    assert_eq!(file.size, 5);
}

#[tokio::test]
async fn a_streamed_entry_is_described_the_same_in_every_place() {
    let body = futures_util::stream::iter([
        Ok::<_, io::Error>(Bytes::from_static(b"Gr\xc3\xb6\xc3\x9fe ")),
        Ok(Bytes::from_static(b"Fotos")),
    ]);
    let bytes = collect(stream(|mut zip| async move {
        write_body(&mut zip, "Fotos/Gr\u{f6}\u{df}e (6).jpg", at(), 13, body).await?;
        finish(zip).await
    }))
    .await;
    let kept = Kept::whole(bytes);

    let parsed = parse(&kept);

    let entry = &parsed.entries[0];
    assert_eq!(entry.name, "Fotos/Gr\u{f6}\u{df}e (6).jpg");
    assert_eq!(entry.size, 13);
    assert_eq!(entry.compressed, 13);
    assert_eq!(entry.crc, crc32fast::hash("Größe Fotos".as_bytes()));
    assert_eq!(
        entry.flags, 0x0808,
        "UTF-8 names, and a descriptor after the data"
    );
    assert_eq!(entry.offset, 0);
    let header = local(&kept, entry.offset);
    assert_eq!(header.name, entry.name);
    assert_eq!(header.flags, entry.flags);
    assert_eq!(header.needed, 20);
    assert_eq!((header.crc, header.compressed32, header.size32), (0, 0, 0));
    assert!(only_the_time(&header.extra), "{:?}", header.extra);
    let after = header.data + 13;
    assert_eq!(kept.u32(after), DESCRIPTOR);
    assert_eq!(kept.u32(after + 4), entry.crc);
    assert_eq!(kept.u32(after + 8), 13, "the descriptor has 32-bit sizes");
    assert_eq!(kept.u32(after + 12), 13);
    assert_eq!(
        kept.u32(after + 16),
        support::CENTRAL,
        "the directory follows it"
    );
    // 10:00:30 on 2026-07-12.
    assert_eq!(entry.time, 0x500F);
    assert_eq!(entry.date, 0x5CEC);
}

#[tokio::test]
async fn every_header_says_the_time_in_utc_to_the_second() {
    // 12:00:31 at UTC+2 is 10:00:31 UTC, a second the DOS field cannot hold.
    let modified_at = at()
        .replace_second(31)
        .unwrap()
        .to_offset(UtcOffset::from_hms(2, 0, 0).unwrap());
    let body = futures_util::stream::iter([Ok::<_, io::Error>(Bytes::from_static(b"abc"))]);
    let bytes = collect(stream(move |mut zip| async move {
        write_empty(&mut zip, "Folder/", modified_at).await?;
        write_body(&mut zip, "Folder/a.bin", modified_at, 3, body).await?;
        finish(zip).await
    }))
    .await;
    let kept = Kept::whole(bytes);
    let seconds = i32::try_from(modified_at.unix_timestamp())
        .unwrap()
        .to_le_bytes();
    let time = [&[1][..], &seconds].concat();
    // Access time, then modification time.
    let unix = [seconds, seconds].concat();

    for entry in parse(&kept).entries {
        let header = local(&kept, entry.offset);
        for extra in [&entry.extra, &header.extra] {
            let fields = extra_fields(extra);
            assert_eq!(fields[&TIME_FIELD], time);
            assert_eq!(fields[&UNIX_FIELD], unix);
        }
    }
}

#[tokio::test]
async fn a_time_past_2038_is_left_to_the_dos_field() {
    let modified_at = at().replace_year(2040).unwrap();
    let bytes = collect(stream(move |mut zip| async move {
        write_text(&mut zip, "a.txt", modified_at, "a").await?;
        finish(zip).await
    }))
    .await;
    let kept = Kept::whole(bytes);

    let entry = &parse(&kept).entries[0];

    assert_eq!(entry.extra, [], "{entry:?}");
    assert_eq!(local(&kept, 0).extra, []);
    assert_eq!(entry.date >> 9, 2040 - 1980);
}

/// `unzip` on a machine two hours east of UTC gives the file the moment it had, not those
/// hours earlier.
#[tokio::test]
async fn unzip_away_from_utc_keeps_the_moment() {
    if !tool("unzip", "-v") {
        return;
    }
    let bytes = collect(stream(|mut zip| async move {
        write_text(&mut zip, "a.txt", at(), "a").await?;
        finish(zip).await
    }))
    .await;
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("archive.zip");
    std::fs::write(&zip, bytes).unwrap();

    let run = Command::new("unzip")
        .env("TZ", "XXX-02")
        .arg("-q")
        .arg("-d")
        .arg(dir.path())
        .arg(&zip)
        .output()
        .unwrap();

    assert!(run.status.success(), "{run:?}");
    let modified = std::fs::metadata(dir.path().join("a.txt"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(OffsetDateTime::from(modified), at());
}

#[tokio::test]
async fn a_size_that_fits_32_bits_stays_32_bits() {
    let size = MAX32 - 1;

    let (kept, crc) = one_big_entry(size, size).await.unwrap();

    let parsed = parse(&kept);
    let entry = &parsed.entries[0];
    assert_eq!(entry.size32, 0xFFFF_FFFE);
    assert_eq!(entry.compressed32, 0xFFFF_FFFE);
    assert!(
        entry.zip64.is_none() && only_the_time(&entry.extra),
        "{entry:?}"
    );
    assert_eq!(entry.needed, 20);
    // The entry is small enough, but the directory behind 4 GiB of data is not at a 32-bit offset.
    assert_eq!(parsed.end.offset32, 0xFFFF_FFFF);
    assert_eq!(parsed.end.total16, 1);
    assert_ne!(parsed.end.size32, 0xFFFF_FFFF);
    assert!(parsed.end.zip64.is_some());
    assert_eq!(entry.crc, crc);
    let header = local(&kept, 0);
    assert_eq!(header.needed, 20);
    assert!(only_the_time(&header.extra), "{:?}", header.extra);
    let after = header.data + size;
    assert_eq!(kept.u32(after), DESCRIPTOR);
    assert_eq!(kept.u32(after + 8), 0xFFFF_FFFE, "a 32-bit descriptor");
}

#[tokio::test]
async fn a_size_that_does_not_fit_32_bits_is_64_bits_where_it_is_needed() {
    let size = MAX32;

    let (kept, crc) = one_big_entry(size, size).await.unwrap();

    let parsed = parse(&kept);
    let entry = &parsed.entries[0];
    assert_eq!(entry.size32, 0xFFFF_FFFF);
    assert_eq!(entry.compressed32, 0xFFFF_FFFF);
    assert_eq!(entry.offset32, 0, "the offset fits");
    assert_eq!(
        entry.zip64.as_deref(),
        Some(&[size, size][..]),
        "sizes only, not the offset"
    );
    assert_eq!(entry.needed, 45);
    assert_eq!(entry.crc, crc);
    assert_eq!(
        parsed.end.offset32, 0xFFFF_FFFF,
        "the directory lies behind 4 GiB of data"
    );
    assert!(parsed.end.zip64.is_some());
    let header = local(&kept, 0);
    assert_eq!(header.needed, 45);
    assert_eq!(
        (header.compressed32, header.size32),
        (0xFFFF_FFFF, 0xFFFF_FFFF)
    );
    assert_eq!(
        header.extra.len(),
        20 + 9 + 12,
        "a ZIP64 field of two sizes, then the times"
    );
    let after = header.data + size;
    assert_eq!(kept.u32(after), DESCRIPTOR);
    assert_eq!(kept.u64(after + 8), size, "a 64-bit descriptor");
    assert_eq!(kept.u64(after + 16), size);
}

#[tokio::test]
async fn a_big_size_that_turns_out_small_is_written_as_it_is() {
    let (kept, _) = one_big_entry(MAX32, 3).await.unwrap();

    let parsed = parse(&kept);
    let entry = &parsed.entries[0];
    assert_eq!(entry.size, 3);
    assert_eq!(entry.size32, 3, "the directory says what the entry holds");
    assert!(entry.zip64.is_none());
    let header = local(&kept, 0);
    assert_eq!(
        kept.u64(header.data + 3 + 8),
        3,
        "its descriptor has the width its header chose"
    );
}

#[tokio::test]
async fn a_body_longer_than_its_small_size_stops_the_stream() {
    let error = one_big_entry(10, MAX32)
        .await
        .err()
        .expect("the archive must not finish");

    assert!(error.to_string().contains("4 GiB"), "{error}");
}

#[tokio::test]
async fn an_unknown_length_entry_is_readable_and_uses_zip64() {
    const ROW: &[u8] = b"{\"id\":1}\n";
    let body = futures_util::stream::iter([Ok::<_, io::Error>(Bytes::from_static(ROW))]);
    let bytes = collect(stream(move |mut zip| async move {
        write_stream(&mut zip, "rows.jsonl", at(), body).await?;
        finish(zip).await
    }))
    .await;
    let saved = bytes.clone();
    let kept = Kept::whole(bytes);

    let parsed = parse(&kept);
    let entry = &parsed.entries[0];
    assert_eq!(entry.name, "rows.jsonl");
    assert_eq!(entry.size, ROW.len() as u64);
    assert_eq!(entry.crc, crc32fast::hash(ROW));
    assert_eq!(entry.needed, 45);
    assert!(entry.zip64.is_none());
    let header = local(&kept, 0);
    assert_eq!(header.needed, 45);
    assert_eq!(
        (header.compressed32, header.size32),
        (0xFFFF_FFFF, 0xFFFF_FFFF)
    );
    let fields = extra_fields(&header.extra);
    assert_eq!(fields[&1], vec![0; 16]);
    let after = header.data + entry.size;
    assert_eq!(kept.u32(after), DESCRIPTOR);
    assert_eq!(kept.u64(after + 8), entry.size);
    assert_eq!(kept.u64(after + 16), entry.size);
    assert_eq!(kept.at(header.data, ROW.len()), ROW);

    if tool("unzip", "-v") {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("archive.zip");
        std::fs::write(&zip, saved).unwrap();
        let run = Command::new("unzip").arg("-tq").arg(&zip).output().unwrap();
        assert!(
            run.status.success(),
            "unzip -t: {}",
            String::from_utf8_lossy(&run.stdout)
        );
    }
}

#[tokio::test]
async fn an_unknown_length_stream_that_fails_leaves_no_final_zip() {
    let body = futures_util::stream::iter([
        Ok::<_, io::Error>(Bytes::from_static(b"first\n")),
        Err(io::Error::other("rows failed")),
    ]);
    let mut stream = Box::pin(stream(move |mut zip| async move {
        write_stream(&mut zip, "rows.jsonl", at(), body).await?;
        finish(zip).await
    }));
    let mut partial = Vec::new();
    let mut error = None;
    while let Some(item) = stream.next().await {
        match item {
            Ok(chunk) => partial.extend_from_slice(&chunk),
            Err(failure) => {
                error = Some(failure);
                break;
            }
        }
    }

    assert!(error.is_some(), "a failed producer must end the stream");
    assert!(
        partial.ends_with(b"first\n"),
        "the bytes written before the error must be there"
    );
    assert!(
        !partial
            .windows(4)
            .any(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()) == support::END),
        "a failed archive must not carry an end record"
    );
    assert!(
        !partial
            .windows(4)
            .any(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()) == support::CENTRAL),
        "a failed archive must not carry a central directory"
    );
}

#[tokio::test]
async fn an_offset_that_fits_32_bits_stays_32_bits() {
    // The second entry starts at 52 + size + 16 bytes: a header of 30, the name and 21 of time.
    let first = MAX32 - 1 - 68;
    let keep = Keep::default();
    let mut zip = Archive::new(keep.clone());
    let (body, _) = zeros(first);
    write_body(&mut zip, "a", at(), first, body).await.unwrap();
    write_text(&mut zip, "b", at(), "b").await.unwrap();
    finish(zip).await.unwrap();

    let parsed = parse(&keep.kept());

    let second = &parsed.entries[1];
    assert_eq!(second.offset, MAX32 - 1);
    assert_eq!(second.offset32, 0xFFFF_FFFE);
    assert!(second.zip64.is_none());
    assert_eq!(second.needed, 20);
    // The directory itself starts past 4 GiB - 1, which the end record has to say.
    assert!(parsed.end.directory_offset >= MAX32);
    assert_eq!(parsed.end.offset32, 0xFFFF_FFFF);
    assert_eq!(parsed.end.total16, 2, "two entries fit 16 bits");
    assert!(parsed.end.zip64.is_some());
}

#[tokio::test]
async fn an_offset_that_does_not_fit_32_bits_is_64_bits_for_that_entry_only() {
    let first = MAX32 - 68;
    let keep = Keep::default();
    let mut zip = Archive::new(keep.clone());
    let (body, _) = zeros(first);
    write_body(&mut zip, "a", at(), first, body).await.unwrap();
    write_text(&mut zip, "b", at(), "b").await.unwrap();
    finish(zip).await.unwrap();

    let parsed = parse(&keep.kept());

    let (a, b) = (&parsed.entries[0], &parsed.entries[1]);
    assert!(a.zip64.is_none() && a.needed == 20, "{a:?}");
    assert_eq!(b.offset, MAX32);
    assert_eq!(b.offset32, 0xFFFF_FFFF);
    assert_eq!(b.size32, 1, "the size fits");
    assert_eq!(b.zip64.as_deref(), Some(&[MAX32][..]), "the offset only");
    assert_eq!(b.needed, 45);
    assert_eq!(
        parsed.end.zip64.as_ref().unwrap().offset,
        parsed.end.directory_offset
    );
}

async fn entries_of(count: usize) -> (Kept, support::Parsed) {
    let bytes = collect(stream(move |mut zip| async move {
        for number in 0..count {
            write_empty(&mut zip, &format!("f{number}"), at()).await?;
        }
        finish(zip).await
    }))
    .await;
    let kept = Kept::whole(bytes);
    let parsed = parse(&kept);
    (kept, parsed)
}

#[tokio::test]
async fn sixty_five_thousand_five_hundred_thirty_four_entries_need_no_zip64_end_record() {
    let (kept, parsed) = entries_of(65_534).await;

    assert_eq!(parsed.entries.len(), 65_534);
    assert_eq!(parsed.end.total16, 65_534);
    assert!(parsed.end.zip64.is_none());
    assert_ne!(kept.u32(kept.length - 22 - 20), support::LOCATOR64);
}

#[tokio::test]
async fn sixty_five_thousand_five_hundred_thirty_five_entries_need_a_zip64_end_record() {
    // 0xFFFF in the 16-bit count says "look in the ZIP64 record", so it cannot be a count.
    let (_, parsed) = entries_of(65_535).await;

    assert_eq!(parsed.entries.len(), 65_535);
    assert_eq!(parsed.end.total16, 0xFFFF);
    let record = parsed.end.zip64.as_ref().expect("a ZIP64 end record");
    assert_eq!((record.entries, record.total), (65_535, 65_535));
    assert_eq!((record.made_by >> 8, record.needed), (3, 45));
    // The directory is small and starts early, so those two fields stay 32 bits.
    assert_ne!(parsed.end.size32, 0xFFFF_FFFF);
    assert_ne!(parsed.end.offset32, 0xFFFF_FFFF);
}

#[tokio::test]
async fn sixty_five_thousand_five_hundred_thirty_six_entries_are_counted_in_the_zip64_end_record() {
    let (_, parsed) = entries_of(65_536).await;

    assert_eq!(parsed.entries.len(), 65_536);
    assert_eq!(parsed.end.entries, 65_536);
    assert_eq!(parsed.end.total16, 0xFFFF);
}

#[tokio::test]
async fn a_name_that_is_too_long_is_refused() {
    let mut zip = Archive::new(Keep::default());

    let long = write_empty(&mut zip, &"n".repeat(65_536), at()).await;
    let empty = write_empty(&mut zip, "", at()).await;

    assert_eq!(long.unwrap_err().kind(), io::ErrorKind::InvalidInput);
    assert_eq!(empty.unwrap_err().kind(), io::ErrorKind::InvalidInput);
}

// -- Real unpackers ---------------------------------------------------------------------------

/// Bytes of the given length that differ from place to place, so that a wrong byte shows.
fn pattern(seed: u32, length: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    (0..length)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state.to_le_bytes()[2]
        })
        .collect()
}

type Files = Vec<(String, Option<Vec<u8>>)>;

/// An album as Photos writes it: names made unique, a Live Photo's still and clip, and a report.
fn album() -> Files {
    let mut names = Names::new();
    let mut files = Files::new();
    for (name, seed, length) in [
        ("up7.jpg", 1, 700_000),
        ("up7.jpg", 2, 3_000_000),
        ("up7.jpg", 3, 0),
        ("M\u{fc}nchen Gr\u{f6}\u{df}e.jpg", 4, 1_234),
    ] {
        files.push((names.claim(name), Some(pattern(seed, length))));
    }
    let (still, clip) = names.claim_pair("IMG_1.heic", "mov");
    files.push((still, Some(pattern(5, 90_000))));
    files.push((clip, Some(pattern(6, 400_000))));
    let report = names.report_path().unwrap();
    files.push((report, Some(b"1 photo could not be added.\n".to_vec())));
    files
}

/// A Files folder as the archive of a folder writes it: nested and empty folders, umlauts.
fn folder() -> Files {
    vec![
        ("Familie/".into(), None),
        ("Familie/Urlaub 2026/".into(), None),
        (
            "Familie/Urlaub 2026/F\u{e4}hre (6).jpg".into(),
            Some(pattern(7, 250_000)),
        ),
        ("Familie/Urlaub 2026/Strand/".into(), None),
        ("Familie/Leer/".into(), None),
        ("Familie/Notizen.txt".into(), Some(b"Notizen\n".to_vec())),
        ("Familie/Leere Datei".into(), Some(Vec::new())),
    ]
}

async fn archive_of(files: Files) -> Vec<u8> {
    collect(stream(move |mut zip| async move {
        for (name, content) in files {
            match content {
                None => write_empty(&mut zip, &name, at()).await?,
                Some(content) if name.starts_with('_') => {
                    write_text(
                        &mut zip,
                        &name,
                        at(),
                        std::str::from_utf8(&content).unwrap(),
                    )
                    .await?;
                }
                Some(content) => {
                    let size = content.len() as u64;
                    let body = futures_util::stream::iter(
                        content
                            .chunks(64 * 1024)
                            .map(|c| Ok::<_, io::Error>(Bytes::copy_from_slice(c)))
                            .collect::<Vec<_>>(),
                    );
                    write_body(&mut zip, &name, at(), size, body).await?;
                }
            }
        }
        finish(zip).await
    }))
    .await
}

fn tool(program: &str, probe: &str) -> bool {
    Command::new(program).arg(probe).output().is_ok()
}

/// Every file and folder of `files` is in `root` with its bytes, readable, and folders open.
fn check_extracted(root: &std::path::Path, files: &Files) {
    use std::os::unix::fs::PermissionsExt as _;
    for (name, content) in files {
        let path = root.join(name.trim_end_matches('/'));
        let meta = std::fs::metadata(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
        let mode = meta.permissions().mode() & 0o777;
        match content {
            None => {
                assert!(meta.is_dir(), "{name} is a folder");
                assert_eq!(mode & 0o700, 0o700, "{name}: {mode:o}");
                assert_eq!(mode & !0o755, 0, "{name}: {mode:o}");
            }
            Some(content) => {
                assert!(meta.is_file(), "{name} is a file");
                assert_eq!(mode & 0o600, 0o600, "{name}: {mode:o}");
                assert_eq!(mode & !0o644, 0, "{name}: {mode:o}");
                assert_eq!(&std::fs::read(&path).unwrap(), content, "{name}");
            }
        }
    }
}

/// `STUBE_ZIP_KEEP=<folder>` leaves the archives of the extraction tests there, to unpack by hand.
async fn extracts(label: &str, files: Files) {
    let bytes = archive_of(files.clone()).await;
    if let Some(keep) = std::env::var_os("STUBE_ZIP_KEEP") {
        std::fs::write(
            std::path::Path::new(&keep).join(format!("{label}.zip")),
            &bytes,
        )
        .unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("archive.zip");
    std::fs::write(&zip, &bytes).unwrap();

    if tool("unzip", "-v") {
        let out = dir.path().join("unzip");
        std::fs::create_dir(&out).unwrap();
        let test = Command::new("unzip").arg("-tq").arg(&zip).output().unwrap();
        assert!(
            test.status.success(),
            "unzip -t: {}",
            String::from_utf8_lossy(&test.stdout)
        );
        // An entry with an extra field has `unzip` convert its UTF-8 name to the locale, which
        // in the `C` locale leaves escapes for what is not ASCII.
        let run = Command::new("unzip")
            .env("LC_ALL", "C.UTF-8")
            .arg("-q")
            .arg("-d")
            .arg(&out)
            .arg(&zip)
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "unzip: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        check_extracted(&out, &files);
    }
    if cfg!(target_os = "macos") && tool("ditto", "-h") {
        let out = dir.path().join("ditto");
        std::fs::create_dir(&out).unwrap();
        let run = Command::new("ditto")
            .args(["-x", "-k"])
            .arg(&zip)
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "ditto: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        check_extracted(&out, &files);
    }
}

#[tokio::test]
async fn an_album_archive_unpacks_with_the_tools_of_the_machine() {
    extracts("album", album()).await;
}

#[tokio::test]
async fn a_folder_archive_unpacks_with_the_tools_of_the_machine() {
    extracts("folder", folder()).await;
}

#[tokio::test]
async fn the_archive_of_a_folder_is_read_by_a_library_that_checks_the_directory() {
    // The Photos and Files tests read these archives with `astral_async_zip` too; this one pins
    // the entry list the parser here and the tools see.
    let bytes = archive_of(folder()).await;

    let parsed = parse(&Kept::whole(bytes));

    let names: Vec<&str> = parsed.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Familie/",
            "Familie/Urlaub 2026/",
            "Familie/Urlaub 2026/F\u{e4}hre (6).jpg",
            "Familie/Urlaub 2026/Strand/",
            "Familie/Leer/",
            "Familie/Notizen.txt",
            "Familie/Leere Datei",
        ]
    );
    for entry in &parsed.entries {
        assert_eq!(
            entry.mode(),
            if entry.name.ends_with('/') {
                0o040_755
            } else {
                0o100_644
            }
        );
    }
}

#[test]
fn nothing_in_the_local_signatures_is_off() {
    // A guard for the constants the parser and the writer must agree on.
    assert_eq!(LOCAL, u32::from_le_bytes(*b"PK\x03\x04"));
    assert_eq!(DESCRIPTOR, u32::from_le_bytes(*b"PK\x07\x08"));
}

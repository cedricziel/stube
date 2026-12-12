//! Video container metadata (design D4), parsed by `nom-exif` from a seekable source so a
//! `moov` box at the end is reached with one seek instead of a full read.

use std::io::{Read, Seek, SeekFrom};

use nom_exif::{MediaParser, MediaSource, TrackInfo, TrackInfoTag};

use crate::meta::{Geo, Taken, TakenSource};

/// Why a video's metadata could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ParseError {
    /// The container is not one `nom-exif` knows, or is malformed.
    #[error("the video metadata could not be read: {0}")]
    Malformed(String),
}

/// What Photos takes from a video container (design D4).
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct VideoMeta {
    /// `com.apple.quicktime.creationdate` or the movie header's creation time.
    pub taken: Option<Taken>,
    /// `udta/©xyz` or `com.apple.quicktime.location.ISO6709`.
    pub geo: Option<Geo>,
    /// The track width.
    pub width: Option<u32>,
    /// The track height.
    pub height: Option<u32>,
    /// The duration in milliseconds.
    pub duration_ms: Option<u32>,
    /// `com.apple.quicktime.content.identifier`, which pairs a Live Photo video with its still.
    pub content_identifier: Option<String>,
}

/// Reads a video's metadata from a seekable source, such as the job's scratch file.
///
/// # Errors
///
/// [`ParseError::Malformed`] when the container cannot be read at all.
pub fn parse<R: Read + Seek>(mut source: R) -> Result<VideoMeta, ParseError> {
    let mut header = [0; 8];
    source
        .read_exact(&mut header)
        .and_then(|()| source.seek_relative(-8))
        .map_err(|error| ParseError::Malformed(error.to_string()))?;
    let content_identifier = content_identifier(&mut source);
    source
        .seek(SeekFrom::Start(0))
        .map_err(|error| ParseError::Malformed(error.to_string()))?;
    let movie_header = matches!(&header[4..], b"ftyp" | b"wide" | b"pnot" | b"mdat");
    let source =
        MediaSource::seekable(source).map_err(|error| ParseError::Malformed(error.to_string()))?;
    let track = MediaParser::new()
        .parse_track(source)
        .map_err(|error| ParseError::Malformed(error.to_string()))?;
    let mut meta = extract(&track, movie_header);
    meta.content_identifier = content_identifier;
    Ok(meta)
}

/// The fields Photos keeps, from the parsed track.
fn extract(track: &TrackInfo, movie_header: bool) -> VideoMeta {
    VideoMeta {
        taken: track
            .get(TrackInfoTag::CreateDate)
            .and_then(nom_exif::EntryValue::as_datetime)
            .and_then(|value| crate::meta::taken_from(value, TakenSource::Container))
            .filter(|taken| {
                !movie_header
                    || taken.local != ::time::macros::datetime!(1904-01-01 00:00)
                    || taken.offset != Some(::time::UtcOffset::UTC)
            })
            .map(|taken| {
                // The movie header states UTC, not the wall clock's zone; a zero offset
                // says nothing about where the camera was (design D4).
                Taken::new(
                    taken.local,
                    taken
                        .offset
                        .filter(|offset| *offset != ::time::UtcOffset::UTC),
                    taken.source,
                )
            }),
        geo: track.gps_info().and_then(crate::meta::geo_from_gps),
        width: track
            .get(TrackInfoTag::Width)
            .and_then(nom_exif::EntryValue::as_u32),
        height: track
            .get(TrackInfoTag::Height)
            .and_then(nom_exif::EntryValue::as_u32),
        duration_ms: track
            .get(TrackInfoTag::DurationMs)
            .and_then(nom_exif::EntryValue::as_u64)
            .and_then(|millis| u32::try_from(millis).ok()),
        content_identifier: None,
    }
}

const CONTENT_IDENTIFIER_KEY: &[u8] = b"com.apple.quicktime.content.identifier";
const MAX_TOP_LEVEL_BOXES: usize = 4096;

/// One ISO BMFF box at `at`: its type, where its body starts and where it ends, which must
/// lie within `end`. A size of 0 runs to `end`; a size of 1 is followed by a 64-bit size.
fn box_header(bytes: &[u8], at: usize, end: usize) -> Option<([u8; 4], usize, usize)> {
    let size = u32::from_be_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?);
    let kind = bytes.get(at + 4..at + 8)?.try_into().ok()?;
    let (header, size) = match size {
        0 => (8, end.checked_sub(at)?),
        1 => {
            let large = bytes.get(at + 8..at.checked_add(16)?)?.try_into().ok()?;
            (16, usize::try_from(u64::from_be_bytes(large)).ok()?)
        }
        size => (8, usize::try_from(size).ok()?),
    };
    let box_end = at.checked_add(size).filter(|box_end| *box_end <= end)?;
    (size >= header).then_some((kind, at + header, box_end))
}

/// The child box of `kind` between `start` and `end`.
fn child(bytes: &[u8], start: usize, end: usize, kind: [u8; 4]) -> Option<(usize, usize)> {
    let mut at = start;
    while at + 8 <= end {
        let (found, body, box_end) = box_header(bytes, at, end)?;
        if found == kind {
            return Some((body, box_end));
        }
        at = box_end;
    }
    None
}

/// The Live Photo content identifier of `moov/meta`'s `mdta` keys, read from a bounded
/// copy of `moov`; `QuickTime` writes the `meta` box with or without a version field.
fn content_identifier<R: Read + Seek>(source: &mut R) -> Option<String> {
    let end = source.seek(SeekFrom::End(0)).ok()?;
    let mut at = 0_u64;
    let mut moov = None;
    for _ in 0..MAX_TOP_LEVEL_BOXES {
        if at.checked_add(8)? > end {
            break;
        }
        let mut header = [0; 16];
        source.seek(SeekFrom::Start(at)).ok()?;
        let read = source.read(&mut header).ok()?;
        let remaining = usize::try_from(end - at).ok()?;
        let (kind, body, box_end) = box_header(&header[..read], 0, remaining)?;
        if &kind == b"moov" {
            moov = Some((
                at + u64::try_from(body).ok()?,
                at + u64::try_from(box_end).ok()?,
            ));
            break;
        }
        at += u64::try_from(box_end).ok()?;
    }
    let (start, stop) = moov?;
    let length = usize::try_from(stop - start).ok()?;
    if length > crate::meta::HEADER_BYTES {
        return None;
    }
    source.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = vec![0; length];
    source.read_exact(&mut bytes).ok()?;
    let (meta, meta_end) = child(&bytes, 0, length, *b"meta")?;
    let first = if bytes.get(meta + 4..meta + 8)? == b"hdlr" {
        meta
    } else {
        meta + 4
    };
    let (keys, keys_end) = child(&bytes, first, meta_end, *b"keys")?;
    let (ilst, ilst_end) = child(&bytes, first, meta_end, *b"ilst")?;
    let count = usize::try_from(u32::from_be_bytes(
        bytes.get(keys + 4..keys + 8)?.try_into().ok()?,
    ))
    .ok()?;
    let mut entry = keys + 8;
    let mut index = None;
    for number in 1..=count {
        if entry + 8 > keys_end {
            return None;
        }
        let size = usize::try_from(u32::from_be_bytes(
            bytes.get(entry..entry + 4)?.try_into().ok()?,
        ))
        .ok()?;
        let name = bytes.get(entry + 8..entry.checked_add(size).filter(|e| *e <= keys_end)?)?;
        if name == CONTENT_IDENTIFIER_KEY {
            index = Some(u32::try_from(number).ok()?);
            break;
        }
        entry += size.max(8);
    }
    let (item, item_end) = child(&bytes, ilst, ilst_end, index?.to_be_bytes())?;
    let (data, data_end) = child(&bytes, item, item_end, *b"data")?;
    crate::meta::identifier(bytes.get(data + 8..data_end)?)
}

/// [`parse`] over in-memory bytes.
///
/// # Errors
///
/// As [`parse`].
pub fn parse_bytes(bytes: &[u8]) -> Result<VideoMeta, ParseError> {
    parse(std::io::Cursor::new(bytes))
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, SeekFrom};

    use ::time::macros::datetime;
    use stube_testkit::media::{Movie, movie};

    use super::*;

    /// A reader that counts the bytes actually read, so a test can prove the parser
    /// sought past the media data instead of reading it.
    struct Counting {
        inner: Cursor<Vec<u8>>,
        read: u64,
    }

    impl Read for Counting {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let read = self.inner.read(buf)?;
            self.read += read as u64;
            Ok(read)
        }
    }

    impl Seek for Counting {
        fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
            self.inner.seek(position)
        }
    }

    #[test]
    fn zero_movie_time_is_absent() {
        let mut spec = Movie::default();
        spec.creation = 0;
        assert!(parse_bytes(&movie(&spec)).unwrap().taken.is_none());
        spec.creation = 1;
        assert_eq!(
            parse_bytes(&movie(&spec)).unwrap().taken.unwrap().instant(),
            datetime!(1904-01-01 00:00:01 UTC)
        );
    }

    #[test]
    fn iphone_mov_location_and_creationdate() {
        // 2026-03-01T14:00:00Z in seconds since 1904-01-01.
        let creation = 3_855_218_400_u32;
        let mut spec = Movie::default();
        spec.brand = "qt  ";
        spec.creation = creation;
        spec.duration = 12_500;
        spec.location = Some("+46.4417+014.5033/");
        spec.filler = 1024;
        spec.moov_at_end = false;
        let mov = movie(&spec);

        let meta = parse_bytes(&mov).unwrap();

        let taken = meta.taken.expect("the movie header states a creation time");
        assert_eq!(taken.source, TakenSource::Container);
        assert_eq!(taken.instant(), datetime!(2026-03-01 14:00:00 UTC));
        // A movie header states UTC only, so the offset stays unknown.
        assert!(!taken.tz_known());
        let geo = meta.geo.expect("the movie carries a location");
        assert!((geo.latitude - 46.4417).abs() < 1e-4, "{geo:?}");
        assert!((geo.longitude - 14.5033).abs() < 1e-4, "{geo:?}");
        assert_eq!(meta.duration_ms, Some(12_500));
    }

    #[test]
    fn mp4_moov_at_end_needs_ranged_read() {
        let filler = 5 * 1024 * 1024;
        let mut spec = Movie::default();
        spec.filler = filler;
        spec.duration = 30_000;
        spec.creation = 3_855_218_400;
        let mp4 = movie(&spec);
        let mut source = Counting {
            inner: Cursor::new(mp4),
            read: 0,
        };

        let meta = parse(&mut source).unwrap();

        assert!(
            source.read < filler as u64 / 8,
            "read {} of {filler} bytes; the parser streamed the media data",
            source.read
        );
        assert_eq!(meta.duration_ms, Some(30_000));
        assert!(meta.taken.is_some());
    }

    const IDENTIFIER: &str = "6B5A1F3C-2D4E-4A7B-9C8D-0E1F2A3B4C5D";

    fn live_movie(identifier: &str) -> Vec<u8> {
        let mut spec = Movie::default();
        spec.brand = "qt  ";
        spec.content_identifier = Some(identifier);
        spec.filler = 64;
        movie(&spec)
    }

    #[test]
    fn quicktime_content_identifier() {
        let mov = live_movie(IDENTIFIER);

        assert_eq!(
            parse_bytes(&mov).unwrap().content_identifier.as_deref(),
            Some(IDENTIFIER)
        );
        assert_eq!(
            parse_bytes(&movie(&Movie::default()))
                .unwrap()
                .content_identifier,
            None
        );
    }

    #[test]
    fn malformed_keys_have_no_identifier() {
        let good = live_movie(IDENTIFIER);
        let at = |needle: &[u8]| {
            good.windows(needle.len())
                .position(|w| w == needle)
                .unwrap()
        };
        let mut bad_index = good.clone();
        let ilst = at(b"ilst") + 4;
        bad_index[ilst..ilst + 4].fill(0);
        bad_index[ilst + 3] = 2;
        let mut wrong_key = good.clone();
        let name = at(b"content.identifier");
        wrong_key[name] = b'X';
        let mut keys_oversized = good.clone();
        let keys = at(b"keys") - 4;
        keys_oversized[keys..keys + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        let mut data_oversized = good.clone();
        let data = at(b"data") - 4;
        data_oversized[data..data + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(
            content_identifier(&mut Cursor::new(&good)).as_deref(),
            Some(IDENTIFIER)
        );
        for mov in [
            good[..good.len() - 20].to_vec(),
            bad_index,
            wrong_key,
            keys_oversized,
            data_oversized,
            live_movie(&"a".repeat(65)),
            live_movie("has space"),
            live_movie(""),
        ] {
            assert_eq!(content_identifier(&mut Cursor::new(&mov)), None);
        }
    }
}

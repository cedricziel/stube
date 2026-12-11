//! Video container metadata (design D4), parsed by `nom-exif` from a seekable source so a
//! `moov` box at the end is reached with one seek instead of a full read.

use std::io::{Read, Seek};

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
    let movie_header = matches!(&header[4..], b"ftyp" | b"wide" | b"pnot" | b"mdat");
    let source =
        MediaSource::seekable(source).map_err(|error| ParseError::Malformed(error.to_string()))?;
    let track = MediaParser::new()
        .parse_track(source)
        .map_err(|error| ParseError::Malformed(error.to_string()))?;
    Ok(extract(&track, movie_header))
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
    }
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
}

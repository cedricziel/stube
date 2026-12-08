use std::io::{Read, Seek, SeekFrom};

use lofty::{
    config::ParsingMode,
    config::{GlobalOptions, ParseOptions, apply_global_options},
    file::{AudioFile, FileType, TaggedFileExt},
    id3::v2::{FrameFlags, SyncTextContentType, SynchronizedTextFrame, TimestampFormat},
    picture::PictureType,
    probe::Probe,
    tag::{ItemKey, Tag, TagType},
};

const MAX_ALLOCATION: usize = 64 * 1024 * 1024;
const MAX_METADATA_BYTES: usize = MAX_ALLOCATION * 3 / 8;
const MAX_PICTURE: usize = 20 * 1024 * 1024;
const MAX_SYNCED_LYRICS_BYTES: usize = 65_536;
const MAX_SYNCED_LYRICS_ENTRIES: usize = 8_192;
const MAX_ID3_FRAMES: usize = 4_096;
const MAX_ID3_PEAK_ALLOCATION: usize = MAX_METADATA_BYTES * 2 + MAX_ID3_FRAMES * 1024;
const _: () = assert!(MAX_ID3_PEAK_ALLOCATION <= MAX_ALLOCATION);
const MPEG_HEADER_SEARCH_BYTES: usize = 4096;
const MAX_MPEG_LEADING_PADDING: usize = 1024;

/// Metadata read from an audio container before normalisation.
#[expect(
    missing_docs,
    reason = "The field names mirror the module's tag schema."
)]
#[derive(Debug, Default, PartialEq)]
pub struct TrackTags {
    pub title: Option<String>,
    pub title_sort: Option<String>,
    pub artist_credit: Option<String>,
    pub artists: Vec<String>,
    /// Whether `artists` came from the single display-credit fallback.
    pub artists_from_credit: bool,
    pub artist_sorts: Vec<String>,
    pub album_artist_credit: Option<String>,
    pub album_artists: Vec<String>,
    /// Whether `album_artists` came from the single display-credit fallback.
    pub album_artists_from_credit: bool,
    pub album_artist_sorts: Vec<String>,
    pub album: Option<String>,
    pub album_sort: Option<String>,
    pub track_number: Option<String>,
    pub track_total: Option<String>,
    pub disc_number: Option<String>,
    pub disc_total: Option<String>,
    pub disc_subtitle: Option<String>,
    pub date: Option<String>,
    pub original_date: Option<String>,
    pub genres: Vec<String>,
    pub composers: Vec<String>,
    pub compilation: Option<String>,
    pub mbid_recording: Option<String>,
    pub mbid_track: Option<String>,
    pub mbid_release: Option<String>,
    pub mbid_release_group: Option<String>,
    pub mbid_artists: Vec<String>,
    pub mbid_album_artists: Vec<String>,
    pub release_types: Vec<String>,
    pub replay_gain: Vec<(String, String)>,
    pub lyrics: Option<String>,
    pub synced_lyrics: Option<String>,
    pub labels: Vec<String>,
    pub isrcs: Vec<String>,
    pub bpm: Option<String>,
    pub comment: Option<String>,
    pub explicit: Option<String>,
    pub pictures: Vec<EmbeddedPicture>,
}

/// An embedded image copied from the parsed tag, before artwork selection.
#[expect(
    missing_docs,
    reason = "The field names mirror the parsed picture data."
)]
#[derive(Debug, PartialEq)]
pub struct EmbeddedPicture {
    pub mime: Option<String>,
    pub picture_type: String,
    pub description: String,
    pub data: Vec<u8>,
}

/// Audio properties reported by the container parser.
#[expect(
    missing_docs,
    reason = "The field names mirror Lofty's audio properties."
)]
#[derive(Debug, Default, PartialEq)]
pub struct AudioProps {
    pub container: Option<String>,
    pub duration_ms: Option<u64>,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    /// Whether MP4 playback needs a seekable input because `moov` follows `mdat`.
    pub seekable_input_required: bool,
}

/// A malformed or unsupported audio container.
#[derive(Debug, PartialEq, Eq)]
pub struct TagReadError;

/// Reads tags from a seekable source. The caller runs this blocking parser in `spawn_blocking`.
///
/// # Errors
///
/// Returns `TagReadError` when the source is corrupt or its container cannot be identified.
pub fn read<R: Read + Seek>(source: &mut R) -> Result<(TrackTags, AudioProps), TagReadError> {
    let mut allocation = GlobalOptions::new();
    allocation.allocation_limit(MAX_ALLOCATION);
    apply_global_options(allocation);
    let (seekable_input_required, has_flac_after_id3, file_start, remaining) = {
        let mut budgeted = AggregateReader {
            inner: &mut *source,
            remaining: MAX_METADATA_BYTES,
        };
        let seekable_input_required = crate::normalise::mp4_moov_after_mdat(&mut budgeted);
        let has_flac_after_id3 = flac_after_id3(&mut budgeted)?;
        let file_start = if has_flac_after_id3 {
            budgeted.stream_position().map_err(|_| TagReadError)?
        } else {
            budgeted
                .seek(SeekFrom::Start(0))
                .map_err(|_| TagReadError)?;
            0
        };
        (
            seekable_input_required,
            has_flac_after_id3,
            file_start,
            budgeted.remaining,
        )
    };
    let (synced_lyrics, id3_safe) = read_synced_lyrics(source);
    if !id3_safe {
        return Err(TagReadError);
    }
    let (mut tags, file_type) = {
        let mut budgeted = AggregateReader {
            inner: &mut *source,
            remaining,
        };
        budgeted
            .seek(SeekFrom::Start(file_start))
            .map_err(|_| TagReadError)?;
        let probe = if has_flac_after_id3 {
            Probe::new(&mut budgeted).set_file_type(FileType::Flac)
        } else {
            Probe::new(&mut budgeted)
                .guess_file_type()
                .map_err(|_| TagReadError)?
        };
        let mut tagged = probe
            .options(ParseOptions::new().read_properties(false))
            .read()
            .map_err(|_| TagReadError)?;
        let file_type = tagged.file_type();
        (extract_tags(&mut tagged, file_type), file_type)
    };
    tags.synced_lyrics = synced_lyrics.or(tags.synced_lyrics);
    source
        .seek(SeekFrom::Start(file_start))
        .map_err(|_| TagReadError)?;
    let props_tagged = Probe::new(&mut *source)
        .set_file_type(file_type)
        .options(ParseOptions::new().read_tags(false))
        .read()
        .map_err(|_| TagReadError)?;
    let props = props_tagged.properties();
    let duration_ms = u64::try_from(props.duration().as_millis()).unwrap_or(u64::MAX);
    let audio = AudioProps {
        container: Some(format!("{file_type:?}").to_ascii_lowercase()),
        duration_ms: Some(duration_ms),
        bitrate_kbps: props.audio_bitrate(),
        sample_rate: props.sample_rate(),
        bit_depth: props.bit_depth(),
        channels: props.channels(),
        seekable_input_required,
    };
    Ok((tags, audio))
}

struct AggregateReader<'a, R> {
    inner: &'a mut R,
    remaining: usize,
}

impl<R: Read> Read for AggregateReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.remaining == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "metadata allocation budget exceeded",
            ));
        }
        let length = buffer.len().min(self.remaining);
        let read = self.inner.read(&mut buffer[..length])?;
        self.remaining -= read;
        Ok(read)
    }
}

impl<R: Seek> Seek for AggregateReader<'_, R> {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(position)
    }
}

fn extract_tags(tagged: &mut (impl TaggedFileExt + AudioFile), file_type: FileType) -> TrackTags {
    let mut tags = TrackTags::default();
    let tag_types: Vec<_> = tagged.tag_types().collect();
    let ordered = preferred_tags(tagged.tags(), file_type);
    tags.title = first(&ordered, ItemKey::TrackTitle);
    tags.title_sort = first(&ordered, ItemKey::TrackTitleSortOrder);
    tags.artist_credit = first(&ordered, ItemKey::TrackArtist);
    let (mut artists, mut artist_source) = values_with_source(&ordered, ItemKey::TrackArtists);
    let artists_from_credit = artists.is_empty();
    if artists_from_credit {
        (artists, artist_source) = values_with_source(&ordered, ItemKey::TrackArtist);
    }
    tags.artists = artists;
    tags.artists_from_credit = artists_from_credit;
    tags.artist_sorts = values(&ordered, ItemKey::TrackArtistSortOrder);
    tags.album_artist_credit = first(&ordered, ItemKey::AlbumArtist);
    let (mut album_artists, mut album_artist_source) =
        values_with_source(&ordered, ItemKey::AlbumArtists);
    let album_artists_from_credit = album_artists.is_empty();
    if album_artists_from_credit {
        (album_artists, album_artist_source) = values_with_source(&ordered, ItemKey::AlbumArtist);
    }
    tags.album_artists = album_artists;
    tags.album_artists_from_credit = album_artists_from_credit;
    tags.album_artist_sorts = values(&ordered, ItemKey::AlbumArtistSortOrder);
    tags.album = first(&ordered, ItemKey::AlbumTitle);
    tags.album_sort = first(&ordered, ItemKey::AlbumTitleSortOrder);
    tags.track_number = first(&ordered, ItemKey::TrackNumber);
    tags.track_total = first(&ordered, ItemKey::TrackTotal);
    tags.disc_number = first(&ordered, ItemKey::DiscNumber);
    tags.disc_total = first(&ordered, ItemKey::DiscTotal);
    tags.disc_subtitle = first(&ordered, ItemKey::SetSubtitle);
    tags.date = first(&ordered, ItemKey::RecordingDate);
    tags.original_date = first(&ordered, ItemKey::OriginalReleaseDate);
    tags.genres = values(&ordered, ItemKey::Genre);
    tags.composers = values(&ordered, ItemKey::Composer);
    tags.compilation = first(&ordered, ItemKey::FlagCompilation);
    tags.mbid_recording = first(&ordered, ItemKey::MusicBrainzRecordingId);
    tags.mbid_track = first(&ordered, ItemKey::MusicBrainzTrackId);
    tags.mbid_release = first(&ordered, ItemKey::MusicBrainzReleaseId);
    tags.mbid_release_group = first(&ordered, ItemKey::MusicBrainzReleaseGroupId);
    let (mut mbid_artists, artist_id_source) =
        values_with_source(&ordered, ItemKey::MusicBrainzArtistId);
    if !mbid_artists.is_empty() && artist_source.is_some() && artist_id_source != artist_source {
        mbid_artists.clear();
    }
    tags.mbid_artists = mbid_artists;
    let (mut mbid_album_artists, album_artist_id_source) =
        values_with_source(&ordered, ItemKey::MusicBrainzReleaseArtistId);
    if !mbid_album_artists.is_empty()
        && album_artist_source.is_some()
        && album_artist_id_source != album_artist_source
    {
        mbid_album_artists.clear();
    }
    tags.mbid_album_artists = mbid_album_artists;
    tags.release_types = values(&ordered, ItemKey::MusicBrainzReleaseType);
    tags.replay_gain = replay_gain_values(&ordered);
    tags.lyrics =
        first(&ordered, ItemKey::UnsyncLyrics).or_else(|| first(&ordered, ItemKey::Lyrics));
    tags.labels = values(&ordered, ItemKey::Label);
    tags.isrcs = values(&ordered, ItemKey::Isrc);
    tags.bpm = first(&ordered, ItemKey::Bpm).or_else(|| first(&ordered, ItemKey::IntegerBpm));
    tags.comment = first(&ordered, ItemKey::Comment);
    tags.explicit = first(&ordered, ItemKey::ParentalAdvisory);
    drop(ordered);
    tags.pictures = extract_pictures(tagged, tag_types, MAX_METADATA_BYTES);
    tags
}

fn replay_gain_values(tags: &[&Tag]) -> Vec<(String, String)> {
    [
        (ItemKey::ReplayGainTrackGain, "replaygain_track_gain"),
        (ItemKey::ReplayGainTrackPeak, "replaygain_track_peak"),
        (ItemKey::ReplayGainAlbumGain, "replaygain_album_gain"),
        (ItemKey::ReplayGainAlbumPeak, "replaygain_album_peak"),
        (ItemKey::R128TrackGain, "r128_track_gain"),
        (ItemKey::R128AlbumGain, "r128_album_gain"),
    ]
    .into_iter()
    .flat_map(|(key, name)| {
        values(tags, key)
            .into_iter()
            .map(move |value| (name.to_owned(), value))
    })
    .collect()
}

fn extract_pictures(
    tagged: &mut (impl TaggedFileExt + AudioFile),
    tag_types: Vec<TagType>,
    mut remaining: usize,
) -> Vec<EmbeddedPicture> {
    let mut pictures = Vec::new();
    for tag_type in tag_types {
        let Some(tag) = tagged.tag_mut(tag_type) else {
            continue;
        };
        while tag.picture_count() > 0 {
            let picture = tag.remove_picture(0);
            let mime = picture.mime_type().map(ToString::to_string);
            let picture_type = match picture.pic_type() {
                PictureType::CoverFront => "front".to_owned(),
                other => format!("{other:?}").to_ascii_lowercase(),
            };
            let description = picture.description().unwrap_or_default().to_owned();
            let data = picture.into_data();
            if data.len() > MAX_PICTURE || data.len() > remaining {
                continue;
            }
            remaining -= data.len();
            pictures.push(EmbeddedPicture {
                mime,
                picture_type,
                description,
                data,
            });
        }
    }
    pictures
}

fn preferred_tags(tags: &[Tag], file_type: FileType) -> Vec<&Tag> {
    let preferred = if file_type == FileType::Flac {
        TagType::VorbisComments
    } else {
        match file_type {
            FileType::Mp4 => TagType::Mp4Ilst,
            FileType::Mpeg | FileType::Aac => TagType::Id3v2,
            _ => tags.first().map_or(TagType::VorbisComments, Tag::tag_type),
        }
    };
    let mut ordered: Vec<_> = tags.iter().collect();
    ordered.sort_by_key(|tag| usize::from(tag.tag_type() != preferred));
    ordered
}

fn flac_after_id3<R: Read + Seek>(source: &mut R) -> Result<bool, TagReadError> {
    source.seek(SeekFrom::Start(0)).map_err(|_| TagReadError)?;
    let mut header = [0; 10];
    let bytes = source.read(&mut header).map_err(|_| TagReadError)?;
    if bytes != header.len() || &header[..3] != b"ID3" {
        source.seek(SeekFrom::Start(0)).map_err(|_| TagReadError)?;
        return Ok(false);
    }
    let size = header[6..10]
        .iter()
        .try_fold(0_u64, |size, byte| {
            (byte & 0x80 == 0).then_some((size << 7) | u64::from(*byte))
        })
        .ok_or(TagReadError)?;
    let offset = 10_u64
        .checked_add(size)
        .and_then(|offset| {
            offset.checked_add(u64::from(header[3] == 4 && header[5] & 0x10 != 0) * 10)
        })
        .filter(|offset| *offset <= MAX_ALLOCATION as u64)
        .ok_or(TagReadError)?;
    source
        .seek(SeekFrom::Start(offset))
        .map_err(|_| TagReadError)?;
    let mut magic = [0; 4];
    let matched = source.read_exact(&mut magic).is_ok() && &magic == b"fLaC";
    source
        .seek(SeekFrom::Start(if matched { offset } else { 0 }))
        .map_err(|_| TagReadError)?;
    Ok(matched)
}

fn first(tags: &[&Tag], key: ItemKey) -> Option<String> {
    tags.iter().find_map(|tag| {
        tag.get_strings(key)
            .find(|value| !value.trim().is_empty())
            .map(str::to_owned)
    })
}

fn values(tags: &[&Tag], key: ItemKey) -> Vec<String> {
    values_with_source(tags, key).0
}

fn values_with_source(tags: &[&Tag], key: ItemKey) -> (Vec<String>, Option<usize>) {
    tags.iter()
        .enumerate()
        .find_map(|(index, tag)| {
            let values: Vec<_> = tag.get_strings(key).map(str::to_owned).collect();
            values
                .iter()
                .any(|value| !value.trim().is_empty())
                .then_some((values, Some(index)))
        })
        .unwrap_or_default()
}

fn read_synced_lyrics<R: Read + Seek>(source: &mut R) -> (Option<String>, bool) {
    if source.seek(SeekFrom::Start(0)).is_err() {
        return (None, true);
    }
    let mut leading_padding = 0;
    loop {
        let mut byte = [0];
        if source.read_exact(&mut byte).is_err() {
            return (None, true);
        }
        if byte[0] != 0 {
            break;
        }
        leading_padding += 1;
        if leading_padding > MAX_MPEG_LEADING_PADDING {
            return (None, false);
        }
    }
    let Ok(position) = source.stream_position() else {
        return (None, true);
    };
    if source.seek(SeekFrom::Current(-1)).is_err() {
        return (None, true);
    }
    let mut magic = [0; 3];
    if source.read_exact(&mut magic).is_err() {
        return (None, true);
    }
    if &magic != b"ID3" {
        if source.seek(SeekFrom::Start(0)).is_err() {
            return (None, true);
        }
        return (None, true);
    }
    if position != 1 {
        return (None, false);
    }
    if source.seek(SeekFrom::Start(0)).is_err() {
        return (None, true);
    }
    let mut header = [0; 10];
    if source.read_exact(&mut header).is_err() {
        return (None, true);
    }
    if &header[..3] != b"ID3" || !matches!(header[3], 2..=4) {
        return (None, true);
    }
    let Some(size) = syncsafe_size(&header[6..10]) else {
        return (None, false);
    };
    if header[3] == 2 && header[5] & 0x40 != 0 {
        return (None, false);
    }
    if size > MAX_METADATA_BYTES {
        return (None, false);
    }
    let mut body = vec![0; size];
    if source.read_exact(&mut body).is_err() {
        return (None, false);
    }
    if matches!(header[3], 2 | 3) && header[5] & 0x80 != 0 {
        body = decode_unsynchronisation(&body);
    }
    if matches!(header[3], 3 | 4)
        && header[5] & 0x10 != 0
        && source.seek(SeekFrom::Current(10)).is_err()
    {
        return (None, false);
    }
    if !no_following_id3_tag(source) {
        return (None, false);
    }
    if !id3_body_within_allocation_budget(&body, header[3], header[5]) {
        return (None, false);
    }
    if header[3] == 2 {
        return (None, true);
    }
    (
        read_synced_lyrics_body(&body, header[3], header[5], source),
        true,
    )
}

fn no_following_id3_tag<R: Read + Seek>(source: &mut R) -> bool {
    let Ok(position) = source.stream_position() else {
        return false;
    };
    let mut prefix = [0; 3];
    let is_id3 = source.read_exact(&mut prefix).is_ok() && &prefix == b"ID3";
    source.seek(SeekFrom::Start(position)).is_ok() && !is_id3
}

fn id3_body_within_allocation_budget(body: &[u8], version: u8, header_flags: u8) -> bool {
    let mut offset = if header_flags & 0x40 != 0 {
        let Some(length_bytes) = body.get(..4) else {
            return false;
        };
        let length = if version == 4 {
            let Some(length) = syncsafe_size(length_bytes) else {
                return false;
            };
            length
        } else {
            let Ok(length_bytes) = <[u8; 4]>::try_from(length_bytes) else {
                return false;
            };
            let Ok(length) = usize::try_from(u32::from_be_bytes(length_bytes)) else {
                return false;
            };
            let Some(length) = length.checked_add(4) else {
                return false;
            };
            length
        };
        if length > body.len() {
            return false;
        }
        length
    } else {
        0
    };
    let mut frame_count = 0;
    let frame_header_size = if version == 2 { 6 } else { 10 };
    while offset
        .checked_add(frame_header_size)
        .is_some_and(|end| end <= body.len())
    {
        let frame_header = &body[offset..offset + frame_header_size];
        let frame_id_size = if version == 2 { 3 } else { 4 };
        if frame_header[..frame_id_size].iter().all(|byte| *byte == 0) {
            break;
        }
        let frame_size = if version == 4 {
            let Some(size) = syncsafe_size(&frame_header[4..8]) else {
                return false;
            };
            size
        } else if version == 2 {
            usize::from(frame_header[3]) << 16
                | usize::from(frame_header[4]) << 8
                | usize::from(frame_header[5])
        } else {
            let Ok(size_bytes) = <[u8; 4]>::try_from(&frame_header[4..8]) else {
                return false;
            };
            let Ok(size) = usize::try_from(u32::from_be_bytes(size_bytes)) else {
                return false;
            };
            size
        };
        let Some(frame_end) = offset
            .checked_add(frame_header_size)
            .and_then(|start| start.checked_add(frame_size))
        else {
            return false;
        };
        if frame_end > body.len() {
            return false;
        }
        let compressed = match version {
            3 => frame_header[9] & 0x80 != 0,
            4 => frame_header[9] & 0x08 != 0,
            _ => false,
        };
        if compressed {
            return false;
        }
        if version >= 3 && (frame_header[..4] == *b"CHAP" || frame_header[..4] == *b"CTOC") {
            return false;
        }
        frame_count += 1;
        if frame_count > MAX_ID3_FRAMES {
            return false;
        }
        offset = frame_end;
    }
    body[offset..].iter().all(|byte| *byte == 0)
}

fn read_synced_lyrics_body<R: Read>(
    body: &[u8],
    version: u8,
    header_flags: u8,
    source: &mut R,
) -> Option<String> {
    let mut offset = if header_flags & 0x40 != 0 {
        let length_bytes: [u8; 4] = body.get(..4)?.try_into().ok()?;
        let length = if version == 4 {
            syncsafe_size(&length_bytes)?
        } else {
            usize::try_from(u32::from_be_bytes(length_bytes))
                .ok()?
                .checked_add(4)?
        };
        if length > body.len() {
            return None;
        }
        length
    } else {
        0
    };
    while offset.checked_add(10)? <= body.len() {
        let frame_header = &body[offset..offset + 10];
        if frame_header[..4].iter().all(|byte| *byte == 0) {
            break;
        }
        let frame_size = if version == 4 {
            syncsafe_size(&frame_header[4..8])?
        } else {
            usize::try_from(u32::from_be_bytes(frame_header[4..8].try_into().ok()?)).ok()?
        };
        let frame_end = offset.checked_add(10)?.checked_add(frame_size)?;
        if frame_end > body.len() || frame_size > MAX_METADATA_BYTES {
            return None;
        }
        if &frame_header[..4] == b"SYLT" {
            let frame_data = &body[offset + 10..frame_end];
            if let Some(lyrics) =
                read_synced_lyrics_frame(frame_header, frame_data, version, header_flags, source)
            {
                return Some(lyrics);
            }
        }
        offset = frame_end;
    }
    None
}

fn read_synced_lyrics_frame<R: Read>(
    frame_header: &[u8],
    frame_data: &[u8],
    version: u8,
    header_flags: u8,
    source: &mut R,
) -> Option<String> {
    let flags = u16::from_be_bytes(frame_header.get(8..10)?.try_into().ok()?);
    let frame_flags = if version == 4 {
        FrameFlags::parse_id3v24(flags)
    } else {
        FrameFlags::parse_id3v23(flags)
    };
    if frame_flags.compression || frame_flags.encryption.is_some() {
        return None;
    }
    let decoded_frame_data;
    let frame_data = if version == 4 && (header_flags & 0x80 != 0 || frame_flags.unsynchronisation)
    {
        decoded_frame_data = decode_unsynchronisation(frame_data);
        decoded_frame_data.as_slice()
    } else {
        frame_data
    };
    let prefix_len = usize::from(frame_flags.grouping_identity.is_some())
        + 4 * usize::from(version == 4 && frame_flags.data_length_indicator.is_some());
    let frame_data = frame_data.get(prefix_len..)?;
    let frame_data = bound_synced_text_payload(frame_data)?;
    let parsed =
        SynchronizedTextFrame::parse(frame_data, ParsingMode::BestAttempt, frame_flags).ok()?;
    if parsed.content_type != SyncTextContentType::Lyrics || parsed.content.is_empty() {
        return None;
    }
    let mut lyrics = String::new();
    let mut mpeg_samples_per_frame = None;
    for (timestamp, text) in &parsed.content {
        let millis = match parsed.timestamp_format {
            TimestampFormat::MS => u64::from(*timestamp),
            TimestampFormat::MPEG => {
                let (samples, sample_rate) = mpeg_samples_per_frame
                    .get_or_insert_with(|| mpeg_frame_sample_count(source))
                    .as_ref()?;
                u64::from(*timestamp)
                    .saturating_mul(u64::from(*samples))
                    .saturating_mul(1000)
                    / u64::from(*sample_rate)
            }
        };
        let prefix = format!(
            "[{:02}:{:02}.{:02}]",
            millis / 60_000,
            millis / 1000 % 60,
            millis / 10 % 100
        );
        let newline_bytes = usize::from(!lyrics.is_empty());
        if lyrics.len() + newline_bytes + prefix.len() + text.len() > MAX_SYNCED_LYRICS_BYTES {
            break;
        }
        if !lyrics.is_empty() {
            lyrics.push('\n');
        }
        lyrics.push_str(&prefix);
        lyrics.push_str(text);
    }
    (!lyrics.is_empty()).then_some(lyrics)
}

fn decode_unsynchronisation(bytes: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut previous_was_ff = false;
    for byte in bytes.iter().copied() {
        if previous_was_ff && byte == 0 {
            previous_was_ff = false;
            continue;
        }
        decoded.push(byte);
        previous_was_ff = byte == 0xff;
    }
    decoded
}

fn bound_synced_text_payload(payload: &[u8]) -> Option<&[u8]> {
    let encoding = *payload.first()?;
    let mut position = terminated_text_end(payload, 6, encoding)?;
    let mut entries = 0;
    while position < payload.len() {
        let text_end = terminated_text_end(payload, position, encoding)?;
        let entry_end = text_end.checked_add(4)?;
        if entry_end > payload.len() {
            return None;
        }
        position = entry_end;
        entries += 1;
        if entries == MAX_SYNCED_LYRICS_ENTRIES {
            return Some(&payload[..position]);
        }
    }
    Some(payload)
}

fn terminated_text_end(payload: &[u8], start: usize, encoding: u8) -> Option<usize> {
    let text = payload.get(start..)?;
    match encoding {
        0 | 3 => text
            .iter()
            .position(|byte| *byte == 0)
            .map(|offset| start + offset + 1),
        1 | 2 => {
            let (pairs, _) = text.as_chunks::<2>();
            pairs
                .iter()
                .position(|pair| *pair == [0, 0])
                .map(|offset| start + offset * 2 + 2)
        }
        _ => None,
    }
}

fn mpeg_frame_sample_count<R: Read>(source: &mut R) -> Option<(u32, u32)> {
    let mut buffer = [0; MPEG_HEADER_SEARCH_BYTES + 3];
    let mut length = 0;
    let mut searched = 0;
    while searched < MPEG_HEADER_SEARCH_BYTES {
        let count = source.read(&mut buffer[length..]).ok()?;
        if count == 0 {
            return None;
        }
        length += count;
        searched += count;
        for header in buffer[..length].windows(4) {
            let bits = u32::from_be_bytes(header.try_into().ok()?);
            if let Some(frame) = parse_mpeg_frame_header(bits) {
                return Some(frame);
            }
        }
        let overlap = length.min(3);
        buffer.copy_within(length - overlap..length, 0);
        length = overlap;
    }
    None
}

fn parse_mpeg_frame_header(header: u32) -> Option<(u32, u32)> {
    let version = (header >> 19) & 0b11;
    let layer = (header >> 17) & 0b11;
    let bitrate_index = (header >> 12) & 0b1111;
    let sample_rate_index = (header >> 10) & 0b11;
    if header >> 21 != 0x7ff
        || version == 0b01
        || layer == 0
        || bitrate_index == 0
        || bitrate_index == 0b1111
        || sample_rate_index == 0b11
    {
        return None;
    }
    let base_sample_rate = [44_100, 48_000, 32_000][usize::try_from(sample_rate_index).ok()?];
    let sample_rate = match version {
        0b11 => base_sample_rate,
        0b10 => base_sample_rate / 2,
        0b00 => base_sample_rate / 4,
        _ => return None,
    };
    let samples_per_frame = match (version, layer) {
        (_, 0b11) => 384,
        (0b11, _) => 1152,
        (_, 0b01) => 576,
        _ => 1152,
    };
    Some((samples_per_frame, sample_rate))
}

fn syncsafe_size(bytes: &[u8]) -> Option<usize> {
    bytes.iter().try_fold(0_usize, |size, byte| {
        (byte & 0x80 == 0).then_some((size << 7) | usize::from(*byte))
    })
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read, Seek, SeekFrom};

    use crate::{config::MusicConfig, normalise::normalize};
    use lofty::{
        file::{FileType, TaggedFile},
        properties::FileProperties,
        tag::{ItemKey, ItemValue, Tag, TagItem, TagType},
    };

    use super::{TrackTags, extract_tags, read};

    const PICTURE_LIMIT: usize = 20 * 1024 * 1024;

    struct CountingCursor {
        inner: Cursor<Vec<u8>>,
        bytes_read: usize,
    }

    struct ReadBoundaryCursor {
        inner: Cursor<Vec<u8>>,
        boundary: u64,
        read_crossed_boundary: bool,
    }

    impl Read for ReadBoundaryCursor {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let start = self.inner.position();
            let read = self.inner.read(buffer)?;
            let end = start.saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
            self.read_crossed_boundary |= start <= self.boundary && end > self.boundary;
            Ok(read)
        }
    }

    impl Seek for ReadBoundaryCursor {
        fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
            self.inner.seek(position)
        }
    }

    impl Read for CountingCursor {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let read = self.inner.read(buffer)?;
            self.bytes_read += read;
            Ok(read)
        }
    }

    impl Seek for CountingCursor {
        fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
            self.inner.seek(position)
        }
    }

    fn parse(bytes: &[u8]) -> Result<(TrackTags, super::AudioProps), super::TagReadError> {
        read(&mut Cursor::new(bytes))
    }

    fn syncsafe(value: usize) -> [u8; 4] {
        [
            u8::try_from((value >> 21) & 0x7f).expect("syncsafe bytes fit in a byte"),
            u8::try_from((value >> 14) & 0x7f).expect("syncsafe bytes fit in a byte"),
            u8::try_from((value >> 7) & 0x7f).expect("syncsafe bytes fit in a byte"),
            u8::try_from(value & 0x7f).expect("syncsafe bytes fit in a byte"),
        ]
    }

    fn id3_frame(version: u8, id: [u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut frame = id.to_vec();
        if version == 4 {
            frame.extend_from_slice(&syncsafe(payload.len()));
        } else {
            let payload_len = u32::try_from(payload.len()).expect("test frame fits in u32");
            frame.extend_from_slice(&payload_len.to_be_bytes());
        }
        frame.extend_from_slice(&[0, 0]);
        frame.extend_from_slice(payload);
        frame
    }

    fn id3(version: u8, frames: &[Vec<u8>]) -> Vec<u8> {
        let body = frames.concat();
        let mut bytes = b"ID3".to_vec();
        bytes.extend_from_slice(&[version, 0, 0]);
        bytes.extend_from_slice(&syncsafe(body.len()));
        bytes.extend(body);
        bytes
    }

    fn id3v2_2(frames: &[Vec<u8>]) -> Vec<u8> {
        let body = frames.concat();
        let mut bytes = b"ID3".to_vec();
        bytes.extend_from_slice(&[2, 0, 0]);
        bytes.extend_from_slice(&syncsafe(body.len()));
        bytes.extend(body);
        bytes
    }

    fn id3v2_2_frame(id: [u8; 3], payload: &[u8]) -> Vec<u8> {
        let size = u32::try_from(payload.len()).expect("test frame fits in u32");
        let size_bytes = size.to_be_bytes();
        let mut frame = id.to_vec();
        frame.extend_from_slice(&size_bytes[1..]);
        frame.extend_from_slice(payload);
        frame
    }

    fn unsynchronised_id3(version: u8, payload: &[u8]) -> Vec<u8> {
        let unsynchronise = |bytes: &[u8]| {
            let mut encoded = Vec::with_capacity(bytes.len());
            for (index, byte) in bytes.iter().copied().enumerate() {
                encoded.push(byte);
                if byte == 0xff
                    && bytes
                        .get(index + 1)
                        .is_some_and(|next| *next == 0 || *next & 0xe0 == 0xe0)
                {
                    encoded.push(0);
                }
            }
            encoded
        };
        let body = if version == 3 {
            unsynchronise(&id3_frame(version, *b"SYLT", payload))
        } else {
            let encoded_payload = unsynchronise(payload);
            id3_frame(version, *b"SYLT", &encoded_payload)
        };
        let mut bytes = b"ID3".to_vec();
        bytes.extend_from_slice(&[version, 0, 0x80]);
        bytes.extend_from_slice(&syncsafe(body.len()));
        bytes.extend(body);
        bytes
    }

    fn text_frame(version: u8, id: [u8; 4], text: &[u8]) -> Vec<u8> {
        let mut payload = vec![if version == 4 { 3 } else { 0 }];
        payload.extend_from_slice(text);
        id3_frame(version, id, &payload)
    }

    fn mp3(bytes: Vec<u8>) -> Vec<u8> {
        let mut file = bytes;
        for _ in 0..2 {
            file.extend_from_slice(&[0xff, 0xfb, 0x90, 0x64]);
            file.resize(file.len() + 413, 0);
        }
        file
    }

    fn vorbis_comments(comments: &[&str]) -> Vec<u8> {
        let vendor = b"stube-test";
        let mut bytes = Vec::new();
        let vendor_len = u32::try_from(vendor.len()).expect("test vendor fits in u32");
        bytes.extend_from_slice(&vendor_len.to_le_bytes());
        bytes.extend_from_slice(vendor);
        let comment_count = u32::try_from(comments.len()).expect("test comments fit in u32");
        bytes.extend_from_slice(&comment_count.to_le_bytes());
        for comment in comments {
            let comment_bytes_len = u32::try_from(comment.len()).expect("test comment fits in u32");
            bytes.extend_from_slice(&comment_bytes_len.to_le_bytes());
            bytes.extend_from_slice(comment.as_bytes());
        }
        bytes
    }

    fn flac(comments: &[&str]) -> Vec<u8> {
        let mut bytes = b"fLaC".to_vec();
        bytes.extend_from_slice(&[0, 0, 0, 34]);
        let mut stream_info = [0_u8; 34];
        stream_info[0..2].copy_from_slice(&4096_u16.to_be_bytes());
        stream_info[2..4].copy_from_slice(&4096_u16.to_be_bytes());
        let properties = (44_100_u64 << 44) | (1 << 41) | (15 << 36) | 0xac44;
        stream_info[10..18].copy_from_slice(&properties.to_be_bytes());
        bytes.extend_from_slice(&stream_info);
        let block = vorbis_comments(comments);
        let length = block.len();
        bytes.extend_from_slice(&[
            0x84,
            u8::try_from(length >> 16).expect("test comment block fits in 24 bits"),
            u8::try_from((length >> 8) & 0xff).expect("test comment block byte fits"),
            u8::try_from(length & 0xff).expect("test comment block byte fits"),
        ]);
        bytes.extend_from_slice(&block);
        bytes
    }

    fn opus_page(packet: &[u8], serial: u32, sequence: u32, flags: u8) -> Vec<u8> {
        let mut page = b"OggS".to_vec();
        page.extend_from_slice(&[0, flags]);
        page.extend_from_slice(&0_u64.to_le_bytes());
        page.extend_from_slice(&serial.to_le_bytes());
        page.extend_from_slice(&sequence.to_le_bytes());
        page.extend_from_slice(&[0; 4]);
        page.push(1);
        page.push(u8::try_from(packet.len()).expect("test packet fits in one page segment"));
        page.extend_from_slice(packet);
        let checksum = ogg_crc(&page);
        page[22..26].copy_from_slice(&checksum.to_le_bytes());
        page
    }

    fn ogg_crc(bytes: &[u8]) -> u32 {
        let mut crc = 0_u32;
        for byte in bytes {
            crc ^= u32::from(*byte) << 24;
            for _ in 0..8 {
                crc = if crc & 0x8000_0000 != 0 {
                    (crc << 1) ^ 0x04c1_1db7
                } else {
                    crc << 1
                };
            }
        }
        crc
    }

    fn opus(comments: &[&str]) -> Vec<u8> {
        let mut head = b"OpusHead".to_vec();
        head.extend_from_slice(&[1, 2]);
        head.extend_from_slice(&0_u16.to_le_bytes());
        head.extend_from_slice(&48_000_u32.to_le_bytes());
        head.extend_from_slice(&0_i16.to_le_bytes());
        head.push(0);
        let mut tags = b"OpusTags".to_vec();
        tags.extend_from_slice(&vorbis_comments(comments));
        let mut bytes = opus_page(&head, 7, 0, 2);
        bytes.extend(opus_page(&tags, 7, 1, 0));
        bytes
    }

    #[test]
    fn id3v24_nul_separated_artists() {
        let tags = [text_frame(4, *b"TPE1", b"First Artist\0Second Artist")];
        let (tags, _) = parse(&mp3(id3(4, &tags))).unwrap();
        assert_eq!(tags.artists, ["First Artist", "Second Artist"]);
    }

    #[test]
    fn id3v23_txxx_musicbrainz_ids() {
        let user_text = |description: &str, value: &str| {
            let mut payload = vec![0];
            payload.extend_from_slice(description.as_bytes());
            payload.push(0);
            payload.extend_from_slice(value.as_bytes());
            id3_frame(3, *b"TXXX", &payload)
        };
        let frames = [
            user_text(
                "MusicBrainz Album Id",
                "11111111-1111-4111-8111-111111111111",
            ),
            user_text(
                "MusicBrainz Artist Id",
                "22222222-2222-4222-8222-222222222222",
            ),
        ];
        let (tags, _) = parse(&mp3(id3(3, &frames))).unwrap();
        assert_eq!(
            tags.mbid_release.as_deref(),
            Some("11111111-1111-4111-8111-111111111111")
        );
        assert_eq!(tags.mbid_artists, ["22222222-2222-4222-8222-222222222222"]);
    }

    #[test]
    fn id3_allocation_preflight_rejects_encrypted_frame_overrun() {
        let mut frame = id3_frame(4, *b"PRIV", &[]);
        frame[4..8].copy_from_slice(&syncsafe(super::MAX_METADATA_BYTES));
        frame[8..10].copy_from_slice(&0x0005_u16.to_be_bytes());

        assert!(!super::id3_body_within_allocation_budget(&frame, 4, 0));
    }

    #[test]
    fn read_rejects_id3_frames_exceeding_the_tag_body() {
        let mut frame = id3_frame(4, *b"PRIV", &[]);
        frame[4..8].copy_from_slice(&syncsafe(super::MAX_METADATA_BYTES));
        frame[8..10].copy_from_slice(&0x0005_u16.to_be_bytes());

        assert_eq!(parse(&mp3(id3(4, &[frame]))), Err(super::TagReadError));
    }

    #[test]
    fn read_rejects_second_id3_before_reading_its_encrypted_payload() {
        let mut picture = vec![0];
        picture.extend_from_slice(b"image/jpeg\0");
        picture.extend_from_slice(&[3, 0]);
        picture.resize(20 * 1024 * 1024, 0);
        let first = id3(4, &[id3_frame(4, *b"APIC", &picture)]);

        let mut encrypted_frame = id3_frame(4, *b"PRIV", &[]);
        encrypted_frame[4..8].copy_from_slice(&syncsafe(60 * 1024 * 1024));
        encrypted_frame[8..10].copy_from_slice(&0x0005_u16.to_be_bytes());
        let second = id3(4, &[encrypted_frame]);
        let encrypted_payload_offset =
            u64::try_from(first.len() + 10 + 10).expect("test input offset fits in u64");
        let bytes = mp3([first, second].concat());
        let mut source = ReadBoundaryCursor {
            inner: Cursor::new(bytes),
            boundary: encrypted_payload_offset,
            read_crossed_boundary: false,
        };

        assert_eq!(read(&mut source), Err(super::TagReadError));
        assert!(!source.read_crossed_boundary);
    }

    #[test]
    fn read_rejects_nested_encrypted_frame_before_reading_its_payload() {
        let mut picture = vec![0];
        picture.extend_from_slice(b"image/jpeg\0");
        picture.extend_from_slice(&[3, 0]);
        picture.extend_from_slice(&[0xff, 0xfb, 0x90, 0x64]);
        picture.resize(20 * 1024 * 1024, 0);
        let picture_frame = id3_frame(4, *b"APIC", &picture);

        let mut child_frame = id3_frame(4, *b"PRIV", &[1, 0, 0, 0, 1, b'x']);
        child_frame[4..8].copy_from_slice(&syncsafe(60 * 1024 * 1024));
        child_frame[8..10].copy_from_slice(&0x0005_u16.to_be_bytes());
        let mut chapter_payload = b"chapter\0".to_vec();
        chapter_payload.extend_from_slice(&[0; 16]);
        chapter_payload.extend_from_slice(&child_frame);
        let chapter_frame = id3_frame(4, *b"CHAP", &chapter_payload);
        let payload_offset =
            u64::try_from(1 + 10 + picture_frame.len() + 10 + b"chapter\0".len() + 16 + 10)
                .expect("test input offset fits in u64");
        let mut bytes = vec![0];
        bytes.extend(mp3(id3(4, &[picture_frame, chapter_frame])));
        let mut source = ReadBoundaryCursor {
            inner: Cursor::new(bytes),
            boundary: payload_offset,
            read_crossed_boundary: false,
        };

        assert!(read(&mut source).is_err());
        assert!(!source.read_crossed_boundary);
    }

    #[test]
    fn read_preflights_id3v2_2_frame_count() {
        let frame = id3v2_2_frame(*b"TT2", &[0, b'x']);
        let frames = vec![frame; super::MAX_ID3_FRAMES + 1];

        assert!(read(&mut Cursor::new(mp3(id3v2_2(&frames)))).is_err());
    }

    #[test]
    fn id3_allocation_preflight_bounds_frame_count() {
        let empty_frame = id3_frame(4, *b"PRIV", &[]);
        let body = empty_frame.repeat(super::MAX_ID3_FRAMES + 1);

        assert!(!super::id3_body_within_allocation_budget(&body, 4, 0));
    }

    #[test]
    fn id3_allocation_preflight_rejects_compressed_frames() {
        let mut frame = id3_frame(4, *b"PRIV", &[1, 2, 3, 4, 5]);
        frame[8..10].copy_from_slice(&0x0009_u16.to_be_bytes());

        assert!(!super::id3_body_within_allocation_budget(&frame, 4, 0));
    }

    #[test]
    fn preferred_id3v2_artist_does_not_merge_id3v1_fallback() {
        let mut bytes = mp3(id3(4, &[text_frame(4, *b"TPE1", b"Current")]));
        let mut id3v1 = [0_u8; 128];
        id3v1[..3].copy_from_slice(b"TAG");
        id3v1[33..36].copy_from_slice(b"Old");
        bytes.extend_from_slice(&id3v1);

        let (tags, _) = parse(&bytes).unwrap();

        assert_eq!(tags.artists, ["Current"]);
    }

    #[test]
    fn artist_value_selection_preserves_blank_positions() {
        let mut preferred = Tag::new(TagType::Id3v2);
        preferred.push_unchecked(TagItem::new(
            ItemKey::TrackArtists,
            ItemValue::Text("Alice".to_owned()),
        ));
        preferred.push_unchecked(TagItem::new(
            ItemKey::TrackArtists,
            ItemValue::Text(String::new()),
        ));
        preferred.push_unchecked(TagItem::new(
            ItemKey::TrackArtists,
            ItemValue::Text("Carol".to_owned()),
        ));

        assert_eq!(
            super::values(&[&preferred], ItemKey::TrackArtists),
            ["Alice", "", "Carol"]
        );
    }

    #[test]
    fn mp4_atom_scan_counts_toward_metadata_read_budget() {
        let atom_count = super::MAX_METADATA_BYTES / 8 + 1;
        let mut bytes = vec![0; atom_count * 8];
        let (atoms, _) = bytes.as_chunks_mut::<8>();
        for atom in atoms {
            atom[..4].copy_from_slice(&8_u32.to_be_bytes());
            atom[4..].copy_from_slice(b"free");
        }
        let mut source = CountingCursor {
            inner: Cursor::new(bytes),
            bytes_read: 0,
        };

        let _ = read(&mut source);

        assert!(source.bytes_read <= super::MAX_METADATA_BYTES);
    }

    #[test]
    fn artist_ids_from_a_different_tag_source_are_discarded() {
        let mut preferred = Tag::new(TagType::Id3v2);
        preferred.push_unchecked(TagItem::new(
            ItemKey::TrackArtists,
            ItemValue::Text("Current".to_owned()),
        ));
        let mut fallback = Tag::new(TagType::Id3v1);
        fallback.push_unchecked(TagItem::new(
            ItemKey::MusicBrainzArtistId,
            ItemValue::Text("11111111-1111-4111-8111-111111111111".to_owned()),
        ));
        let mut tagged = TaggedFile::new(
            FileType::Mpeg,
            FileProperties::default(),
            vec![preferred, fallback],
        );

        let extracted = extract_tags(&mut tagged, FileType::Mpeg);

        assert_eq!(extracted.artists, ["Current"]);
        assert_eq!(extracted.mbid_artists, Vec::<String>::new());
    }

    #[test]
    fn explicit_artist_lists_retain_provenance_when_credits_match() {
        let mut tag = Tag::new(TagType::Id3v2);
        for (key, value) in [
            (ItemKey::TrackArtists, "A; B"),
            (ItemKey::TrackArtist, "A; B"),
            (ItemKey::AlbumArtists, "C; D"),
            (ItemKey::AlbumArtist, "C; D"),
        ] {
            tag.push_unchecked(TagItem::new(key, ItemValue::Text(value.to_owned())));
        }
        let mut tagged = TaggedFile::new(FileType::Mpeg, FileProperties::default(), vec![tag]);

        let extracted = extract_tags(&mut tagged, FileType::Mpeg);

        assert_eq!(extracted.artists, ["A; B"]);
        assert_eq!(extracted.album_artists, ["C; D"]);
        assert!(!extracted.artists_from_credit);
        assert!(!extracted.album_artists_from_credit);

        let config = MusicConfig {
            artist_separators: vec![";".to_owned()],
            ..MusicConfig::default()
        };
        let normalized = normalize(extracted, &config);

        assert_eq!(normalized.artists, ["A; B"]);
        assert_eq!(normalized.album_artists, ["C; D"]);
    }

    #[test]
    fn single_artist_credits_are_marked_as_fallback_sources() {
        let mut tag = Tag::new(TagType::Id3v2);
        tag.push_unchecked(TagItem::new(
            ItemKey::TrackArtist,
            ItemValue::Text("A; B".to_owned()),
        ));
        tag.push_unchecked(TagItem::new(
            ItemKey::AlbumArtist,
            ItemValue::Text("C; D".to_owned()),
        ));
        let mut tagged = TaggedFile::new(FileType::Mpeg, FileProperties::default(), vec![tag]);

        let extracted = extract_tags(&mut tagged, FileType::Mpeg);

        assert_eq!(extracted.artists, ["A; B"]);
        assert_eq!(extracted.album_artists, ["C; D"]);
        assert!(extracted.artists_from_credit);
        assert!(extracted.album_artists_from_credit);

        let config = MusicConfig {
            artist_separators: vec![";".to_owned()],
            ..MusicConfig::default()
        };
        let normalized = normalize(extracted, &config);

        assert_eq!(normalized.artists, ["A", "B"]);
        assert_eq!(normalized.album_artists, ["C", "D"]);
    }

    #[test]
    fn id3_synchronized_lyrics_are_extracted() {
        let mut payload = vec![3];
        payload.extend_from_slice(b"eng");
        payload.extend_from_slice(&[2, 1, 0]);
        payload.extend_from_slice(b"First line\0");
        payload.extend_from_slice(&1000_u32.to_be_bytes());
        payload.extend_from_slice(b"Second line\0");
        payload.extend_from_slice(&2500_u32.to_be_bytes());
        let (tags, _) = parse(&mp3(id3(4, &[id3_frame(4, *b"SYLT", &payload)]))).unwrap();

        assert_eq!(
            tags.synced_lyrics.as_deref(),
            Some("[00:01.00]First line\n[00:02.50]Second line")
        );
    }

    #[test]
    fn id3v24_sylt_skips_group_and_data_length_prefixes() {
        let mut payload = vec![3];
        payload.extend_from_slice(b"eng");
        payload.extend_from_slice(&[2, 1, 0]);
        payload.extend_from_slice(b"Line\0");
        payload.extend_from_slice(&1000_u32.to_be_bytes());
        let mut frame_payload = vec![7];
        frame_payload.extend_from_slice(&syncsafe(payload.len()));
        frame_payload.extend_from_slice(&payload);
        let mut frame = id3_frame(4, *b"SYLT", &frame_payload);
        frame[8..10].copy_from_slice(&0x0041_u16.to_be_bytes());
        let (tags, _) = parse(&mp3(id3(4, &[frame]))).unwrap();

        assert_eq!(tags.synced_lyrics.as_deref(), Some("[00:01.00]Line"));
    }

    #[test]
    fn id3v23_sylt_skips_group_prefix() {
        let mut payload = vec![0];
        payload.extend_from_slice(b"eng");
        payload.extend_from_slice(&[2, 1, 0]);
        payload.extend_from_slice(b"Line\0");
        payload.extend_from_slice(&1000_u32.to_be_bytes());
        let mut frame_payload = vec![7];
        frame_payload.extend_from_slice(&payload);
        let mut frame = id3_frame(3, *b"SYLT", &frame_payload);
        frame[8..10].copy_from_slice(&0x0020_u16.to_be_bytes());
        let (tags, _) = parse(&mp3(id3(3, &[frame]))).unwrap();

        assert_eq!(tags.synced_lyrics.as_deref(), Some("[00:01.00]Line"));
    }

    #[test]
    fn id3_synchronized_lyrics_skip_non_lyrics_frames() {
        let sylt = |content_type: u8, descriptor: &[u8], text: &[u8]| {
            let mut payload = vec![3];
            payload.extend_from_slice(b"eng");
            payload.extend_from_slice(&[2, content_type]);
            payload.extend_from_slice(descriptor);
            payload.push(0);
            payload.extend_from_slice(text);
            payload.push(0);
            payload.extend_from_slice(&1000_u32.to_be_bytes());
            id3_frame(4, *b"SYLT", &payload)
        };
        let frames = [
            sylt(0, b"other", b"Not lyrics"),
            sylt(1, b"lyrics", b"Actual lyrics"),
        ];

        let (lyrics, safe) = super::read_synced_lyrics(&mut Cursor::new(mp3(id3(4, &frames))));

        assert!(safe);
        assert_eq!(lyrics.as_deref(), Some("[00:01.00]Actual lyrics"));
    }

    #[test]
    fn id3_mpeg_sync_timestamps_use_audio_frame_duration() {
        let mut payload = vec![3];
        payload.extend_from_slice(b"eng");
        payload.extend_from_slice(&[1, 1, 0]);
        payload.extend_from_slice(b"Line\0");
        payload.extend_from_slice(&75_u32.to_be_bytes());

        let (lyrics, safe) = super::read_synced_lyrics(&mut Cursor::new(mp3(id3(
            4,
            &[id3_frame(4, *b"SYLT", &payload)],
        ))));

        assert!(safe);
        assert_eq!(lyrics.as_deref(), Some("[00:01.95]Line"));
    }

    #[test]
    fn id3_unsynchronised_sylt_is_read_for_v23_and_v24() {
        let mut payload = vec![0];
        payload.extend_from_slice(b"eng");
        payload.extend_from_slice(&[2, 1, 0]);
        payload.extend_from_slice(&[0xff, 0xe0]);
        payload.push(0);
        payload.extend_from_slice(&1000_u32.to_be_bytes());

        for version in [3, 4] {
            let bytes = mp3(unsynchronised_id3(version, &payload));
            let (tags, _) = parse(&bytes).unwrap();

            assert_eq!(
                tags.synced_lyrics.as_deref(),
                Some("[00:01.00]ÿà"),
                "ID3v2.{version}"
            );
        }
    }

    #[test]
    fn id3_synchronized_lyrics_output_is_bounded_while_building() {
        let mut payload = vec![3];
        payload.extend_from_slice(b"eng");
        payload.extend_from_slice(&[2, 1, 0]);
        for _ in 0..1_500 {
            payload.extend_from_slice(&[b'x'; 50]);
            payload.push(0);
            payload.extend_from_slice(&1_u32.to_be_bytes());
        }
        let bytes = mp3(id3(4, &[id3_frame(4, *b"SYLT", &payload)]));

        let (lyrics, safe) = super::read_synced_lyrics(&mut Cursor::new(bytes));
        assert!(safe);
        let lyrics = lyrics.unwrap();

        assert!(lyrics.len() <= 65_536);
        assert!(lyrics.lines().count() < 1_500);
    }

    #[test]
    fn sylt_payload_is_bounded_before_entry_materialization() {
        let mut payload = vec![3];
        payload.extend_from_slice(b"eng");
        payload.extend_from_slice(&[2, 1, 0, 0]);
        for _ in 0..10_000 {
            payload.extend_from_slice(b"x\0");
            payload.extend_from_slice(&1_u32.to_be_bytes());
        }

        let bounded = super::bound_synced_text_payload(&payload).unwrap();

        assert!(bounded.len() < payload.len());
    }

    #[test]
    fn extracted_picture_payloads_obey_an_aggregate_budget() {
        let payload = |size: usize| {
            let mut picture = vec![0];
            picture.extend_from_slice(b"image/jpeg\0");
            picture.extend_from_slice(&[3, 0]);
            picture.resize(size, 0);
            id3_frame(4, *b"APIC", &picture)
        };
        let frames = [
            payload(10 * 1024 * 1024),
            payload(10 * 1024 * 1024),
            payload(10 * 1024 * 1024),
            payload(10 * 1024 * 1024),
        ];
        assert!(parse(&mp3(id3(4, &frames))).is_err());
    }

    #[test]
    fn vorbis_repeated_artist_and_genre() {
        let bytes = flac(&["ARTIST=First", "ARTIST=Second", "GENRE=Rock", "GENRE=Jazz"]);
        let (tags, _) = parse(&bytes).unwrap();
        assert_eq!(tags.artists, ["First", "Second"]);
        assert_eq!(tags.genres, ["Rock", "Jazz"]);
    }

    #[test]
    fn opus_r128_gain() {
        let (tags, _) = parse(&opus(&["R128_TRACK_GAIN=-256", "R128_ALBUM_GAIN=-512"])).unwrap();
        assert!(
            tags.replay_gain
                .contains(&("r128_track_gain".to_owned(), "-256".to_owned()))
        );
        assert!(
            tags.replay_gain
                .contains(&("r128_album_gain".to_owned(), "-512".to_owned()))
        );
    }

    #[test]
    fn mp4_trkn_disk_and_freeform_atoms() {
        let (tags, _) = parse(include_bytes!("../tests/fixtures/metadata.m4a")).unwrap();
        assert_eq!(tags.track_number.as_deref(), Some("3"));
        assert_eq!(tags.track_total.as_deref(), Some("12"));
        assert_eq!(tags.disc_number.as_deref(), Some("1"));
        assert_eq!(tags.disc_total.as_deref(), Some("2"));
        assert_eq!(tags.labels, ["Fixture Records"]);
    }

    #[test]
    fn flac_prefers_vorbis_over_id3() {
        let frames = [text_frame(4, *b"TIT2", b"ID3 title")];
        let mut bytes = id3(4, &frames);
        bytes.extend(flac(&["TITLE=Vorbis title", "ARTIST=Vorbis artist"]));
        let (tags, _) = parse(&bytes).unwrap();
        assert_eq!(tags.title.as_deref(), Some("Vorbis title"));
    }

    #[test]
    fn corrupt_id3_is_unreadable() {
        let bytes = b"ID3\x04\x00\x00\x00\x00\x00\x05TIT2";
        assert!(parse(bytes).is_err());
    }

    #[test]
    fn oversized_picture_is_skipped() {
        let mut picture = vec![0];
        picture.extend_from_slice(b"image/jpeg\0");
        picture.extend_from_slice(&[3, 0]);
        picture.resize(PICTURE_LIMIT + 32, 0);
        let frames = [id3_frame(4, *b"APIC", &picture)];
        let (tags, _) = parse(&mp3(id3(4, &frames))).unwrap();
        assert_eq!(tags.pictures, Vec::new());
    }
}

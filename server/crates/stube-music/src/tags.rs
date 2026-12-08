use std::io::{Read, Seek, SeekFrom};

use lofty::{
    config::{GlobalOptions, ParseOptions, apply_global_options},
    file::{AudioFile, FileType, TaggedFileExt},
    picture::PictureType,
    probe::Probe,
    tag::{ItemKey, Tag, TagType},
};

const MAX_ALLOCATION: usize = 64 * 1024 * 1024;
const MAX_PICTURE: usize = 20 * 1024 * 1024;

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
    pub artist_sorts: Vec<String>,
    pub album_artist_credit: Option<String>,
    pub album_artists: Vec<String>,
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
    let seekable_input_required = crate::normalise::mp4_moov_after_mdat(source);
    let options = ParseOptions::new();
    let has_flac_after_id3 = flac_after_id3(source)?;
    let probe = if has_flac_after_id3 {
        Probe::new(source).set_file_type(FileType::Flac)
    } else {
        Probe::new(source)
            .guess_file_type()
            .map_err(|_| TagReadError)?
    };
    let tagged = probe.options(options).read().map_err(|_| TagReadError)?;
    let tags = extract_tags(tagged.tags(), tagged.file_type());
    let props = tagged.properties();
    let duration_ms = u64::try_from(props.duration().as_millis()).unwrap_or(u64::MAX);
    let audio = AudioProps {
        container: Some(format!("{:?}", tagged.file_type()).to_ascii_lowercase()),
        duration_ms: Some(duration_ms),
        bitrate_kbps: props.audio_bitrate(),
        sample_rate: props.sample_rate(),
        bit_depth: props.bit_depth(),
        channels: props.channels(),
        seekable_input_required,
    };
    Ok((tags, audio))
}

fn extract_tags(tag_list: &[Tag], file_type: FileType) -> TrackTags {
    let mut tags = TrackTags::default();
    let ordered = preferred_tags(tag_list, file_type);
    tags.title = first(&ordered, ItemKey::TrackTitle);
    tags.title_sort = first(&ordered, ItemKey::TrackTitleSortOrder);
    tags.artist_credit = first(&ordered, ItemKey::TrackArtist);
    tags.artists = values(&ordered, ItemKey::TrackArtists);
    if tags.artists.is_empty() {
        tags.artists = values(&ordered, ItemKey::TrackArtist);
    }
    tags.artist_sorts = values(&ordered, ItemKey::TrackArtistSortOrder);
    tags.album_artist_credit = first(&ordered, ItemKey::AlbumArtist);
    tags.album_artists = values(&ordered, ItemKey::AlbumArtists);
    if tags.album_artists.is_empty() {
        tags.album_artists = values(&ordered, ItemKey::AlbumArtist);
    }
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
    tags.mbid_artists = values(&ordered, ItemKey::MusicBrainzArtistId);
    tags.mbid_album_artists = values(&ordered, ItemKey::MusicBrainzReleaseArtistId);
    tags.release_types = values(&ordered, ItemKey::MusicBrainzReleaseType);
    for (key, name) in [
        (ItemKey::ReplayGainTrackGain, "replaygain_track_gain"),
        (ItemKey::ReplayGainTrackPeak, "replaygain_track_peak"),
        (ItemKey::ReplayGainAlbumGain, "replaygain_album_gain"),
        (ItemKey::ReplayGainAlbumPeak, "replaygain_album_peak"),
    ] {
        tags.replay_gain.extend(
            values(&ordered, key)
                .into_iter()
                .map(|value| (name.to_owned(), value)),
        );
    }
    for (key, name) in [
        (ItemKey::R128TrackGain, "r128_track_gain"),
        (ItemKey::R128AlbumGain, "r128_album_gain"),
    ] {
        tags.replay_gain.extend(
            values(&ordered, key)
                .into_iter()
                .map(|value| (name.to_owned(), value)),
        );
    }
    tags.lyrics =
        first(&ordered, ItemKey::UnsyncLyrics).or_else(|| first(&ordered, ItemKey::Lyrics));
    tags.labels = values(&ordered, ItemKey::Label);
    tags.isrcs = values(&ordered, ItemKey::Isrc);
    tags.bpm = first(&ordered, ItemKey::Bpm).or_else(|| first(&ordered, ItemKey::IntegerBpm));
    tags.comment = first(&ordered, ItemKey::Comment);
    tags.explicit = first(&ordered, ItemKey::ParentalAdvisory);
    for tag in &ordered {
        for picture in tag
            .pictures()
            .iter()
            .filter(|picture| picture.data().len() <= MAX_PICTURE)
        {
            tags.pictures.push(EmbeddedPicture {
                mime: picture.mime_type().map(ToString::to_string),
                picture_type: match picture.pic_type() {
                    PictureType::CoverFront => "front".to_owned(),
                    other => format!("{other:?}").to_ascii_lowercase(),
                },
                description: picture.description().unwrap_or_default().to_owned(),
                data: picture.data().to_vec(),
            });
        }
    }
    tags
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
    tags.iter()
        .flat_map(|tag| tag.get_strings(key))
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::{TrackTags, read};

    const PICTURE_LIMIT: usize = 20 * 1024 * 1024;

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

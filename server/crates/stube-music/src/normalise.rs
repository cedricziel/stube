//! Stable, bounded normalization of raw audio metadata.

use std::io::{Read, Seek, SeekFrom};

use crate::{config::MusicConfig, tags::TrackTags};
use caseless::Caseless;
use unicode_normalization::UnicodeNormalization;

/// Cleans parsed tag values and applies configured artist-credit rules.
pub fn normalize(mut tags: TrackTags, config: &MusicConfig) -> TrackTags {
    macro_rules! text_fields { ($($field:ident => $limit:expr),+ $(,)?) => { $(tags.$field = clean(tags.$field, $limit);)+ }; }
    text_fields!(
        title => 1024, title_sort => 1024, artist_credit => 1024,
        album_artist_credit => 1024, album => 1024, album_sort => 1024,
        track_number => 1024, track_total => 1024, disc_number => 1024,
        disc_total => 1024, disc_subtitle => 1024, date => 1024,
        original_date => 1024, compilation => 1024, mbid_recording => 1024,
        mbid_track => 1024, mbid_release => 1024, mbid_release_group => 1024,
        lyrics => 65536, synced_lyrics => 65536, comment => 2048,
        bpm => 1024, explicit => 1024,
    );
    macro_rules! list_fields { ($($field:ident),+ $(,)?) => { $(tags.$field = clean_values(tags.$field);)+ }; }
    list_fields!(
        artists,
        artist_sorts,
        album_artists,
        album_artist_sorts,
        genres,
        composers,
        mbid_artists,
        mbid_album_artists,
        release_types,
        labels,
        isrcs
    );
    tags.replay_gain = tags
        .replay_gain
        .into_iter()
        .filter_map(|(key, value)| Some((clean(Some(key), 1024)?, clean(Some(value), 1024)?)))
        .collect();
    if tags.artists.is_empty() {
        tags.artists = tags
            .artist_credit
            .as_deref()
            .map(|credit| split_credit(credit, &config.artist_separators))
            .unwrap_or_default();
    }
    if tags.album_artists.is_empty() {
        tags.album_artists = tags
            .album_artist_credit
            .as_deref()
            .map(|credit| split_credit(credit, &config.artist_separators))
            .unwrap_or_default();
    }
    if tags.mbid_artists.len() != tags.artists.len() {
        tags.mbid_artists.clear();
    }
    if tags.mbid_album_artists.len() != tags.album_artists.len() {
        tags.mbid_album_artists.clear();
    }
    if tags.title_sort.is_none() {
        tags.title_sort = tags
            .title
            .as_deref()
            .map(|title| sort_name(title, &config.ignored_articles));
    }
    if tags.artist_sorts.is_empty() {
        tags.artist_sorts = tags
            .artists
            .iter()
            .map(|artist| sort_name(artist, &config.ignored_articles))
            .collect();
    }
    if tags.album_artist_sorts.is_empty() {
        tags.album_artist_sorts = tags
            .album_artists
            .iter()
            .map(|artist| sort_name(artist, &config.ignored_articles))
            .collect();
    }
    if tags.synced_lyrics.is_none() && tags.lyrics.as_deref().is_some_and(is_lrc) {
        tags.synced_lyrics = tags.lyrics.take();
    }
    tags
}

/// Moves a leading ignored article to the end of a display sort name.
#[must_use]
pub fn sort_name(name: &str, ignored_articles: &[String]) -> String {
    let trimmed = name.trim();
    ignored_articles
        .iter()
        .find_map(|article| {
            let (prefix, rest) = trimmed.split_at_checked(article.len())?;
            (prefix.eq_ignore_ascii_case(article)
                && rest.chars().next().is_some_and(char::is_whitespace))
            .then(|| format!("{}, {}", rest.trim(), prefix))
        })
        .unwrap_or_else(|| trimmed.to_owned())
}

/// Builds a NFKC, case-folded, whitespace-collapsed comparison key.
#[must_use]
pub fn key(value: &str) -> String {
    let mut output = String::new();
    let mut spacing = false;
    for character in value.nfkc().default_case_fold() {
        if character.is_whitespace() {
            spacing = !output.is_empty();
        } else {
            if spacing {
                output.push(' ');
                spacing = false;
            }
            output.push(character);
        }
    }
    output
}

/// Reports whether a top-level MP4 `moov` atom follows its `mdat` atom.
///
/// The function reads atom headers and seeks over media payloads.
pub fn mp4_moov_after_mdat<R: Read + Seek>(source: &mut R) -> bool {
    let Ok(original) = source.stream_position() else {
        return false;
    };
    let result = mp4_moov_after_mdat_inner(source);
    let _ = source.seek(SeekFrom::Start(original));
    result
}

fn mp4_moov_after_mdat_inner<R: Read + Seek>(source: &mut R) -> bool {
    let Ok(length) = source.seek(SeekFrom::End(0)) else {
        return false;
    };
    if source.seek(SeekFrom::Start(0)).is_err() {
        return false;
    }
    let (mut position, mut saw_media) = (0_u64, false);
    while position.checked_add(8).is_some_and(|end| end <= length) {
        if source.seek(SeekFrom::Start(position)).is_err() {
            return false;
        }
        let mut header = [0; 16];
        if source.read_exact(&mut header[..8]).is_err() {
            return false;
        }
        let size32 = u64::from(u32::from_be_bytes([
            header[0], header[1], header[2], header[3],
        ]));
        let kind = [header[4], header[5], header[6], header[7]];
        let (size, header_size) = if size32 == 1 {
            if source.read_exact(&mut header[8..16]).is_err() {
                return false;
            }
            (
                u64::from_be_bytes([
                    header[8], header[9], header[10], header[11], header[12], header[13],
                    header[14], header[15],
                ]),
                16,
            )
        } else if size32 == 0 {
            (length - position, 8)
        } else {
            (size32, 8)
        };
        if size < header_size || position.checked_add(size).is_none_or(|end| end > length) {
            return false;
        }
        if kind == *b"moov" {
            return saw_media;
        }
        if kind == *b"mdat" {
            saw_media = true;
        }
        position += size;
    }
    false
}

fn clean(value: Option<String>, max_bytes: usize) -> Option<String> {
    let value = value?;
    let mut cleaned = String::new();
    for character in value.split('\0').next()?.chars() {
        if !character.is_control() || matches!(character, '\n' | '\r' | '\t') {
            if cleaned.len() + character.len_utf8() > max_bytes {
                break;
            }
            cleaned.push(character);
        }
    }
    let cleaned = cleaned.trim().to_owned();
    (!cleaned.is_empty()).then_some(cleaned)
}

fn clean_values(values: Vec<String>) -> Vec<String> {
    values
        .into_iter()
        .flat_map(|value| {
            value
                .split('\0')
                .filter_map(|part| clean(Some(part.to_owned()), 1024))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn split_credit(credit: &str, separators: &[String]) -> Vec<String> {
    let mut values = clean_values(vec![credit.to_owned()]);
    for separator in separators {
        values = values
            .into_iter()
            .flat_map(|value| {
                value
                    .split(separator)
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect();
    }
    clean_values(values)
}

fn is_lrc(value: &str) -> bool {
    value.lines().any(|line| {
        let Some((timestamp, _)) = line
            .trim()
            .strip_prefix('[')
            .and_then(|line| line.split_once(']'))
        else {
            return false;
        };
        let mut parts = timestamp.split(':');
        parts
            .next()
            .is_some_and(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
            && parts.next().is_some_and(|part| {
                part.split('.').all(|section| {
                    !section.is_empty() && section.bytes().all(|byte| byte.is_ascii_digit())
                })
            })
    })
}

#[cfg(test)]
mod tests {
    use super::{key, mp4_moov_after_mdat, normalize, sort_name};
    use crate::{config::MusicConfig, tags::TrackTags};

    fn tags(artist: &str) -> TrackTags {
        TrackTags {
            artist_credit: Some(artist.to_owned()),
            ..TrackTags::default()
        }
    }

    #[test]
    fn featuring_not_split_by_default() {
        let result = normalize(tags("Santana feat. Rob Thomas"), &MusicConfig::default());
        assert_eq!(result.artists, ["Santana feat. Rob Thomas"]);
    }

    #[test]
    fn configured_separator_splits() {
        let config = MusicConfig {
            artist_separators: vec![" feat. ".to_owned()],
            ..MusicConfig::default()
        };
        let result = normalize(tags("Santana feat. Rob Thomas"), &config);
        assert_eq!(result.artists, ["Santana", "Rob Thomas"]);
    }

    #[test]
    fn mbid_count_mismatch_is_ignored() {
        let tags = TrackTags {
            artists: vec!["First".to_owned(), "Second".to_owned()],
            mbid_artists: vec!["22222222-2222-4222-8222-222222222222".to_owned()],
            ..TrackTags::default()
        };
        assert_eq!(
            normalize(tags, &MusicConfig::default()).mbid_artists,
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_beatles_sorts_as_beatles_the() {
        let result = sort_name(
            "The Beatles",
            &["The".to_owned(), "A".to_owned(), "An".to_owned()],
        );
        assert_eq!(result, "Beatles, The");
    }

    #[test]
    fn lrc_text_becomes_synced_lyrics() {
        let tags = TrackTags {
            lyrics: Some("[00:01.00]First line\n[00:02.00]Second".to_owned()),
            ..TrackTags::default()
        };
        let result = normalize(tags, &MusicConfig::default());
        assert_eq!(
            result.synced_lyrics.as_deref(),
            Some("[00:01.00]First line\n[00:02.00]Second")
        );
        assert!(result.lyrics.is_none());
    }

    #[test]
    fn m4a_moov_at_end_requires_seekable_input() {
        let atom = |kind: &[u8; 4]| {
            let mut value = 8_u32.to_be_bytes().to_vec();
            value.extend_from_slice(kind);
            value
        };
        let mut bytes = atom(b"ftyp");
        bytes.extend(atom(b"mdat"));
        bytes.extend(atom(b"moov"));
        assert!(mp4_moov_after_mdat(&mut std::io::Cursor::new(bytes)));
    }

    #[test]
    fn keys_use_nfkc_case_and_collapsed_whitespace() {
        assert_eq!(key("  Café   MIXED "), "café mixed");
        assert_eq!(key("Straße"), "strasse");
    }
}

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
        comment => 2048,
        bpm => 1024, explicit => 1024,
    );
    tags.lyrics = clean_lyrics(tags.lyrics, 65536);
    tags.synced_lyrics = clean_lyrics(tags.synced_lyrics, 65536);
    let (artists, artist_entries_unchanged) = clean_values_with_positions(tags.artists);
    tags.artists = artists;
    let (mbid_artists, artist_ids_positions_preserved) =
        clean_values_with_positions(tags.mbid_artists);
    tags.mbid_artists = mbid_artists;
    let (album_artists, album_artist_entries_unchanged) =
        clean_values_with_positions(tags.album_artists);
    tags.album_artists = album_artists;
    let (mbid_album_artists, album_artist_ids_positions_preserved) =
        clean_values_with_positions(tags.mbid_album_artists);
    tags.mbid_album_artists = mbid_album_artists;
    macro_rules! list_fields { ($($field:ident),+ $(,)?) => { $(tags.$field = clean_values(tags.$field);)+ }; }
    list_fields!(
        artist_sorts,
        album_artist_sorts,
        genres,
        composers,
        release_types,
        labels,
        isrcs
    );
    let artist_positions_preserved = artist_entries_unchanged && artist_ids_positions_preserved;
    let album_artist_positions_preserved =
        album_artist_entries_unchanged && album_artist_ids_positions_preserved;
    tags.replay_gain = tags
        .replay_gain
        .into_iter()
        .filter_map(|(key, value)| Some((clean(Some(key), 1024)?, clean(Some(value), 1024)?)))
        .collect();
    normalize_artist_names(
        &mut tags.artists,
        tags.artist_credit.as_deref(),
        tags.artists_from_credit,
        &config.artist_separators,
    );
    normalize_artist_names(
        &mut tags.album_artists,
        tags.album_artist_credit.as_deref(),
        tags.album_artists_from_credit,
        &config.artist_separators,
    );
    if !artist_positions_preserved || tags.mbid_artists.len() != tags.artists.len() {
        tags.mbid_artists.clear();
    }
    if !album_artist_positions_preserved
        || tags.mbid_album_artists.len() != tags.album_artists.len()
    {
        tags.mbid_album_artists.clear();
    }
    if tags.title_sort.is_none() {
        tags.title_sort = tags
            .title
            .as_deref()
            .map(|title| bounded_sort_name(title, &config.ignored_articles));
    }
    if tags.album_sort.is_none() {
        tags.album_sort = tags
            .album
            .as_deref()
            .map(|album| bounded_sort_name(album, &config.ignored_articles));
    }
    if tags.artist_sorts.is_empty() {
        tags.artist_sorts = tags
            .artists
            .iter()
            .map(|artist| bounded_sort_name(artist, &config.ignored_articles))
            .collect();
    }
    if tags.album_artist_sorts.is_empty() {
        tags.album_artist_sorts = tags
            .album_artists
            .iter()
            .map(|artist| bounded_sort_name(artist, &config.ignored_articles))
            .collect();
    }
    if tags.synced_lyrics.is_none() && tags.lyrics.as_deref().is_some_and(is_lrc) {
        tags.synced_lyrics = tags.lyrics.take();
    }
    tags
}

fn normalize_artist_names(
    names: &mut Vec<String>,
    credit: Option<&str>,
    from_credit: bool,
    separators: &[String],
) {
    if names.is_empty() {
        *names = credit
            .map(|credit| split_credit(credit, separators))
            .unwrap_or_default();
    } else if from_credit && names.len() == 1 && !separators.is_empty() {
        *names = split_credit(&names[0], separators);
    }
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
    for character in value.nfkc().default_case_fold().nfkc() {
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
    clean_text(value, max_bytes, false)
}

fn clean_lyrics(value: Option<String>, max_bytes: usize) -> Option<String> {
    clean_text(value, max_bytes, true)
}

fn clean_text(
    value: Option<String>,
    max_bytes: usize,
    preserve_line_breaks: bool,
) -> Option<String> {
    let value = value?;
    let mut cleaned = String::new();
    for character in value.split('\0').next()?.chars() {
        if !character.is_control() || (preserve_line_breaks && matches!(character, '\n' | '\r')) {
            if cleaned.len() + character.len_utf8() > max_bytes {
                break;
            }
            cleaned.push(character);
        }
    }
    let cleaned = cleaned.trim().to_owned();
    (!cleaned.is_empty()).then_some(cleaned)
}

fn bounded_sort_name(name: &str, ignored_articles: &[String]) -> String {
    clean(Some(sort_name(name, ignored_articles)), 1024).unwrap_or_default()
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

fn clean_values_with_positions(values: Vec<String>) -> (Vec<String>, bool) {
    let mut cleaned = Vec::new();
    let mut positions_preserved = true;
    for value in values {
        let parts: Vec<_> = value
            .split('\0')
            .filter_map(|part| clean(Some(part.to_owned()), 1024))
            .collect();
        positions_preserved &= parts.len() == 1 && parts[0] == value;
        cleaned.extend(parts);
    }
    (cleaned, positions_preserved)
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
    fn configured_separator_splits_a_reader_populated_single_artist() {
        let credit = "Santana feat. Rob Thomas";
        let tags = TrackTags {
            artist_credit: Some(credit.to_owned()),
            artists: vec![credit.to_owned()],
            artists_from_credit: true,
            ..TrackTags::default()
        };
        let config = MusicConfig {
            artist_separators: vec![" feat. ".to_owned()],
            ..MusicConfig::default()
        };

        assert_eq!(normalize(tags, &config).artists, ["Santana", "Rob Thomas"]);
    }

    #[test]
    fn configured_separator_preserves_explicit_single_artist_name() {
        let tags = TrackTags {
            artist_credit: Some("Display Credit".to_owned()),
            artists: vec!["Canonical Name".to_owned()],
            album_artist_credit: Some("Display Album Credit".to_owned()),
            album_artists: vec!["Canonical Album Name".to_owned()],
            ..TrackTags::default()
        };
        let config = MusicConfig {
            artist_separators: vec![";".to_owned()],
            ..MusicConfig::default()
        };

        let result = normalize(tags, &config);

        assert_eq!(result.artists, ["Canonical Name"]);
        assert_eq!(result.album_artists, ["Canonical Album Name"]);
    }

    #[test]
    fn configured_separator_preserves_explicit_singletons_equal_to_display_credits() {
        let tags = TrackTags {
            artist_credit: Some("A; B".to_owned()),
            artists: vec!["A; B".to_owned()],
            mbid_artists: vec!["11111111-1111-4111-8111-111111111111".to_owned()],
            album_artist_credit: Some("C; D".to_owned()),
            album_artists: vec!["C; D".to_owned()],
            mbid_album_artists: vec!["22222222-2222-4222-8222-222222222222".to_owned()],
            ..TrackTags::default()
        };
        let config = MusicConfig {
            artist_separators: vec![";".to_owned()],
            ..MusicConfig::default()
        };

        let result = normalize(tags, &config);

        assert_eq!(result.artists, ["A; B"]);
        assert_eq!(
            result.mbid_artists,
            ["11111111-1111-4111-8111-111111111111"]
        );
        assert_eq!(result.album_artists, ["C; D"]);
        assert_eq!(
            result.mbid_album_artists,
            ["22222222-2222-4222-8222-222222222222"]
        );
    }

    #[test]
    fn differing_display_credits_preserve_explicit_artist_mbid_pairs() {
        let tags = TrackTags {
            artist_credit: Some("Bob".to_owned()),
            artists: vec!["Alice".to_owned()],
            mbid_artists: vec!["11111111-1111-4111-8111-111111111111".to_owned()],
            album_artist_credit: Some("Display Album Artist".to_owned()),
            album_artists: vec!["Canonical Album Artist".to_owned()],
            mbid_album_artists: vec!["22222222-2222-4222-8222-222222222222".to_owned()],
            ..TrackTags::default()
        };
        let config = MusicConfig {
            artist_separators: vec![";".to_owned()],
            ..MusicConfig::default()
        };

        let result = normalize(tags, &config);

        assert_eq!(result.artists, ["Alice"]);
        assert_eq!(
            result.mbid_artists,
            ["11111111-1111-4111-8111-111111111111"]
        );
        assert_eq!(result.album_artists, ["Canonical Album Artist"]);
        assert_eq!(
            result.mbid_album_artists,
            ["22222222-2222-4222-8222-222222222222"]
        );
    }

    #[test]
    fn configured_separator_splits_a_reader_populated_single_album_artist() {
        let credit = "Santana feat. Rob Thomas";
        let tags = TrackTags {
            album_artist_credit: Some(credit.to_owned()),
            album_artists: vec![credit.to_owned()],
            album_artists_from_credit: true,
            ..TrackTags::default()
        };
        let config = MusicConfig {
            artist_separators: vec![" feat. ".to_owned()],
            ..MusicConfig::default()
        };

        assert_eq!(
            normalize(tags, &config).album_artists,
            ["Santana", "Rob Thomas"]
        );
    }

    #[test]
    fn configured_separator_preserves_explicit_multiple_artists() {
        let tags = TrackTags {
            artist_credit: Some("Santana feat. Rob Thomas".to_owned()),
            artists: vec!["Santana feat.".to_owned(), "Rob Thomas".to_owned()],
            ..TrackTags::default()
        };
        let config = MusicConfig {
            artist_separators: vec![" feat. ".to_owned()],
            ..MusicConfig::default()
        };

        assert_eq!(
            normalize(tags, &config).artists,
            ["Santana feat.", "Rob Thomas"]
        );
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
    fn cleaning_an_artist_invalidates_its_positional_mbid_pairs() {
        let tags = TrackTags {
            artists: vec![
                "Alice".to_owned(),
                "\u{0001}".to_owned(),
                "Carol".to_owned(),
            ],
            mbid_artists: vec![
                "11111111-1111-4111-8111-111111111111".to_owned(),
                "22222222-2222-4222-8222-222222222222".to_owned(),
                "\u{0001}".to_owned(),
            ],
            ..TrackTags::default()
        };

        let result = normalize(tags, &MusicConfig::default());

        assert_eq!(result.artists, ["Alice", "Carol"]);
        assert_eq!(result.mbid_artists, Vec::<String>::new());
    }

    #[test]
    fn dropping_and_splitting_artist_values_invalidates_mbid_pairs() {
        let tags = TrackTags {
            artists: vec![
                "Alice".to_owned(),
                "\u{0001}".to_owned(),
                "Carol\0Dave".to_owned(),
            ],
            album_artists: vec![
                "First Album Artist".to_owned(),
                "\u{0001}".to_owned(),
                "Second\0Third Album Artist".to_owned(),
            ],
            mbid_artists: vec![
                "11111111-1111-4111-8111-111111111111".to_owned(),
                "22222222-2222-4222-8222-222222222222".to_owned(),
                "33333333-3333-4333-8333-333333333333".to_owned(),
            ],
            mbid_album_artists: vec![
                "44444444-4444-4444-8444-444444444444".to_owned(),
                "55555555-5555-4555-8555-555555555555".to_owned(),
                "66666666-6666-4666-8666-666666666666".to_owned(),
            ],
            ..TrackTags::default()
        };

        let result = normalize(tags, &MusicConfig::default());

        assert_eq!(result.artists, ["Alice", "Carol", "Dave"]);
        assert_eq!(result.mbid_artists, Vec::<String>::new());
        assert_eq!(
            result.album_artists,
            ["First Album Artist", "Second", "Third Album Artist"]
        );
        assert_eq!(result.mbid_album_artists, Vec::<String>::new());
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
    fn album_sort_falls_back_to_ignored_article() {
        let tags = TrackTags {
            album: Some("The Wall".to_owned()),
            ..TrackTags::default()
        };

        assert_eq!(
            normalize(tags, &MusicConfig::default())
                .album_sort
                .as_deref(),
            Some("Wall, The")
        );
    }

    #[test]
    fn generated_sort_names_stay_within_the_byte_limit() {
        let long_name = format!("Thé {}", "x".repeat(1019));
        let tags = TrackTags {
            title: Some(long_name.clone()),
            artists: vec![long_name],
            ..TrackTags::default()
        };
        let config = MusicConfig {
            ignored_articles: vec!["Thé".to_owned()],
            ..MusicConfig::default()
        };

        let result = normalize(tags, &config);
        let title_sort = result.title_sort.unwrap();
        let artist_sort = &result.artist_sorts[0];
        let expected = format!("{}, Th", "x".repeat(1019));

        assert_eq!(title_sort, expected);
        assert_eq!(artist_sort, expected.as_str());
        assert_eq!(title_sort.len(), 1023);
    }

    #[test]
    fn ordinary_metadata_strips_controls_but_lyrics_keep_line_breaks() {
        let tags = TrackTags {
            title: Some("First\tSecond".to_owned()),
            artists: vec!["First\u{0001}Second".to_owned()],
            lyrics: Some("[00:01.00]First line\n[00:02.00]Second".to_owned()),
            ..TrackTags::default()
        };

        let result = normalize(tags, &MusicConfig::default());

        assert_eq!(result.title.as_deref(), Some("FirstSecond"));
        assert_eq!(result.artists, ["FirstSecond"]);
        assert_eq!(
            result.synced_lyrics.as_deref(),
            Some("[00:01.00]First line\n[00:02.00]Second")
        );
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

    #[test]
    fn keys_normalize_case_folded_output_and_are_stable() {
        let sharp_s_with_mark = key("ß\u{0301}");
        let expanded_with_mark = key("ss\u{0301}");

        assert_eq!(sharp_s_with_mark, expanded_with_mark);
        assert_eq!(key(&sharp_s_with_mark), sharp_s_with_mark);
    }
}

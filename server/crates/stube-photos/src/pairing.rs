//! Live Photo pairing (design D3): which video is the motion partner of which still.

#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the Live Photo lifecycle layer calls match_motion"
    )
)]

use std::collections::{BTreeSet, HashMap};

use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Photo,
    Video,
}

/// One live, extracted asset of a household.
#[derive(Debug, Clone)]
pub(crate) struct Candidate {
    pub id: Uuid,
    pub kind: Kind,
    pub space_id: Option<Uuid>,
    pub folder: String,
    pub file_name: String,
    pub taken_at: OffsetDateTime,
    pub duration_ms: Option<u32>,
    pub content_identifier: Option<String>,
}

/// The longest video that is a Live Photo's motion, in milliseconds.
const MAX_VIDEO_MS: u32 = 5000;
/// The widest gap between the capture times of a still and its clip, in milliseconds.
const MAX_GAP_MS: i128 = 2000;

/// How a still and a clip are ordered when several pairings compete: an identifier match,
/// then the closer capture time, then the names and ids of the still and of the clip.
type EdgeKey<'a> = (bool, i128, String, &'a str, Uuid, String, &'a str, Uuid);

fn stem(file_name: &str) -> String {
    file_name
        .rsplit_once('.')
        .map_or(file_name, |(stem, _)| stem)
        .to_lowercase()
}

/// The ordering key of the pairing of `photo` and `video`, when they may pair at all.
fn edge<'a>(photo: &'a Candidate, video: &'a Candidate) -> Option<EdgeKey<'a>> {
    if photo.kind != Kind::Photo || video.kind != Kind::Video {
        return None;
    }
    if photo.space_id.is_none() || photo.space_id != video.space_id {
        return None;
    }
    let gap = (photo.taken_at - video.taken_at).whole_milliseconds().abs();
    let by_identifier = photo
        .content_identifier
        .as_ref()
        .is_some_and(|identifier| video.content_identifier.as_ref() == Some(identifier));
    let by_stem = photo.folder == video.folder
        && stem(&photo.file_name) == stem(&video.file_name)
        && video.duration_ms.is_some_and(|ms| ms <= MAX_VIDEO_MS)
        && gap <= MAX_GAP_MS;
    (by_identifier || by_stem).then(|| {
        (
            !by_identifier,
            gap,
            photo.file_name.to_lowercase(),
            photo.file_name.as_str(),
            photo.id,
            video.file_name.to_lowercase(),
            video.file_name.as_str(),
            video.id,
        )
    })
}

/// The `(photo, video)` pairs of `candidates`, sorted by photo id.
///
/// A still and a clip pair when they share a Files space (an unknown space never pairs)
/// and either carry the same content identifier or sit in the same folder with the same
/// stem, the clip lasting at most 5 s and taken at most 2 s from the still. Each still and
/// each clip is used once; competing pairings are taken in `EdgeKey` order, so the result
/// does not depend on the order of `candidates`.
pub(crate) fn match_motion(candidates: &[Candidate]) -> Vec<(Uuid, Uuid)> {
    let mut by_identifier: HashMap<(Uuid, &str), Vec<&Candidate>> = HashMap::new();
    let mut by_stem: HashMap<(Uuid, &str, String), Vec<&Candidate>> = HashMap::new();
    for video in candidates.iter().filter(|video| video.kind == Kind::Video) {
        let Some(space) = video.space_id else {
            continue;
        };
        if let Some(identifier) = &video.content_identifier {
            by_identifier
                .entry((space, identifier))
                .or_default()
                .push(video);
        }
        by_stem
            .entry((space, &video.folder, stem(&video.file_name)))
            .or_default()
            .push(video);
    }
    let mut edges: Vec<EdgeKey<'_>> = Vec::new();
    for photo in candidates.iter().filter(|photo| photo.kind == Kind::Photo) {
        let Some(space) = photo.space_id else {
            continue;
        };
        let same_identifier = photo
            .content_identifier
            .as_deref()
            .and_then(|identifier| by_identifier.get(&(space, identifier)));
        let same_stem = by_stem.get(&(space, photo.folder.as_str(), stem(&photo.file_name)));
        let mut videos: Vec<&Candidate> = same_identifier
            .into_iter()
            .chain(same_stem)
            .flatten()
            .copied()
            .collect();
        videos.sort_by_key(|video| video.id);
        videos.dedup_by_key(|video| video.id);
        edges.extend(videos.into_iter().filter_map(|video| edge(photo, video)));
    }
    edges.sort();
    let mut taken = BTreeSet::new();
    let mut pairs: Vec<(Uuid, Uuid)> = edges
        .into_iter()
        .filter_map(|key| {
            let (photo, video) = (key.4, key.7);
            (!taken.contains(&photo) && !taken.contains(&video)).then(|| {
                taken.insert(photo);
                taken.insert(video);
                (photo, video)
            })
        })
        .collect();
    pairs.sort();
    pairs
}

#[cfg(test)]
mod tests {
    use ::time::{Duration, macros::datetime};

    use super::*;

    const SPACE: Uuid = Uuid::from_u128(0xa);
    const OTHER_SPACE: Uuid = Uuid::from_u128(0xb);

    fn candidate(kind: Kind, id: u128, folder: &str, name: &str) -> Candidate {
        Candidate {
            id: Uuid::from_u128(id),
            kind,
            space_id: Some(SPACE),
            folder: folder.to_owned(),
            file_name: name.to_owned(),
            taken_at: datetime!(2026-07-04 10:15:00 UTC),
            duration_ms: (kind == Kind::Video).then_some(2800),
            content_identifier: None,
        }
    }

    fn photo(id: u128, name: &str) -> Candidate {
        candidate(Kind::Photo, id, "Camera", name)
    }

    fn video(id: u128, name: &str) -> Candidate {
        candidate(Kind::Video, id, "Camera", name)
    }

    fn at(mut candidate: Candidate, millis: i64) -> Candidate {
        candidate.taken_at += Duration::milliseconds(millis);
        candidate
    }

    fn with_id(mut candidate: Candidate, identifier: &str) -> Candidate {
        candidate.content_identifier = Some(identifier.to_owned());
        candidate
    }

    fn assert_unpaired(candidates: &[Candidate]) {
        assert_eq!(match_motion(candidates), Vec::<(Uuid, Uuid)>::new());
    }

    fn pair(photo: u128, video: u128) -> (Uuid, Uuid) {
        (Uuid::from_u128(photo), Uuid::from_u128(video))
    }

    #[test]
    fn heic_mov_pair_by_stem_and_time() {
        let candidates = [photo(1, "IMG_0042.HEIC"), at(video(2, "IMG_0042.MOV"), 400)];
        assert_eq!(match_motion(&candidates), [pair(1, 2)]);
    }

    #[test]
    fn pair_by_content_identifier() {
        let mut clip = with_id(video(2, "clip.mov"), "ID-1");
        clip.folder = "Elsewhere".to_owned();
        clip.duration_ms = Some(60_000);
        let candidates = [
            with_id(photo(1, "IMG_0042.HEIC"), "ID-1"),
            at(clip, 3_600_000),
        ];
        assert_eq!(match_motion(&candidates), [pair(1, 2)]);
    }

    #[test]
    fn long_video_not_paired() {
        let mut clip = video(2, "IMG_0042.MOV");
        clip.duration_ms = Some(40_000);
        assert_unpaired(&[photo(1, "IMG_0042.HEIC"), clip]);
    }

    #[test]
    fn exactly_five_seconds_and_two_seconds_apart_pair() {
        let mut clip = at(video(2, "IMG_1.MOV"), -2000);
        clip.duration_ms = Some(5000);
        assert_eq!(match_motion(&[photo(1, "IMG_1.HEIC"), clip]), [pair(1, 2)]);
    }

    #[test]
    fn just_over_the_limits_does_not_pair() {
        let mut long = video(2, "IMG_1.MOV");
        long.duration_ms = Some(5001);
        let late = at(video(2, "IMG_1.MOV"), 2001);
        for clip in [long, late] {
            assert_unpaired(&[photo(1, "IMG_1.HEIC"), clip]);
        }
    }

    #[test]
    fn unknown_duration_does_not_pair_by_stem() {
        let mut clip = video(2, "IMG_1.MOV");
        clip.duration_ms = None;
        assert_unpaired(&[photo(1, "IMG_1.HEIC"), clip]);
    }

    #[test]
    fn different_folder_does_not_pair_by_stem() {
        let mut clip = video(2, "IMG_1.MOV");
        clip.folder = "Other".to_owned();
        assert_unpaired(&[photo(1, "IMG_1.HEIC"), clip]);
    }

    #[test]
    fn other_space_never_pairs_even_with_the_same_identifier() {
        let mut clip = with_id(video(2, "IMG_1.MOV"), "ID-1");
        clip.space_id = Some(OTHER_SPACE);
        assert_unpaired(&[with_id(photo(1, "IMG_1.HEIC"), "ID-1"), clip]);
    }

    #[test]
    fn null_space_never_pairs() {
        for (photo_space, video_space) in [(None, Some(SPACE)), (Some(SPACE), None), (None, None)] {
            let mut still = with_id(photo(1, "IMG_1.HEIC"), "ID-1");
            let mut clip = with_id(video(2, "IMG_1.MOV"), "ID-1");
            still.space_id = photo_space;
            clip.space_id = video_space;
            assert_unpaired(&[still, clip]);
        }
    }

    #[test]
    fn photo_photo_and_video_video_never_pair() {
        let photos = [photo(1, "IMG_1.HEIC"), photo(2, "IMG_1.JPG")];
        let videos = [video(1, "IMG_1.MOV"), video(2, "IMG_1.MP4")];
        assert_unpaired(&photos);
        assert_unpaired(&videos);
    }

    #[test]
    fn stem_match_is_case_insensitive() {
        let candidates = [photo(1, "img_1.HEIC"), video(2, "IMG_1.mov")];
        assert_eq!(match_motion(&candidates), [pair(1, 2)]);
        assert_unpaired(&[photo(1, "IMG_1.HEIC"), video(2, "IMG_2.MOV")]);
    }

    #[test]
    fn identifier_match_beats_stem_match() {
        let candidates = [
            with_id(photo(1, "IMG_1.HEIC"), "ID-1"),
            video(2, "IMG_1.MOV"),
            with_id(video(3, "other.mov"), "ID-1"),
        ];
        assert_eq!(match_motion(&candidates), [pair(1, 3)]);
    }

    #[test]
    fn closer_capture_time_wins() {
        let candidates = [
            photo(1, "IMG_1.HEIC"),
            at(video(2, "IMG_1.MOV"), 1500),
            at(video(3, "IMG_1.mov"), -300),
        ];
        assert_eq!(match_motion(&candidates), [pair(1, 3)]);
    }

    #[test]
    fn two_stills_one_clip_pick_the_same_winner_in_every_order() {
        let candidates = [
            photo(5, "IMG_1.JPG"),
            photo(1, "IMG_1.HEIC"),
            video(9, "IMG_1.MOV"),
        ];
        for order in permutations(candidates.len()) {
            let ordered: Vec<Candidate> = order.iter().map(|at| candidates[*at].clone()).collect();
            assert_eq!(match_motion(&ordered), [pair(1, 9)], "{order:?}");
        }
    }

    #[test]
    fn one_photo_two_clips_pick_one() {
        let candidates = [
            photo(1, "IMG_1.HEIC"),
            video(3, "IMG_1.MOV"),
            video(2, "IMG_1.mov"),
        ];
        for order in permutations(candidates.len()) {
            let ordered: Vec<Candidate> = order.iter().map(|at| candidates[*at].clone()).collect();
            assert_eq!(match_motion(&ordered), [pair(1, 3)], "{order:?}");
        }
    }

    fn permutations(len: usize) -> Vec<Vec<usize>> {
        if len == 0 {
            return vec![Vec::new()];
        }
        let mut all = Vec::new();
        for rest in permutations(len - 1) {
            for at in 0..=rest.len() {
                let mut order = rest.clone();
                order.insert(at, len - 1);
                all.push(order);
            }
        }
        all
    }
}

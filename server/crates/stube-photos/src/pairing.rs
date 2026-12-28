//! Live Photo pairing (design D3): which video is the motion partner of which still.

#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the Live Photo lifecycle layer calls match_motion"
    )
)]

use std::collections::{HashMap, HashSet};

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
    /// The upload link the file came through, `None` without one or where it is unknown.
    pub link_id: Option<Uuid>,
}

/// The longest video that is a Live Photo's motion, in milliseconds.
const MAX_VIDEO_MS: u32 = 5000;
/// The widest gap between the capture times of a still and its clip, in milliseconds.
const MAX_GAP_MS: i64 = 2000;
/// The most photos, and the most videos, one group may hold before it pairs nothing.
const MAX_GROUP_SIDE: usize = 16;

/// One eligible pairing, as indices into the candidates.
#[derive(Debug, Clone, Copy)]
struct Edge {
    photo: u32,
    video: u32,
    by_identifier: bool,
    gap_ms: i64,
}

/// The candidates that may pair with each other: those that came the same way and share a
/// space, a folder and an identifier, or a space, a folder and a lower-cased stem.
#[derive(Debug, Default)]
struct Group {
    photos: Vec<u32>,
    videos: Vec<u32>,
}

#[derive(Debug, PartialEq, Eq, Hash)]
enum GroupKey<'a> {
    Identifier(Uuid, Option<Uuid>, &'a str, &'a str),
    Stem(Uuid, Option<Uuid>, &'a str, &'a str),
}

fn stem(file_name: &str) -> &str {
    file_name
        .rsplit_once('.')
        .map_or(file_name, |(stem, _)| stem)
}

fn gap_ms(still: &Candidate, clip: &Candidate) -> i64 {
    let gap = (still.taken_at - clip.taken_at).whole_milliseconds().abs();
    i64::try_from(gap).unwrap_or(i64::MAX)
}

fn within_clip_limits(clip: &Candidate, gap_ms: i64) -> bool {
    clip.duration_ms.is_some_and(|ms| ms <= MAX_VIDEO_MS) && gap_ms <= MAX_GAP_MS
}

/// Whether `photo` and `video` may be paired, ignoring every other candidate: a still and a
/// clip of one known space and folder, both through the same upload link or none, with the same
/// content identifier, or with the same lower-cased stem, the clip lasting at most 5 s and
/// taken at most 2 s from the still. A pairing never reaches a file outside the folder whose
/// editor caused it, so an identifier copied from a clip in another folder pairs nothing.
/// [`match_motion`] only ever pairs eligible candidates; a read-time check calls this to refuse
/// a pairing the data no longer supports.
pub(crate) fn eligible(photo: &Candidate, video: &Candidate) -> bool {
    if photo.kind != Kind::Photo || video.kind != Kind::Video {
        return false;
    }
    if photo.space_id.is_none() || photo.space_id != video.space_id {
        return false;
    }
    if photo.folder != video.folder || photo.link_id != video.link_id {
        return false;
    }
    let same_identifier = photo
        .content_identifier
        .as_deref()
        .is_some_and(|identifier| video.content_identifier.as_deref() == Some(identifier));
    if same_identifier {
        return true;
    }
    let (photo_name, video_name) = (
        photo.file_name.to_lowercase(),
        video.file_name.to_lowercase(),
    );
    stem(&photo_name) == stem(&video_name) && within_clip_limits(video, gap_ms(photo, video))
}

/// The `(photo, video)` pairs of `candidates`, sorted by photo id.
///
/// A still and a clip pair when they share a known Files space (an unknown space never
/// pairs) and folder and either carry the same content identifier or have the same stem,
/// the clip lasting at most 5 s and taken at most 2 s from the still; both rules apply
/// only within one space and one folder, and among files that came through the same upload
/// link or none. Pairings are taken greedily in priority order:
/// identifier match, closer capture time, then the still's and the clip's lower-cased
/// name, byte-order name and id. This is not a maximum matching: a clip whose best still
/// went to a higher-priority pairing may pair with its next eligible still or stay
/// unpaired. The order is deterministic, so the result does not depend on the order of
/// `candidates`.
///
/// To keep the work linear, a group of candidates sharing an identifier, or a stem in one
/// folder, with more than [`MAX_GROUP_SIDE`] photos or more than that many videos
/// contributes no pairs. Only that group is skipped: its members may still pair through
/// their other group, and the rest stay unpaired. Whoever can write to the folder can
/// thereby keep look-alikes from pairing by identifier or by stem, never hide one.
pub(crate) fn match_motion(candidates: &[Candidate]) -> Vec<(Uuid, Uuid)> {
    match_motion_excluding(candidates, &HashSet::new())
}

/// [`match_motion`] without the `(photo, video)` pairs in `excluded`, as if they were not
/// eligible: the planner uses it to match again after refusing a pair.
pub(crate) fn match_motion_excluding(
    candidates: &[Candidate],
    excluded: &HashSet<(Uuid, Uuid)>,
) -> Vec<(Uuid, Uuid)> {
    let lower_names: Vec<String> = candidates
        .iter()
        .map(|c| c.file_name.to_lowercase())
        .collect();
    let stems: Vec<&str> = lower_names.iter().map(|name| stem(name)).collect();
    let mut groups: HashMap<GroupKey<'_>, Group> = HashMap::new();
    for (at, candidate) in candidates.iter().enumerate() {
        let Some(space) = candidate.space_id else {
            continue;
        };
        let at = u32::try_from(at).unwrap_or(u32::MAX);
        let keys = [
            candidate.content_identifier.as_deref().map(|identifier| {
                GroupKey::Identifier(space, candidate.link_id, &candidate.folder, identifier)
            }),
            Some(GroupKey::Stem(
                space,
                candidate.link_id,
                &candidate.folder,
                stems[at as usize],
            )),
        ];
        for key in keys.into_iter().flatten() {
            let group = groups.entry(key).or_default();
            match candidate.kind {
                Kind::Photo => group.photos.push(at),
                Kind::Video => group.videos.push(at),
            }
        }
    }

    let mut edges = Vec::new();
    for (key, group) in &groups {
        if group.photos.len() > MAX_GROUP_SIDE || group.videos.len() > MAX_GROUP_SIDE {
            continue;
        }
        let by_identifier = matches!(key, GroupKey::Identifier(..));
        for &photo in &group.photos {
            for &video in &group.videos {
                let (still, clip) = (&candidates[photo as usize], &candidates[video as usize]);
                let gap_ms = gap_ms(still, clip);
                if by_identifier || within_clip_limits(clip, gap_ms) {
                    edges.push(Edge {
                        photo,
                        video,
                        by_identifier,
                        gap_ms,
                    });
                }
            }
        }
    }
    edges.sort_by_key(|edge| (edge.photo, edge.video, !edge.by_identifier));
    edges.dedup_by_key(|edge| (edge.photo, edge.video));
    edges.retain(|edge| {
        !excluded.contains(&(
            candidates[edge.photo as usize].id,
            candidates[edge.video as usize].id,
        ))
    });
    let priority = |edge: &Edge| {
        let (still, clip) = (edge.photo as usize, edge.video as usize);
        (
            !edge.by_identifier,
            edge.gap_ms,
            &lower_names[still],
            &candidates[still].file_name,
            candidates[still].id,
            &lower_names[clip],
            &candidates[clip].file_name,
            candidates[clip].id,
        )
    };
    edges.sort_by(|left, right| priority(left).cmp(&priority(right)));

    let mut taken = vec![false; candidates.len()];
    let mut pairs = Vec::new();
    for edge in edges {
        let (photo, video) = (edge.photo as usize, edge.video as usize);
        if !taken[photo] && !taken[video] {
            taken[photo] = true;
            taken[video] = true;
            pairs.push((candidates[photo].id, candidates[video].id));
        }
    }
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
            link_id: None,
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
        clip.duration_ms = Some(60_000);
        let candidates = [
            with_id(photo(1, "IMG_0042.HEIC"), "ID-1"),
            at(clip, 3_600_000),
        ];
        assert_eq!(match_motion(&candidates), [pair(1, 2)]);
    }

    #[test]
    fn identifier_match_needs_the_same_folder() {
        let mut clip = with_id(video(2, "clip.mov"), "ID-1");
        clip.folder = "Elsewhere".to_owned();
        let still = with_id(photo(1, "IMG_1.HEIC"), "ID-1");

        assert!(!eligible(&still, &clip));
        assert_unpaired(&[still, clip]);
    }

    #[test]
    fn identifier_match_in_one_folder_still_ignores_clip_limits() {
        let mut clip = with_id(video(2, "other.mov"), "ID-1");
        clip.duration_ms = Some(10_000);
        let still = with_id(photo(1, "IMG_1.HEIC"), "ID-1");
        let clip = at(clip, 60_000);

        assert!(eligible(&still, &clip));
        assert_eq!(match_motion(&[still, clip]), [pair(1, 2)]);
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

    fn crowd(photos: u128, videos: u128, same: impl Fn(Candidate) -> Candidate) -> Vec<Candidate> {
        let stills = (0..photos).map(|n| same(photo(n, &format!("p{n}.HEIC"))));
        let clips = (0..videos).map(|n| same(video(1000 + n, &format!("v{n}.MOV"))));
        stills.chain(clips).collect()
    }

    fn one_identifier(candidate: Candidate) -> Candidate {
        with_id(candidate, "ID-1")
    }

    fn one_stem(mut candidate: Candidate) -> Candidate {
        candidate.file_name = format!("IMG_1.{}", candidate.file_name.rsplit('.').next().unwrap());
        candidate
    }

    #[test]
    fn repeated_identifier_beyond_the_cap_pairs_nothing() {
        assert_unpaired(&crowd(17, 17, one_identifier));
        assert_unpaired(&crowd(17, 1, one_identifier));
        assert_unpaired(&crowd(1, 17, one_identifier));
    }

    #[test]
    fn repeated_stem_beyond_the_cap_pairs_nothing() {
        assert_unpaired(&crowd(17, 17, one_stem));
        assert_unpaired(&crowd(17, 1, one_stem));
        assert_unpaired(&crowd(1, 17, one_stem));
    }

    #[test]
    fn groups_at_the_cap_still_pair() {
        let rules: [fn(Candidate) -> Candidate; 2] = [one_identifier, one_stem];
        for same in rules {
            let candidates = crowd(16, 16, same);
            let expected: Vec<(Uuid, Uuid)> = (0..16).map(|n| pair(n, 1000 + n)).collect();
            assert_eq!(match_motion(&candidates), expected);
        }
    }

    #[test]
    fn overflowing_identifier_group_still_pairs_by_stem() {
        let mut candidates = crowd(17, 1, one_identifier);
        candidates[3].file_name = "v0.HEIC".to_owned();
        assert_eq!(match_motion(&candidates), [pair(3, 1000)]);
    }

    #[test]
    fn overflowing_stem_group_still_pairs_by_identifier() {
        let mut candidates = crowd(17, 1, one_stem);
        candidates[5] = with_id(candidates[5].clone(), "ID-1");
        candidates[17] = with_id(candidates[17].clone(), "ID-1");
        assert_eq!(match_motion(&candidates), [pair(5, 1000)]);
    }

    #[test]
    fn huge_repeated_identifier_stays_linear() {
        assert_unpaired(&crowd(20_000, 20_000, one_identifier));
    }

    #[test]
    fn name_then_id_tie_break() {
        let candidates = [
            photo(1, "IMG_1.HEIC"),
            photo(2, "img_1.HEIC"),
            photo(4, "img_1.HEIC"),
            video(9, "IMG_1.MOV"),
        ];
        for order in permutations(candidates.len()) {
            let ordered: Vec<Candidate> = order.iter().map(|at| candidates[*at].clone()).collect();
            assert_eq!(match_motion(&ordered), [pair(1, 9)], "{order:?}");
        }
        let same_name = [
            photo(7, "IMG_1.HEIC"),
            photo(3, "IMG_1.HEIC"),
            video(9, "IMG_1.MOV"),
        ];
        for order in permutations(same_name.len()) {
            let ordered: Vec<Candidate> = order.iter().map(|at| same_name[*at].clone()).collect();
            assert_eq!(match_motion(&ordered), [pair(3, 9)], "{order:?}");
        }
    }

    #[test]
    fn a_clip_in_both_groups_counts_once() {
        let candidates = [
            with_id(photo(1, "IMG_1.HEIC"), "ID-1"),
            with_id(video(2, "IMG_1.MOV"), "ID-1"),
        ];
        assert_eq!(match_motion(&candidates), [pair(1, 2)]);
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

    #[test]
    fn eligible_matches_match_motion() {
        let mut other_folder = video(2, "IMG_1.MOV");
        other_folder.folder = "Elsewhere".to_owned();
        let mut other_space = video(2, "IMG_1.MOV");
        other_space.space_id = Some(OTHER_SPACE);
        let mut unknown_space = video(2, "IMG_1.MOV");
        unknown_space.space_id = None;
        let mut long = video(2, "IMG_1.MOV");
        long.duration_ms = Some(5001);
        let mut unknown_length = video(2, "IMG_1.MOV");
        unknown_length.duration_ms = None;
        let mut same_identifier = with_id(video(2, "other.mov"), "ID-1");
        same_identifier.duration_ms = Some(60_000);
        let mut identifier_other_folder = same_identifier.clone();
        identifier_other_folder.folder = "Elsewhere".to_owned();
        let mut identifier_other_space = same_identifier.clone();
        identifier_other_space.space_id = Some(OTHER_SPACE);
        let clips = [
            video(2, "img_1.mov"),
            at(video(2, "IMG_1.MOV"), 2000),
            at(video(2, "IMG_1.MOV"), -2001),
            video(2, "IMG_2.MOV"),
            other_folder,
            other_space,
            unknown_space,
            long,
            unknown_length,
            same_identifier,
            identifier_other_folder,
            identifier_other_space,
            video(2, "IMG_1.HEIC"),
        ];
        for still in [
            photo(1, "IMG_1.HEIC"),
            with_id(photo(1, "IMG_1.HEIC"), "ID-1"),
        ] {
            for clip in &clips {
                assert_eq!(
                    eligible(&still, clip),
                    match_motion(&[still.clone(), clip.clone()]) == [pair(1, 2)],
                    "{clip:?} against {still:?}"
                );
            }
        }
    }

    #[test]
    fn eligible_needs_a_still_and_a_clip() {
        let (still, clip) = (photo(1, "IMG_1.HEIC"), video(2, "IMG_1.MOV"));
        assert!(eligible(&still, &clip));
        assert!(!eligible(&clip, &still));
        assert!(!eligible(&still, &photo(2, "IMG_1.HEIC")));
    }
}

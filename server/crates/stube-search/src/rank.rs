use std::cmp::Ordering;
use std::collections::BTreeMap;

use http::StatusCode;
use stube_sdk::Problem;
use stube_sdk::search::SearchMode;
use uuid::Uuid;

use crate::query::Candidate;

/// The deepest rank per list that scores on the prefilter path (tier 0).
const SCORED_RANKS: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RankedCandidate {
    pub(crate) candidate: Candidate,
    pub(crate) score: f32,
}

/// How the lists were retrieved, which decides what scores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FusionPath {
    /// Authorized after retrieval: every survivor scores at its position in its list.
    PostFilter,
    /// Retrieved from the caller's visible set: only ranks up to `SCORED_RANKS` score
    /// (tier 0), and candidates whose every rank is deeper follow them (tier 1).
    Prefilter,
}

/// Fuses the lexical and semantic lists by reciprocal rank and keeps the first `cut`.
///
/// Tier 0 holds the candidates with a rank the path scores, ordered by score, then
/// `updated_at`, then object id, all descending. Tier 1, on `FusionPath::Prefilter`
/// only, holds the candidates whose every rank is deeper, ordered the same way by the
/// score of their deeper ranks, and always follows tier 0.
pub(crate) fn fuse(
    lexical: &[Candidate],
    semantic: &[Candidate],
    path: FusionPath,
    cut: usize,
) -> Vec<RankedCandidate> {
    let scored_ranks = match path {
        FusionPath::PostFilter => usize::MAX,
        FusionPath::Prefilter => SCORED_RANKS,
    };
    let mut scored = BTreeMap::<Uuid, RankedCandidate>::new();
    let mut deeper = BTreeMap::<Uuid, RankedCandidate>::new();
    for list in [lexical, semantic] {
        for (index, candidate) in list.iter().enumerate() {
            let rank = u16::try_from(index + 1).unwrap_or(u16::MAX);
            let reciprocal_rank = 1.0_f32 / (60.0_f32 + f32::from(rank));
            let tier = if index < scored_ranks {
                &mut scored
            } else {
                &mut deeper
            };
            tier.entry(candidate.object_id)
                .or_insert_with(|| RankedCandidate {
                    candidate: candidate.clone(),
                    score: 0.0,
                })
                .score += reciprocal_rank;
        }
    }
    deeper.retain(|object_id, _| !scored.contains_key(object_id));
    let mut ranked: Vec<_> = scored.into_values().collect();
    ranked.sort_by(by_rank);
    let mut tier_one: Vec<_> = deeper.into_values().collect();
    tier_one.sort_by(by_rank);
    ranked.extend(tier_one);
    ranked.truncate(cut);
    ranked
}

fn by_rank(left: &RankedCandidate, right: &RankedCandidate) -> Ordering {
    right
        .score
        .total_cmp(&left.score)
        .then_with(|| right.candidate.updated_at.cmp(&left.candidate.updated_at))
        .then_with(|| right.candidate.object_id.cmp(&left.candidate.object_id))
}

pub(crate) fn select_mode(
    requested: Option<SearchMode>,
    embedder_available: bool,
) -> Result<SearchMode, Problem> {
    let mode = requested.unwrap_or(if embedder_available {
        SearchMode::Hybrid
    } else {
        SearchMode::Lexical
    });
    match (mode, embedder_available) {
        (SearchMode::Semantic, false) => Err(Problem::module(
            "search",
            "semantic-unavailable",
            StatusCode::BAD_REQUEST,
            "Semantic search unavailable",
        )),
        (SearchMode::Hybrid, false) => Ok(SearchMode::Lexical),
        (mode, _) => Ok(mode),
    }
}

#[cfg(test)]
mod tests {
    use http::StatusCode;
    use stube_sdk::search::SearchMode;
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::*;

    fn candidate(id: u128, updated: i64) -> Candidate {
        Candidate {
            object_id: Uuid::from_u128(id),
            kind: "photos/photo".to_owned(),
            updated_at: OffsetDateTime::from_unix_timestamp(updated).unwrap(),
        }
    }

    #[test]
    fn rrf_ranks_document_in_both_lists_first() {
        let both = candidate(1, 1);
        let lexical_only = candidate(2, 1);
        let semantic_only = candidate(3, 1);

        let ranked = fuse(
            &[both.clone(), lexical_only],
            &[both.clone(), semantic_only],
            FusionPath::PostFilter,
            200,
        );

        assert_eq!(ranked[0].candidate.object_id, both.object_id);
        assert_eq!(ranked[0].score, 2.0_f32 / 61.0);
    }

    #[test]
    fn ties_break_by_updated_at_then_id() {
        let lexical = [candidate(4, 2), candidate(8, 1), candidate(1, 1)];
        let semantic = [candidate(9, 1), candidate(3, 1), candidate(2, 1)];

        let ranked = fuse(&lexical, &semantic, FusionPath::PostFilter, 200);

        assert_eq!(
            ranked
                .iter()
                .map(|hit| hit.candidate.object_id.as_u128())
                .collect::<Vec<_>>(),
            [4, 9, 8, 3, 2, 1]
        );
    }

    #[test]
    fn fused_results_are_capped_at_200() {
        let lexical: Vec<_> = (1_u128..=201).map(|id| candidate(id, 1)).collect();

        let ranked = fuse(&lexical, &[], FusionPath::PostFilter, 200);

        assert_eq!(ranked.len(), 200);
    }

    fn order(ranked: &[RankedCandidate]) -> Vec<u128> {
        ranked
            .iter()
            .map(|hit| hit.candidate.object_id.as_u128())
            .collect()
    }

    #[test]
    fn post_filter_scores_every_survivor() {
        // C1: X is survivor #201 in both lists (2/261) and Y is #100 in one (1/160). The
        // first 99 of each list are the same notes, so Y stays inside the cut of 200.
        let (x, y) = (9_000, 9_001);
        let shared: Vec<_> = (1..=99).map(|id| candidate(id, 1)).collect();
        let mut lexical = shared.clone();
        lexical.push(candidate(y, 5));
        lexical.extend((1_000..1_100).map(|id| candidate(id, 1)));
        lexical.push(candidate(x, 1));
        let mut semantic = shared;
        semantic.push(candidate(2_000, 1));
        semantic.extend((2_001..2_101).map(|id| candidate(id, 1)));
        semantic.push(candidate(x, 1));

        let found = order(&fuse(&lexical, &semantic, FusionPath::PostFilter, 200));

        let x_at = found
            .iter()
            .position(|id| *id == x)
            .expect("X is in the cut");
        let y_at = found
            .iter()
            .position(|id| *id == y)
            .expect("Y is in the cut");
        assert!(x_at < y_at, "X scores 2/261 and Y 1/160");

        // C2: Z is semantic #5 and lexical #300 (about 0.01816); W is lexical #1 only
        // (1/61). Dropping Z's lexical term would put W first.
        let (z, w) = (8_000, 8_001);
        let mut lexical = vec![candidate(w, 1)];
        lexical.extend((3_000..3_298).map(|id| candidate(id, 1)));
        lexical.push(candidate(z, 1));
        let semantic = [
            candidate(4_000, 1),
            candidate(4_001, 1),
            candidate(4_002, 1),
            candidate(4_003, 1),
            candidate(z, 1),
        ];

        let found = order(&fuse(&lexical, &semantic, FusionPath::PostFilter, 200));

        assert_eq!(found[0], z);
        assert!(found.contains(&w));
    }

    #[test]
    fn prefilter_scores_ranks_to_200_only() {
        // C3: P is lexical #5 (1/65) and semantic #250; Q is lexical #1 only (1/61).
        // Scoring the deep rank would add 1/310 to P and put it ahead of Q. The cut is
        // above the candidate count, so a tier-1 copy of P would show.
        let (p, q) = (9_000, 9_001);
        let lexical = [
            candidate(q, 1),
            candidate(1, 1),
            candidate(2, 1),
            candidate(3, 1),
            candidate(p, 1),
        ];
        let mut semantic: Vec<_> = (1_000..1_249).map(|id| candidate(id, 1)).collect();
        semantic.push(candidate(p, 1));

        let found = fuse(&lexical, &semantic, FusionPath::Prefilter, 1_000);

        let ids = order(&found);
        assert_eq!(ids.len(), 254, "every candidate appears once");
        assert_eq!(ids.iter().filter(|id| **id == p).count(), 1);
        let q_at = ids.iter().position(|id| *id == q).expect("Q is in the cut");
        let p_at = ids.iter().position(|id| *id == p).expect("P is in the cut");
        assert!(q_at < p_at, "Q outranks P");
        assert_eq!(found[p_at].score, 1.0_f32 / 65.0_f32);
    }

    #[test]
    fn tier_one_follows_tier_zero_in_rrf_order() {
        // C4: A is lexical #201 only (1/261) and newer; B is lexical #202 and semantic
        // #201, so its deeper ranks add up to 1/262 + 1/261 and no tie decides the order.
        // Tier 1 follows every tier-0 candidate, B before A. Scoring rank 201 as tier 0
        // would tie A and B at 1/261 and put the newer A first.
        let (a, b) = (9_000, 9_001);
        let mut lexical: Vec<_> = (1..=200).map(|id| candidate(id, 1)).collect();
        lexical.push(candidate(a, 2));
        lexical.push(candidate(b, 1));
        let mut semantic: Vec<_> = (1_000..1_200).map(|id| candidate(id, 1)).collect();
        semantic.push(candidate(b, 1));

        let found = fuse(&lexical, &semantic, FusionPath::Prefilter, 1_000);

        assert_eq!(found.len(), 402);
        assert_eq!(order(&found)[400..], [b, a]);
        assert_eq!(found[400].score, 1.0_f32 / 262.0_f32 + 1.0_f32 / 261.0_f32);
        assert_eq!(found[401].score, 1.0_f32 / 261.0_f32);
    }

    #[test]
    fn sequence_is_cut_at_the_given_limit() {
        let lexical: Vec<_> = (1_u128..=300).map(|id| candidate(id, 1)).collect();

        for path in [FusionPath::PostFilter, FusionPath::Prefilter] {
            assert_eq!(fuse(&lexical, &[], path, 250).len(), 250, "{path:?}");
            assert_eq!(fuse(&lexical, &[], path, 10).len(), 10, "{path:?}");
            assert_eq!(fuse(&lexical, &[], path, 1_000).len(), 300, "{path:?}");
        }
    }

    #[test]
    fn hybrid_falls_back_to_lexical_without_embedder() {
        assert_eq!(
            select_mode(Some(SearchMode::Hybrid), false).unwrap(),
            SearchMode::Lexical
        );
        assert_eq!(select_mode(None, false).unwrap(), SearchMode::Lexical);
        assert_eq!(select_mode(None, true).unwrap(), SearchMode::Hybrid);
    }

    #[test]
    fn semantic_mode_without_embedder_is_semantic_unavailable_problem() {
        let problem = select_mode(Some(SearchMode::Semantic), false).unwrap_err();

        assert_eq!(
            problem.type_uri(),
            "urn:stube:problem:search:semantic-unavailable"
        );
        assert_eq!(problem.status(), StatusCode::BAD_REQUEST);
    }
}

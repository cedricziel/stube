use std::collections::BTreeMap;

use http::StatusCode;
use stube_sdk::Problem;
use stube_sdk::search::SearchMode;
use uuid::Uuid;

use crate::query::Candidate;

const MAX_RANKED_CANDIDATES: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RankedCandidate {
    pub(crate) candidate: Candidate,
    pub(crate) score: f32,
}

pub(crate) fn fuse(
    lexical: &[Candidate],
    semantic: &[Candidate],
    limit: usize,
) -> Vec<RankedCandidate> {
    let mut ranked = BTreeMap::<Uuid, RankedCandidate>::new();
    for list in [lexical, semantic] {
        for (index, candidate) in list.iter().enumerate() {
            let rank = u16::try_from(index + 1).unwrap_or(u16::MAX);
            let reciprocal_rank = 1.0_f32 / (60.0_f32 + f32::from(rank));
            let entry = ranked
                .entry(candidate.object_id)
                .or_insert_with(|| RankedCandidate {
                    candidate: candidate.clone(),
                    score: 0.0,
                });
            entry.score += reciprocal_rank;
        }
    }
    let mut ranked: Vec<_> = ranked.into_values().collect();
    ranked.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| right.candidate.updated_at.cmp(&left.candidate.updated_at))
            .then_with(|| right.candidate.object_id.cmp(&left.candidate.object_id))
    });
    ranked.truncate(limit.min(MAX_RANKED_CANDIDATES));
    ranked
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
            200,
        );

        assert_eq!(ranked[0].candidate.object_id, both.object_id);
        assert_eq!(ranked[0].score, 2.0_f32 / 61.0);
    }

    #[test]
    fn ties_break_by_updated_at_then_id() {
        let lexical = [candidate(4, 2), candidate(8, 1), candidate(1, 1)];
        let semantic = [candidate(9, 1), candidate(3, 1), candidate(2, 1)];

        let ranked = fuse(&lexical, &semantic, 200);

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

        let ranked = fuse(&lexical, &[], usize::MAX);

        assert_eq!(ranked.len(), MAX_RANKED_CANDIDATES);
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

        let found = order(&fuse(&lexical, &semantic, 200));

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

        let found = order(&fuse(&lexical, &semantic, 200));

        assert_eq!(found[0], z);
        assert!(found.contains(&w));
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

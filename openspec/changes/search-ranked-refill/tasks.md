# Tasks

This change is a **proposal**. Every task is unchecked and implementation has not started; each group is a later PR (under ~500 changed lines), approved separately. Integration tests use the in-crate fakes of `stube-search` (`index::tests::{Fixture, Notes, NoteResolver}`, `crate::testing::Grants`); `stube-testkit` is not used, and the tests add a sealing `Cursors` fake because `NoCursors` panics on seal. Every fixture states how many documents match and that no other document matches, so expected results are exact. Write each named test first and watch it fail for the stated reason. No OpenAPI change, so no client regeneration. No skill needs an update: the resolver contract in `stube-module` is unchanged.

## 1. Ranked sequence and work bound

Requires: search-and-activity groups 7–9.

- [ ] 1.1 Add `[search] ranked_render_budget` (default 600, 200–1800) with validation; prove with `config::tests::defaults_match_design` (extended) and `ranked_render_budget_outside_200_to_1800_is_rejected`.
- [ ] 1.2 Make `rank::fuse` path-aware: post-filter scores every survivor, prefilter scores ranks ≤ 200 and appends deeper candidates, and both cut at `200 + budget`. Prove with `rank::tests::post_filter_scores_every_survivor` (C1: rank 201 in both lists before rank 100 in one; C2: semantic 5 plus lexical 300 before lexical 1), `prefilter_scores_ranks_to_200_only` (C3), `tier_one_follows_tier_zero_in_rrf_order` (C4) and `sequence_is_cut_at_200_plus_budget`.
- [ ] 1.3 Raise prefilter retrieval to `200 + budget` while facet candidates stay at the first 200 of each list. Prove with `index::tests::ranked_without_omissions_matches_todays_pages_and_cursors` (lexical and hybrid, exactly 45 matches, `limit` 20: pages of 20, 20, 5 and sealed payloads equal the shown hashes), and `ranked_facets_are_unchanged_by_retrieval_depth` for lexical, hybrid and semantic-only, where facet text is empty (`index.rs:960`): exactly 300 matches, the 250th carries a unique year, which must not be counted; post-filter variant included.

## 2. Bounded ranked refill

Requires: search-and-activity groups 7–9; search-ranked-refill group 1 ("Ranked sequence and work bound").

- [ ] 2.1 Replace the 200-position window in `ranked_page` with summary rounds (`want`, doubling, capped by the budget) and the page cap `min(limit, 200 − shown)`; a recording resolver notes each round. Prove with `index::tests::ranked_refills_past_omitted_candidates_without_exceeding_the_result_limit` (exactly 201 matches, 200 best omitted, prefilter, `limit` 20: exactly the 201st, null cursor), `ranked_refills_past_omitted_candidates_in_post_filter`, `ranked_partial_page_after_omissions` (exactly 205 matches, 195 omitted: 10 items, null cursor) and `ranked_all_candidates_omitted_returns_empty_page_without_cursor` (exactly 205, all omitted).
- [ ] 2.2 Prove order and cursors with `ranked_pages_do_not_repeat_or_skip_across_omissions` (exactly 260 matches, every third omitted, `limit` 25: the 174 renderable items once, in rank order), `ranked_cursor_under_omissions_yields_a_non_empty_next_page` (exactly 230 matches, best 150 omitted, `limit` 20, stable index), `ranked_cursor_holds_only_shown_hashes` and `ranked_shown_cap_stays_at_200_with_refill` (300 renderable, `limit` 100).
- [ ] 2.3 Prove the maxima with `ranked_work_bound_stops_examination` (budget 200, 400 omitted ahead of one renderable: empty page, null cursor, exactly 200 IDs seen), `ranked_first_round_resolves_at_most_limit_plus_one_ids_across_types` (two object types), `ranked_round_sizes_double_within_the_budget` (budget 600, `limit` 20: 21, 42, 84, 168, 285), `ranked_round_stops_at_the_end_of_the_sequence` and `ranked_page_with_no_room_makes_no_summary_call`.
- [ ] 2.4 Build snippets after rendering, for the page items only. Prove with `ranked_snippets_are_built_only_for_page_items` (400 omitted candidates, 20 renderable, `limit` 20: the snippet step receives exactly those 20 IDs, never the proof item or an omitted one) at the seam where `query::snippets` is called.
- [ ] 2.5 Prove denied versus omitted with `ranked_denied_candidates_do_not_spend_the_budget` (budget 200, 300 denied above 5 renderable, both paths), `ranked_page_and_cursor_ignore_denied_matches` (5 plus 300 denied, fewer than `scan_window`, equal to a household without them) and `ranked_scan_window_crowding_is_unchanged` (100 denied above one eligible match: missing with `scan_window` 100, returned with 500).
- [ ] 2.6 Sequencing with `photos-online-search`, only if its pin exists when this group lands: rewrite `photos_search::two_hundred_hidden_matches_hide_an_eligible_201st_until_core_refill` as a positive test (test-only); otherwise that change writes the positive form. Needs both owners' agreement; this change does not edit #815.

## 3. Path guarantees and parity

Requires: search-and-activity groups 7–9; search-ranked-refill group 2 ("Bounded ranked refill").

- [ ] 3.1 Prove per-path invariants with `index::tests::ranked_hybrid_first_200_order_is_unchanged_in_both_paths` (fake `QueryEmbedder`, exact scan), `semantic::tests::exact_scan_prefix_is_stable_across_limits` (distinct distances), `index::tests::hnsw_ranked_pages_follow_one_sequence` (`exact_scan_max` 0 and the HNSW index of `semantic::tests::uses_hnsw_above_household_threshold`; no repeats or skips, no first-200 assertion) and `ranked_rounds_render_through_one_search_summary_seam` (rounds call the single function that renders search hits, so a search-only summary source plugs in).
- [ ] 3.2 Prove REST and MCP parity with an omitting resolver in `server/crates/stube/tests/parity.rs` (test-only, no product code): `parity::core_search_matches_rest_when_best_matches_are_omitted` (the fixture's resolver omits the best 150 of 230 matches; REST re-resolves through `stube/src/search.rs:279-304`, `core_search` calls the same `execute`, `core_module.rs:127`; same items and `next_cursor`).
- [ ] 3.3 Run `make check` and the project `verify` skill; both pass.

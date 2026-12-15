# Tasks

This change is a **proposal**. Every task is unchecked and implementation has not started; each group is a later PR (under ~500 changed lines), approved separately. Integration tests run against the `stube-db` Postgres harness through the in-crate fakes of `stube-search` (`index::tests::{Fixture, Notes, NoteResolver}`, `crate::testing::Grants`); `stube-testkit` is not used by these tests. Write each named test first and watch it fail for the stated reason. No OpenAPI change, so no client regeneration. No skill needs an update: the resolver contract in `stube-module` is unchanged.

## 1. Ranked sequence and work bound

Requires: search-and-activity groups 7–9.

- [ ] 1.1 Add `[search] ranked_render_budget` (default 600, 200–1800, `STUBE_SEARCH__RANKED_RENDER_BUDGET`) with validation; prove with `config::tests::defaults_match_design` (extended), `ranked_render_budget_outside_200_to_1800_is_rejected`.
- [ ] 1.2 Make `rank::fuse` tiered: scores use ranks ≤ 200 only, candidates appearing only beyond rank 200 follow, ordered by RRF over their deeper ranks, and the sequence is cut at `200 + budget`; prove with `rank::tests::window_order_ignores_ranks_beyond_200`, `tail_follows_the_window_without_reordering_it`, `hybrid_first_200_match_the_untiered_order`.
- [ ] 1.3 Raise prefilter retrieval depth from 200 to `min(200 + budget, 2000)` for lexical and semantic lists while facet candidates stay at today's depth; prove with `index::tests::ranked_facets_are_unchanged_by_retrieval_depth` (lexical and hybrid) and `ranked_without_omissions_matches_todays_pages_and_cursors` (identical items and sealed cursor payloads for 45 documents at `limit` 20, both modes).

## 2. Bounded ranked refill

Requires: search-and-activity groups 7–9.

- [ ] 2.1 Replace the 200-position window in `ranked_page` with resolver rounds (`need + 1`, doubling, capped by the budget) and the page cap `min(limit, 200 − shown)`. A fake resolver records each call's ids. Prove with `index::tests::ranked_refills_past_omitted_candidates_without_exceeding_the_result_limit` (200 omitted at ranks 1–200, eligible #201, prefilter path, `limit` 20: exactly that item, `next_cursor` null), `ranked_refills_past_omitted_candidates_in_post_filter`, `ranked_partial_page_after_omissions` (195 omitted, 10 eligible spanning rank 200), `ranked_all_candidates_omitted_returns_empty_page_without_cursor`.
- [ ] 2.2 Prove order and cursors under omissions with `ranked_pages_do_not_repeat_or_skip_across_omissions` (260 documents, every third omitted, follow cursors to the end: each eligible item once, in rank order), `ranked_cursor_holds_only_shown_hashes` (the sealed payload has no omitted or hidden hash), and `ranked_shown_cap_stays_at_200_with_refill` (300 eligible documents, `limit` 100: 100, 100, then a null cursor).
- [ ] 2.3 Prove the work bound and exhaustion with `ranked_work_bound_stops_examination` (budget 200, 400 omitted ahead of an eligible one: empty page, null cursor, resolver saw exactly 200 ids), `ranked_resolver_rounds_double_and_stay_within_the_budget`, and the common case `ranked_first_page_resolves_limit_plus_one_ids`.
- [ ] 2.4 Prove no disclosure and mode coverage with `ranked_hidden_candidates_do_not_consume_the_render_budget` (300 hidden matches, budget 200: page, cursor presence and resolver ids equal those with no hidden documents, in both paths), `ranked_refill_is_identical_under_prefilter_and_post_filter`, `ranked_refill_in_hybrid_mode_keeps_the_window_order` (a fake `QueryEmbedder` and embeddings). REST and MCP both call `SearchService::query`, so no new parity case is needed; the existing `parity::core_search_matches_rest` must keep passing.
- [ ] 2.5 Run `make check` and the project `verify` skill; both pass.

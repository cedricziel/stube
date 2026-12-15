# Design

## Context: where each limit applies today

References are to `origin/main` d268eb8f. A different limit binds each stage.

| Stage | Prefilter path (visible set ≤ `prefilter_limit`) | Post-filter path |
| --- | --- | --- |
| Retrieval | SQL `LIMIT 200` over tuple-visible ids: `candidate_limit = 200` (`index.rs:612`), bound through `scan_limit` (`query.rs:80,147,274`; `semantic.rs:25,90`). | `LIMIT scan_window` raw rows per list, default 500 (`index.rs:615`). Denied rows occupy raw slots. |
| Authorization | Applied in SQL; `retain_prefiltered_candidates` is a set filter (`index.rs:558`, `authz.rs:166`). | All fetched rows are checked, survivors keep their order, and the response is padded to the floor (`index.rs:562`, `authz.rs:64`). |
| Fusion | RRF over ranks ≤ 200 per list (`rank.rs:18-33`), cut to 200 (`rank.rs:10,45`; `index.rs:1009`). | Same code, but ranks are survivor positions up to `scan_window`, so every survivor scores before the cut to 200. |
| Rendering | `ranked_page` takes up to 200 unshown candidates (`index.rs:909`, `cursor.rs:20`), builds snippets for all of them first (`index.rs:878`), resolves them (`index.rs:919`), `render_page` drops omitted ones (`render.rs:33-62`), then `more = rendered.len() > limit` (`index.rs:922`). | Same. |

`has_more = more && displayed.len() < 200` (`index.rs:1032`); an empty page has no cursor (`cursor.rs:64`).

**Why an eligible rank-201 candidate is lost.** Omissions are dropped only after the 200-position window is fixed. In the prefilter path rank 201 is never retrieved. In the post-filter path it is retrieved and authorized, then cut at fusion. If the window holds 200 omitted candidates, `rendered` is empty, `more` is false, and the page is empty with no cursor; with 190 omitted and 10 renderable the page has 10 items and no cursor. Browse refills (`browse_page`, `continue_browse`, bounded by `check_budget`, `index.rs:695,788`; test `browse_refills_past_resolver_omissions`, `index.rs:2618`); ranked does not, although `search-and-activity` `design.md:303` promises it.

**Omission is generic.** One step produces summaries for rendering: `resolve_summaries` (`index.rs:1052`), called by ranked (`:919`) and browse (`:861`). The REST route then re-resolves the returned hits through `objects::resolve` and drops any without a summary (`stube/src/search.rs:279-304`); `core_search` calls the same `search::execute` (`stube/src/core_module.rs:127`, REST `stube/src/search.rs:334`). A candidate the caller is authorized for but whose summary step returns nothing is **omitted**, whatever the source: an `ObjectResolver` today, or a search-only summary source such as the one `photos-online-search` group 1 proposes (a hidden-by-caller asset, a withheld Live Photo clip). Refill depends only on "authorized candidate got no summary", and renders through one seam, so it needs no change when that source arrives.

## Counterexamples that shape the rules

| # | Case | Today | Plain change | Rule |
| --- | --- | --- | --- | --- |
| C1 | Post-filter: X is survivor #201 in both lists (2/261 = 0.00766), Y is #100 in one (1/160 = 0.00625) | X before Y | Scoring ranks ≤ 200 only puts X in a tail behind Y | Post-filter keeps full fusion over all survivors |
| C2 | Post-filter: Z is semantic #5 and lexical #300 (0.01816), W is lexical #1 only (0.01639) | Z before W | Dropping Z's lexical term gives 0.01538, so W first | Same |
| C3 | Prefilter: P is lexical #5 (0.01538), semantic #250 in a deeper list; Q is lexical #1 only (0.01639) | Q before P (semantic list stops at 200) | Plain RRF over deeper lists adds 1/310 to P (0.01861), so P first | Prefilter scores ranks ≤ 200 only, as today |
| C4 | Prefilter: R is lexical #201 only | Never retrieved | Appended after everything scored | Tier 1 follows tier 0 |
| C5 | Post-filter: 100 denied rows outrank Carol's only eligible match, `scan_window` 100 | Match missing (documented residual) | Unchanged | Refill does not widen raw retrieval |
| C6 | Semantic with HNSW: LIMIT 800 instead of 200 | Prefix of 200 | May return a different prefix (`relaxed_order`) | Claim no first-200 identity on HNSW |

## Decisions

**D1. Walk the sequence in rounds.** Rendering takes unshown candidates in sequence order (shown hashes are skipped free), `need = min(limit, 200 − shown)`, and `want = need + 1` when this page can still be followed (`shown + need < 200`), else `want = need`. Round 1 takes `want` candidates; round i+1 takes `min(2 × previous, budget − examined)`. A round makes one summary call per object type present, in sequence order. It stops when renderable unshown items reach `want`, the sequence ends, or the budget is spent. `need = 0` examines nothing.

**D2. Work bound.** New key `[search] ranked_render_budget`: the most unshown candidates one request examines. Default 600, range 200–1800 (so `200 + budget ≤ MAX_SCAN_WINDOW`, `query.rs:60`), env `STUBE_SEARCH__RANKED_RENDER_BUDGET`, validated like its siblings (`config.rs:36-66`). It is separate from `check_budget`, which counts browse authorization checks that hidden rows also spend (`config.rs:13`). 600 is a cost allowance, three times the 200 IDs a page may resolve today. It is not a reach guarantee; reach per path is below.

**D3. The 200-shown cap.** A page holds at most `need` items, so shown items across pages never exceed 200. Today's equivalent holds only while the shown items stay inside the window; the explicit bound survives rank shifts. `limit` stays at most 100 (`stube-sdk/src/search.rs:34`).

**D4. The sequence, per path.** The retrieval depth `D = 200 + budget` is a constant of configuration; it never depends on `limit`, `shown` or the page, so every page of one query recomputes the same sequence.

- *Post-filter:* no scoring change. `fuse` scores every survivor as today (C1, C2) and only the cut moves from 200 to `200 + budget`. Retrieval is unchanged (`scan_window`).
- *Prefilter:* lists are retrieved to `D` instead of 200. `fuse` scores ranks ≤ 200 only (tier 0, as today, C3), then appends candidates whose every rank is > 200 (tier 1), ordered by RRF over their deeper ranks, then `updated_at`, `object_id` (C4), and cuts at `200 + budget`.

**D5. Exactness per path.**

| Path | Holds | Not claimed |
| --- | --- | --- |
| Lexical, either path | `LEXICAL_SQL` orders totally (`ts_rank_cd`, `updated_at`, `object_id`, `query.rs:79`): the first 200 are identical to today and a deeper `LIMIT` extends them | none |
| Semantic exact scan (household vectors ≤ `exact_scan_max`) | Prefix is stable across `LIMIT`s when distances differ at the cut | Rows tied at the cut distance may swap, because the inner `ORDER BY` has no tiebreak (`semantic.rs:8-25`); `max_distance` is applied after the `LIMIT` (`:28`), so the list can be shorter than `D` |
| Semantic HNSW (above `exact_scan_max`; `relaxed_order`, `ef_search` 200, `max_scan_tuples` 200000, `semantic.rs:71-73`) | One sequence per index state (constant `D`), so no repeats and no skips relative to it | First-200 identity and byte-identical facet inputs; a larger `LIMIT` may return a different prefix or fewer rows |

**D6. Cursor and order.** The sealed cursor stays `Ranked { shown: Vec<u64> }`: no new field, existing cursors decode, and it encodes only positions of items shown. Omitted candidates are never recorded; each page re-examines the stale ones ahead of the next renderable item, within the budget.

- No repeats: shown hashes are excluded. No skips: a page takes the first `need` renderable unshown candidates, the next page resumes at the next.
- With stable inputs and `limit ≤ 100`, a cursor implies a non-empty next page: the proof item was found with at most `budget` unshown candidates ahead, and the next page has no more ahead of it than the previous one.
- New documents: the sequence is recomputed per page, so a newer higher-ranked document may appear later and a candidate pushed past the sequence may drop out, as today (`cursor::tests::no_repeats_while_documents_are_indexed`).

**D7. Exhaustion.** If the budget is spent before `want` renderable candidates are found, the page returns what it has, possibly nothing, and `next_cursor` is `null`, even when unexamined candidates remain. A cursor could not promise progress, because the same stale prefix would spend the next budget. The client cannot tell "no more" from "budget spent"; that is the stated limitation. REST re-resolution can additionally shorten a page the core filled, keeping its cursor, when a summary changes between the two calls; refill does not run at that layer.

**D8. Snippets and facets.**

- *Snippets* are built after rendering, once per request, only for the `need` items on the page (not the proof item): at most `min(limit, 200 − shown) ≤ 100` documents, against up to 200 today (`index.rs:878`). Examination up to `budget` never builds snippets. Each snippet is the same query on the same body (first 16 KiB, `query.rs:242`), so text is unchanged.
- *Facets* keep today's inputs. `facet_ids` is the visible set when `facets_exact` (lexical, prefilter), else the deduplicated retrieved candidates (`index.rs:573-587`), and hybrid or semantic-only queries filter facet documents with empty text (`index.rs:960`). The deeper prefilter lists must therefore not feed `facet_ids`: facets use the first 200 of each list, as today (post-filter lists are unchanged). On the exact paths this is identical to today; on HNSW the first 200 of the deeper list can differ, and `facets_exact` is already `false` there. No total is added.

**D9. Sequencing with `photos-online-search` (#815), read-only and not authorized here.** #815 (`design.md:49`, tasks, proposal) describes its R1 fix as "`index.rs` only … within the existing check budget". That is narrower than verified: `check_budget` binds only browse, the cut at 200 is in `rank.rs`, and the new bound is a separate key in `config.rs`. This change supersedes that description for the ranked path; #815's owner updates the wording in #815.

- Either may land first. #815 group 1 moves the search call sites to a new search-render function (task 1.2); refill's rounds call whichever function renders search hits, so both groups keep one omission path. Both keep `browse_refills_past_resolver_omissions` and #815's `summary_omission_drops_hit_and_refills_page` green.
- The pin `photos_search::two_hundred_hidden_matches_hide_an_eligible_201st_until_core_refill` (named in #815 `design.md:49`) is flipped by whichever lands second: if refill group 2 lands after the pin exists, its PR rewrites the pin as a positive test (task 2.6, test-only); if refill lands first, #815's pin-introducing group writes the positive form instead. Needs the owners' agreement.

## Maxima

- Round 1: at most `want ≤ 101` candidates in total, across all types and including the proof item; types only split them, one call per type present (`≤ T` calls, `T` the types in those candidates). With no omissions, a page is exactly one round.
- Request: examined `≤ budget`; rounds `≤ 1 + ceil(log2(budget / want))`; summary calls `≤ rounds × T + examined` (a NotFound answer retries its group id by id, `index.rs:1089`). Example, budget 600 and `limit` 20: rounds 21, 42, 84, 168, 285. With `limit` 100: 101, 202, 297.
- The sequence end truncates a round; `need = 0` makes no call.

## Reach per path

A renderable candidate is reached iff it is in the sequence and fewer than `budget` unshown candidates precede it.

- *Lexical, prefilter:* top `D = 200 + budget` tuple-visible matches. *Post-filter:* the survivors of the top `scan_window` raw rows, so with `scan_window` 100 refill cannot pass 100 raw rows whatever the budget.
- *Semantic:* the nearest `D` (prefilter) or `scan_window` (post-filter) within `max_distance`; HNSW as D5.
- *Hybrid:* the union of both lists, up to `2D` or `2 × scan_window` distinct, in fused order cut at `200 + budget`; reach is by fused position, and a candidate beyond `D` in one list is absent from it.
- *Repeated omissions:* each page re-examines the stale unshown prefix. If `budget` or more stale candidates precede the next renderable one, it is unreachable on every page. Shown items never spend the budget, so reach does not shrink as a client pages.

## Disclosure

- **Denied versus omitted.** A denied candidate is never examined, resolved or charged: prefilter excludes it in SQL; post-filter removes it after the check and before the sequence. An authorized candidate with no summary is omitted, spends the budget and is re-examined per page. Its ID, count and position are never exposed, and the cursor holds only shown hashes.
- **What refill controls.** It adds no dependence on denied objects. Today's post-filter dependence remains and is unchanged: denied rows crowd the raw `scan_window` (`search-and-activity` `design.md:288`; `authz::tests::post_filter_checks_whole_window`), so whether a match beyond raw rank `scan_window` appears depends on how many denied rows outrank it (C5). Refill neither widens nor narrows that, and does not change authorization checks, response-floor padding, facets or `facets_exact`.
- **Timing.** Rounds run after the post-filter floor, as resolver work does today, and are driven by authorized candidates only.

## Data, schema and rollback

No schema, migration, event or SDK change; the index is derived data and nothing lands on disk. The SDK and web contract versions are untouched; no WIT impact. **Rollback:** deploy the previous binary after removing `ranked_render_budget` from the `[search]` section of the config file **and** unsetting `STUBE_SEARCH__RANKED_RENDER_BUDGET`: `env.rs:13-36` maps that variable to `search.ranked_render_budget`, and a key no section claims fails startup (`config/mod.rs:177-178`, `Config::check_unknown`), whatever its origin.

## Risks and trade-offs

- A request may resolve up to 600 IDs against today's 200 when many authorized candidates are stale; ordinary pages resolve at most `limit + 1`. Bounded by the key's range and doubling rounds.
- Each page re-resolves stale candidates because the cursor does not record them; reindex and tombstone expiry remove them. Recording omitted IDs in the cursor is rejected: it breaks "only items shown".
- HNSW households (more than `exact_scan_max` vectors) may see a different first 200 and different inexact facet counts than today; privacy is unaffected, as every input is authorized or prefiltered. Keeping today's HNSW prefix would need a second `LIMIT 200` query; the approver may prefer that cost.
- Candidates beyond the reach rules above stay unreachable.

## Archive order

The delta spec is ADDED-only. `openspec/specs/search` does not exist yet, so a MODIFIED delta could not archive. "Ranked queries reach at most 200 items" in `search-and-activity` stays true: the added requirement states it as a cap on items shown. The two changes archive in either order; requirement names are distinct.

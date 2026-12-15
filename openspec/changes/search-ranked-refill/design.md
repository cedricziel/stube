# Design

## Context: where each limit applies today

References are to `origin/main` d268eb8f. A different limit binds each stage.

| Stage | Prefilter path (visible set ≤ `prefilter_limit`) | Post-filter path |
| --- | --- | --- |
| Retrieval | SQL `LIMIT 200` over tuple-visible ids: `candidate_limit = 200` (`index.rs:612`), bound through `scan_limit` (`query.rs:80,147,274`; `semantic.rs:25,90`). | `LIMIT scan_window` raw rows per list, default 500 (`index.rs:615`, default at `config.rs:96`), taken **before** authorization, so denied rows occupy raw slots. |
| Authorization | In SQL; `retain_prefiltered_candidates` is a set filter (`index.rs:558`, `authz.rs:166`). | All fetched rows are checked, survivors keep their order, and the response is padded to the floor (`index.rs:562`, `authz.rs:64`). |
| Fusion | RRF over ranks ≤ 200 per list (`rank.rs:18-33`), cut to 200 (`rank.rs:10,45`; `index.rs:1009`). | Same code, but ranks are survivor positions up to `scan_window`, so every survivor scores before the cut to 200. |
| Rendering | `ranked_page` takes up to 200 unshown candidates (`index.rs:909`, `cursor.rs:20`), builds snippets for all of them first (`index.rs:878`), resolves them (`index.rs:919`), `render_page` drops omitted ones (`render.rs:33-62`), then `more = rendered.len() > limit` (`index.rs:922`). | Same. |

`has_more = more && displayed.len() < 200` (`index.rs:1032`); an empty page has no cursor (`cursor.rs:64`).

**Why an eligible rank-201 candidate is lost.** Omissions are dropped only after the 200-position window is fixed. In the prefilter path rank 201 is never retrieved. In the post-filter path it is retrieved and authorized, then cut at fusion. With 200 omitted candidates the page is empty with no cursor; with 190 omitted and 10 renderable it has 10 items and no cursor. Browse refills (`browse_page`, `continue_browse`, `check_budget`, `index.rs:695,788`; test `browse_refills_past_resolver_omissions`, `index.rs:2618`); ranked does not, although `search-and-activity` `design.md:303` promises it.

**Omission is generic.** One step produces summaries: `resolve_summaries` (`index.rs:1052`), called by ranked (`:919`) and browse (`:861`). The REST route then re-resolves the returned hits and drops any without a summary (`stube/src/search.rs:279-304`); `core_search` calls the same `search::execute` (`core_module.rs:127`; REST `search.rs:334`). An authorized candidate whose summary step returns nothing is **omitted**, whatever the source: an `ObjectResolver` today, or a search-only summary source such as the one `photos-online-search` proposes. Rounds call the summary step from one place (D9), so a new source needs no refill change.

## Counterexamples that shape the rules

| # | Case | Today | Plain change | Rule |
| --- | --- | --- | --- | --- |
| C1 | Post-filter: X is survivor #201 in both lists (2/261 = 0.00766), Y is #100 in one (1/160 = 0.00625) | X before Y | Scoring ranks ≤ 200 only puts X behind Y | Post-filter keeps full fusion over all survivors |
| C2 | Post-filter: Z is semantic #5 and lexical #300 (0.01816), W is lexical #1 only (0.01639) | Z before W | Dropping Z's lexical term gives 0.01538, so W first | Same |
| C3 | Prefilter: P is lexical #5 (0.01538) and semantic #250 in a deeper list; Q is lexical #1 only (0.01639) | Q before P (semantic list stops at 200) | Plain RRF over deeper lists adds 1/310 to P (0.01861), so P first | Prefilter scores ranks ≤ 200 only, as today |
| C4 | Prefilter: R is lexical #201 only | Never retrieved | Appended after everything scored | Tier 1 follows tier 0 |
| C5 | Post-filter, lexical, `scan_window` 500: 150 omitted survivors then eligible E (survivor #151), `k` denied rows ahead | E visible iff `k + 151 ≤ 500`, so `k ≤ 349` | Unchanged | Pre-existing dependence on denied rows (`search-and-activity` `design.md:288`) |
| C6 | Same, but 200 omitted survivors then E (survivor #201), `k` denied rows ahead | E always cut at 200 | If the cut moves to `200 + budget`: E visible iff `k + 201 ≤ 500`, so `k ≤ 299`, missing at `k = 300` | **Privacy decision P1** |
| C7 | Semantic with HNSW: `LIMIT` 800 instead of 200 | Prefix of 200 | May return a different prefix (`relaxed_order`) | Claim no first-200 identity on HNSW |

C6 traced in code: `lexical_candidates` runs `LEXICAL_SQL` with `LIMIT scan_window` and no authorization (`index.rs:612-630`, `query.rs:66-80`), then `authorize_candidates` drops denied rows (`index.rs:562`). E's raw position is `k + 201`, so it is inside the window only for `k ≤ 299`.

## Decisions

**D1. Walk the sequence in rounds.** Rendering takes unshown candidates in sequence order (shown hashes are skipped free). `need = min(limit, 200 − shown)`; if `need = 0` nothing is examined. A lookahead candidate proves that more exist, and is wanted only when another page is allowed: `want = need + 1` if `shown + need < 200`, else `want = need` (the cap ends the query, so no cursor follows). Round 1 takes `want` candidates; round i+1 takes `min(2 × previous, budget − examined)`. A round makes one summary call per object type present. Examination stops when the page holds `need` items and, if a lookahead is wanted, the lookahead renders; or the sequence ends; or the budget is spent.

**D2. Work bound.** New key `[search] ranked_render_budget`: the most unshown candidates one request examines. Default 600, range 200–1800 (so `200 + budget ≤ MAX_SCAN_WINDOW`, `query.rs:60`), env `STUBE_SEARCH__RANKED_RENDER_BUDGET`, validated like its siblings (`config.rs:36-66`). It is separate from `check_budget`, which counts browse authorization checks that denied rows also spend (`config.rs:13`). 600 is a cost allowance, three times the 200 IDs a page may resolve today, not a reach guarantee.

**D3. The 200-shown cap.** A page holds at most `need` items, so shown items never exceed 200. `limit` stays at most 100 (`stube-sdk/src/search.rs:34`).

**D4. The sequence, per path.** Retrieval depth `D = 200 + budget` is a configuration constant, independent of `limit`, `shown` and the page, so every page of one query recomputes the same sequence.

- *Prefilter:* lists are retrieved to `D` instead of 200. `fuse` scores ranks ≤ 200 only (tier 0, C3), appends candidates whose every rank is > 200 (tier 1) by RRF over their deeper ranks, `updated_at`, `object_id` (C4), and cuts at `200 + budget`.
- *Post-filter:* scoring is unchanged (C1, C2), and retrieval is unchanged (`scan_window`). The cut stays at 200 unless privacy decision P1 accepts the extension below; then it moves to `200 + budget`.

**D5. Exactness per path.**

| Path | Holds | Not claimed |
| --- | --- | --- |
| Lexical, either path | `LEXICAL_SQL` orders totally (`ts_rank_cd`, `updated_at`, `object_id`, `query.rs:79`): the first 200 equal today's and a deeper `LIMIT` extends them | none |
| Semantic exact scan (household vectors ≤ `exact_scan_max`) | Prefix stable across `LIMIT`s when distances differ at the cut | Rows tied at the cut distance may swap, because the inner `ORDER BY` has no tiebreak (`semantic.rs:8-25`); this qualifies every order and facet claim for semantic and hybrid queries. `max_distance` applies after the `LIMIT` (`:28`), so the list can be shorter than `D` |
| Semantic HNSW (above `exact_scan_max`; `relaxed_order`, `ef_search` 200, `max_scan_tuples` 200000, `semantic.rs:71-73`) | One sequence per index state, so no repeats and no skips relative to it | First-200 identity and byte-identical facet inputs; a larger `LIMIT` may return a different prefix or fewer rows |

**D6. Cursor and order.** The sealed cursor stays `Ranked { shown: Vec<u64> }`: no new field, existing cursors decode, and it encodes only positions of items shown. Omitted candidates are never recorded; each page re-examines the stale ones ahead of the next renderable item, within the budget.

- No repeats: shown hashes are excluded. No skips: a page takes the first `need` renderable unshown candidates.
- With stable inputs and `limit ≤ 100`, a cursor implies a non-empty next page: its lookahead was found with at most `budget` unshown candidates ahead, and the next page has no more ahead of it.
- New documents: the sequence is recomputed per page, so a newer higher-ranked document may appear later and a candidate pushed past the sequence may drop out, as today (`cursor::tests::no_repeats_while_documents_are_indexed`).
- Sealed cursors carry a fresh random nonce per seal (`stube-db/src/sealer.rs:266`, used by `stube-gateway/src/cursors.rs:20`), so two cursors for the same page differ on the wire. Tests compare cursor presence, follow each cursor on its own surface and compare the next page's items; only in-crate tests with a deterministic fake compare decoded payloads.

**D7. Exhaustion.** If the budget is spent before the page and its wanted lookahead are complete, the page returns what it has, possibly nothing, and `next_cursor` is `null`, even when unexamined candidates remain: a cursor could not promise progress, since the same stale prefix would spend the next budget. The client cannot tell "no more" from "budget spent". REST re-resolution can also shorten a page the core filled, keeping its cursor, when a summary changes between the two calls; refill does not run there.

**D8. Snippets and facets.**

- *Snippets* are built after rendering, once per request, for the `need` page items only: at most `min(limit, 200 − shown) ≤ 100` documents against up to 200 today (`index.rs:878`). Examining up to `budget` candidates builds none. Each is the same query on the same body (first 16 KiB, `query.rs:242`).
- *Facets* keep today's inputs. `facet_ids` is the visible set when `facets_exact` (lexical, prefilter), else the deduplicated retrieved candidates (`index.rs:573-587`); hybrid and semantic-only queries filter facet documents with empty text (`index.rs:960`). Deeper prefilter lists must not feed `facet_ids`: facets use the first 200 of each list. Lexical prefilter facets stay exact over the visible set and do count documents beyond rank 200. For hybrid and semantic-only queries the claim is: a document beyond rank 200 in every list is not counted. It holds on the exact paths up to distance ties at the cut; on HNSW the first 200 of the deeper list can differ and `facets_exact` is already `false`. No total is added.

**D9. Hand-off to `photos-online-search` (#815), read-only.** This change edits, rewrites and approves nothing there.

- *Proof on main.* Main has only `ObjectResolver` and the private `resolve_summaries` (`index.rs:1052`); no search-only summary provider exists. Refill groups 1–2 therefore prove omission with a **resolver-shaped fake** (an `ObjectResolver` that omits, as `NoteResolver` does in `index::tests`) and add no new trait or seam. Production calls the summary step from exactly one place, the round function, so a later provider replaces that one call.
- *Landing order.* #815 group 1 (task 1.2) moves the search call sites at `index.rs:861,:919` to a new search-render function, the same render path the rounds rewrite. Either order works: the group that lands second adapts that single call site and keeps the other's tests green (`browse_refills_past_resolver_omissions`, #815's `summary_omission_drops_hit_and_refills_page`). Preferred: refill groups 1–2 first, so #815 group 1 swaps one call inside the round function, and in every case before #815 group 5.
- *Test ownership.* Refill owns the resolver-shaped omission, per-caller, budget, hybrid and parity proofs. Provider-shaped tests, the real Photos provider proof and the positive form of #815's pin `photos_search::two_hundred_hidden_matches_hide_an_eligible_201st_until_core_refill` are #815's owner's, at its group 1 and group 5.
- *When the pin turns positive.* On the prefilter path under either P1 outcome, once refill groups 1–2 have landed; on the post-filter path only after gated group 3, which exists only under P1 (a). Under P1 (b) it stays as it is today for post-filter callers.
- #815's "`index.rs` only, within the existing check budget" wording is narrower than verified: `check_budget` binds only browse, the cut is in `rank.rs`, and the key is in `config.rs`; its owner decides how to update it.

## Decisions needing approval

**P1. Post-filter privacy (unapproved; decide before implementation).** The post-filter path takes the raw `scan_window` before authorization, so which survivors exist depends on the number of denied rows ahead of them (C5, existing and accepted at `search-and-activity` `design.md:288`). Moving the post-filter cut past 200 extends that same mechanism to survivor ranks 201 and beyond (C6): E's presence then reveals a bound on how many denied rows rank ahead, and `k = 299` versus `k = 300` flips it at `scan_window` 500. This is not the query-less browse tail of #815's C2, which reveals that omitted objects lie beyond a full page. It applies only to callers on the post-filter path (visible set above `prefilter_limit`, or `all_objects`, `authz.rs:39`). Options:

| Option | Gives | Gives up |
| --- | --- | --- |
| (a) Accept the extended dependence | The outcome for post-filter households: an eligible rank-201 result is found (within the raw window) | A wider inference about denied rows for those callers; the existing mechanism, longer reach |
| (b) Prefilter-only refill; post-filter cut stays 200 | No new dependence on denied rows anywhere | The outcome for post-filter households, who keep the false empty page: exactly the large libraries (above 20,000 visible objects) |
| (c) Post-filter refill only when the raw window was not full, or an authorization-aware continuation of the raw scan bounded by a budget | Narrower reach, or a farther boundary | No privacy gain: the first makes presence depend on whether denied plus authorized matches total fewer than `scan_window`, the second moves the threshold to its budget and adds checks and a C2-like shape |

**Recommendation: (a), explicitly approved, with the work staged so (b) is the safe first increment.** The mechanism is already accepted for exactly these callers, the extension adds reach not a channel, and (b) silently drops the user outcome for the households with most photos. The post-filter cut therefore lands in its own group (3) that does not start until P1 is decided. If the user chooses (b), the outcome is delivered for prefilter households only, and #815 must keep describing R1 as open for post-filter callers. Nothing here accepts the risk.

**P2. Retrieval cost (unapproved).** Defaults: prefilter retrieval grows from 200 to `D = 800` rows per list (maximum 2000, four times today's 200 at default), hybrid fusion from at most 400 to at most 1600 candidates (4000 at maximum), resolver work from at most 200 IDs per page to at most 600 per request when stale candidates exist (ordinary pages: at most `need + 1 ≤ 101`, below today's 200). Lexical `ts_rank_cd` and the exact semantic scan evaluate every match whatever the `LIMIT`, so the extra is 600 more rows returned and sorted per list, not more ranking. HNSW work is the open part: `relaxed_order` iterative scans continue until `LIMIT` rows pass the filters or `max_scan_tuples` (200000) is reached, so a deeper `LIMIT` with the `object_id = ANY` prefilter can scan more tuples. These are estimates, unmeasured. Proposed future acceptance measurement, not run here and not a pass/fail test: `ranked_retrieval_depth_latency_check`, recorded in the implementing PR: p95 of lexical and hybrid prefilter queries on a household at `exact_scan_max` (50,000 documents), depth 800 against depth 200. If either exceeds 1.25 times, switch to lazy deepening (retrieve 200, re-query deeper only when the window is exhausted without filling the page), at the cost of a second query on refill pages and per-page sequences that differ on HNSW.

**Preconditions.** The instance-wide HNSW index and its settings (`ef_search`, `iterative_scan`, `max_scan_tuples`, `semantic.rs:71-73`) are unchanged: this change builds no index and sets nothing. Other approvals: the key and default (D2), the amended resolver-cost bound (Maxima), the per-path fusion rule (D4), the HNSW trade-off (D5, Risks).

## Maxima

- Round 1: at most `want ≤ 101` candidates in total, across all types and including the lookahead: `want = need + 1` only when `shown + need < 200`. At `shown = 190`, `limit = 20`: `need = 10`, `want = 10`, no lookahead, no cursor, shown never passes 200. At `need = 0` no call is made. Types only split a round: one call per type present (`≤ T`).
- Request: examined `≤ budget`; rounds `≤ 1 + ceil(log2(budget / want))`; summary calls `≤ rounds × T + examined` (a NotFound answer retries its group id by id, `index.rs:1089`). Budget 600 and `limit` 20: rounds 21, 42, 84, 168, 285; `limit` 100: 101, 202, 297.
- The sequence end truncates a round and stops examination.

## Reach per path

A renderable candidate is reached iff it is in the sequence and fewer than `budget` unshown candidates precede it.

- *Lexical, prefilter:* top `D = 200 + budget` visible matches. *Post-filter:* survivors of the top `scan_window` raw rows, cut at 200 (P1 b) or `200 + budget` (P1 a); with `scan_window` 100 refill cannot pass 100 raw rows.
- *Semantic:* nearest `D` (prefilter) or `scan_window` (post-filter) within `max_distance`; HNSW as D5.
- *Hybrid:* the union of both lists, up to `2D` or `2 × scan_window`, in fused order; reach is by fused position, and a candidate beyond `D` in one list is absent from it.
- *Repeated omissions:* each page re-examines the stale unshown prefix; with `budget` or more stale candidates ahead, the next renderable one is unreachable on every page. Shown items never spend the budget.

## Disclosure

- **Denied versus omitted.** A denied candidate is never examined, resolved or charged: prefilter excludes it in SQL, post-filter removes it after the check and before the sequence. An omitted candidate spends the budget and is re-examined per page. No ID, count or position of either is exposed; the cursor holds only shown hashes.
- **Prefilter:** items, page length, cursor presence, facets and counts do not depend on denied objects.
- **Post-filter:** today's dependence through the raw `scan_window` (C5) remains. Under P1 (b) refill adds nothing to it; under P1 (a) it reaches survivor ranks 201 and beyond (C6). Authorization checks, floor padding, facets and `facets_exact` are unchanged either way. The base scenario "Post-filter window limit" says the response reveals no hidden document, count or position: true of the payload, not of an inference from E's presence, which is what P1 is about.
- **Timing.** Rounds run after the post-filter floor, as resolver work does today, and are driven by authorized candidates only.

## Data, schema and rollback

No schema, migration, event or SDK change; the index is derived data and nothing lands on disk. No contract bump; no WIT impact. **Rollback:** deploy the previous binary after removing `ranked_render_budget` from the `[search]` section of the config file **and** unsetting `STUBE_SEARCH__RANKED_RENDER_BUDGET`: `env.rs:13-36` maps it to `search.ranked_render_budget`, and a key no section claims fails startup (`config/mod.rs:177-178`, `Config::check_unknown`).

## Risks and trade-offs

- A request may resolve up to 600 IDs against today's 200 when many authorized candidates are stale; each page re-resolves them because the cursor does not record them (rejected: it would break "only items shown").
- HNSW households may see a different first 200 and different inexact facet counts than today; privacy is unaffected as every input is authorized or prefiltered. A second `LIMIT 200` query would avoid it, at its cost.
- P1 and P2 are open; candidates beyond the reach rules stay unreachable.

## Archive order

The delta spec is ADDED-only because `openspec/specs/search` does not exist yet. "Ranked queries reach at most 200 items" in `search-and-activity` stays true: the added requirement states it as a cap on items shown. The two changes archive in either order.

Archive outcome per P1 decision (both unapproved):

- **(a):** all requirements archive, including "Post-filter ranked refill is limited by the raw scan window", and group 3 is implemented. The clause "except where the post-filter extension requirement applies" in the first requirement then applies.
- **(b):** the post-filter requirement is dropped from the delta, group 3 is not implemented, and the same PR deletes that clause, leaving "at most 200 on the post-filter path". Every other scenario is labeled prefilter or path-independent (scoring, cap, cursor, facets), so none changes.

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
| C6 | Same, but 200 omitted survivors then E (survivor #201), `k` denied rows ahead | E always cut at 200 | If the cut moves to `200 + budget`: E visible iff `k + 201 ≤ 500`, so `k ≤ 299`, missing at `k = 300` | Not a rule of this change: see "Deferred: post-filter extension" |
| C7 | Semantic with HNSW: `LIMIT` 800 instead of 200 | Prefix of 200 | May return a different prefix (`relaxed_order`) | Claim no first-200 identity on HNSW |

C6 is the reason the post-filter cut does not move here; its trace is in "Deferred: post-filter extension".

## Decisions

**D1. Walk the sequence in rounds.** Rendering takes unshown candidates in sequence order (shown hashes are skipped free). `need = min(limit, 200 − shown)`; if `need = 0` nothing is examined. A lookahead candidate proves that more exist, and is wanted only when another page is allowed: `want = need + 1` if `shown + need < 200`, else `want = need` (the cap ends the query, so no cursor follows). Round 1 takes `want` candidates; round i+1 takes `min(2 × previous, budget − examined, candidates left in the sequence)`, so a round never exceeds the budget still unspent or the end of the sequence. A round makes one summary call per object type present. Examination stops when the page holds `need` items and, if a lookahead is wanted, the lookahead renders; or the sequence ends; or the budget is spent.

**D2. Work bound.** New key `[search] ranked_render_budget`: the most unshown candidates one request examines. Default 600, range 200–1800 (so `200 + budget ≤ MAX_SCAN_WINDOW`, `query.rs:60`), env `STUBE_SEARCH__RANKED_RENDER_BUDGET`, validated like its siblings (`config.rs:36-66`). It is separate from `check_budget`, which counts browse authorization checks that denied rows also spend (`config.rs:13`). 600 is a cost allowance, three times the 200 IDs a page may resolve today, not a reach guarantee.

**D3. The 200-shown cap.** A page holds at most `need` items, so shown items never exceed 200. `limit` stays at most 100 (`stube-sdk/src/search.rs:34`).

**D4. The sequence, per path.** Retrieval depth `D = 200 + budget` is a configuration constant, independent of `limit`, `shown` and the page, so every page of one query recomputes the same sequence.

- *Prefilter:* lists are retrieved to `D` instead of 200. `fuse` scores ranks ≤ 200 only (tier 0, C3), appends candidates whose every rank is > 200 (tier 1) by RRF over their deeper ranks, `updated_at`, `object_id` (C4), and cuts at `200 + budget`.
- *Post-filter:* scoring (C1, C2), retrieval (`scan_window`) and the cut at 200 are unchanged. Rounds still run over those 200 candidates, so a post-filter page holds the same items, in the same order, with the same `next_cursor` presence as today; only the summary calls are batched. Moving the cut is a deferred decision, below.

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

- *Proof on main.* Main has only `ObjectResolver` and the private `resolve_summaries` (`index.rs:1052`); no search-only summary provider exists. Refill group 2 therefore proves omission with a **resolver-shaped fake** (an `ObjectResolver` that omits, as `NoteResolver` does in `index::tests`) and add no new trait or seam. Production calls the summary step from exactly one place, the round function, so a later provider replaces that one call.
- *Landing order of the code.* #815 group 1 (task 1.2) moves the search call sites at `index.rs:861,:919` to a new search-render function, the same render path the rounds rewrite. Either order works: the group that lands second adapts that single call site and keeps the other's tests green (`browse_refills_past_resolver_omissions`, #815's `summary_omission_drops_hit_and_refills_page`). Preferred: refill group 2 first, so #815 group 1 swaps one call inside the round function.
- *The pin.* #815 task 5.2 writes `photos_search::two_hundred_hidden_matches_hide_an_eligible_201st_until_core_refill` in `server/crates/stube/tests/photos_search.rs` in its negative form. That file is not in this change's write set, and #815 group 5 has `Requires: photos-online-search groups 1–4` with no dependency on this change, so no checker or playbook step orders the two. This change therefore enforces the coordination from its side: task 2.1 is a stop-and-report check before refill group 2 changes ranked behavior.
- *Path of the pin's fixture is not assumed.* A caller whose real `list_objects` returns a bounded id list within `prefilter_limit` is prefilter; a caller whose page says `all_objects` (an admin or owner, `authz.rs:39`) or whose visible set exceeds `prefilter_limit` is post-filter. Before the pin flips, whoever flips it states which page shape and visible count the fixture's caller gets. If the caller is post-filter, refill groups 1–3 do not change the pin: it stays negative, and #815 keeps describing R1 as open for post-filter callers until the deferred amendment lands.
- *Who owns the atomic negative-to-positive flip:*
  - **Refill lands first** (order A): #815's owner, in its group 5 PR, writes the pin in its positive form from the start **only for a verified prefilter caller**, so the negative form never lands for that caller; for a post-filter caller the pin stays negative. This change makes no edit.
  - **#815 group 5 lands first** (order B) **and the pin's caller is prefilter:** refill group 2 would turn the pin red on `main`. Neither PR's write set lets either make the flip atomically. It needs an approved amendment to this change's write set naming that single test, landing in the same PR as refill group 2 so `main` is never red, and agreed with #815's owner. Until then, task 2.1 stops refill group 2; it edits no #815 file, merges nothing and reports. Nothing here approves or performs that amendment. The same stop-and-report applies to #815's `summary_omission_drops_hit_and_refills_page` if it would turn red against the round function (task 2.1), and the check repeats immediately before merge.
  - **#815 group 5 first, pin's caller post-filter:** no flip; nothing to coordinate.
- *Flag for #815's owner (no edit here).* When this change lands, #815's open R1 text becomes stale and its owner must update it: the "Ranked window (open decision R1)" bullet of its `design.md`, the matching line of its proposal Impact, the wording of its task 5.2 pin (a prefilter caller finds the 201st; a post-filter caller still does not), and the empty-state copy and tests that assume a possible missed 201st (its task 7.2). #815's "R1 open" stays accurate only for post-filter callers.
- *Test ownership.* Refill owns the resolver-shaped omission, per-caller, budget, hybrid and parity proofs. Provider-shaped tests, the real Photos provider proof and the positive form of the pin are #815's owner's, at its group 1 and group 5 (or in the flip above). The pin turns positive only for a verified prefilter caller, once refill group 2 has landed (group 1 changes nothing observable).
- #815's "`index.rs` only, within the existing check budget" wording is narrower than verified: `check_budget` binds only browse, the cut is in `rank.rs`, and the key is in `config.rs`; its owner decides how to update it.

## Decisions needing approval

P1, the post-filter extension, is not one of them: it is deferred and no task or requirement here depends on it (see "Deferred: post-filter extension" below).

**P2. Retrieval cost (unapproved).** Defaults: prefilter retrieval grows from 200 to `D = 800` rows per list (maximum 2000, four times today's 200 at default), hybrid fusion from at most 400 to at most 1600 candidates (4000 at maximum), resolver work from at most 200 IDs per page to at most 600 per request when stale candidates exist (ordinary pages: at most `need + 1 ≤ 101`, below today's 200). Lexical `ts_rank_cd` and the exact semantic scan evaluate every match whatever the `LIMIT`, so the extra is 600 more rows returned and sorted per list, not more ranking. HNSW work is the open part: `relaxed_order` iterative scans continue until `LIMIT` rows pass the filters or `max_scan_tuples` (200000) is reached, so a deeper `LIMIT` with the `object_id = ANY` prefilter can scan more tuples. These are estimates, unmeasured. Proposed merge gate, not run here (task 2.7): `ranked_retrieval_depth_latency_check`, recorded on the group-2 PR **before it is merged**, so no user gets the deeper retrieval before it is measured. It measures three scenarios as a bounded non-owner on the prefilter path, with at least D eligible matches per list: lexical; hybrid at or below `exact_scan_max`; and hybrid above it with the HNSW index present. Each run must prove its path, mode, bound depth, rows returned and plan from the throwaway database's statement log or plans, because the response does not show them. The end-to-end p95 of the PR must be at most 1.25 times that of unchanged `main` in each scenario, and a reviewer confirms the evidence on the PR. A wrong path, a mode fallback, an underfilled fixture, a wrong plan, missing proof or a ratio above 1.25 stops the merge and is reported. Only the default depth is covered; the maximum (`D` = 2000) is unmeasured. If the gate fails, implementation stops and reports. Lazy deepening (retrieve 200, re-query to the same `D` only when the window is exhausted without filling the page) is **not** adopted silently: it needs its own approved amendment. On the exact paths (lexical; exact semantic scan) it would keep the sequence by construction, because it re-queries to the same `D` under the same total order and tier 0 is the same first 200 of every list, so order, cursors and no repeats or skips hold; the amendment must prove that with a test that compares the eager and lazy sequences. On HNSW it does not preserve them: the deeper `LIMIT` may return a different prefix (C7), so a page that deepened and one that did not can follow different sequences, breaking "one sequence per index state" (D5, D6). The amendment must either keep eager retrieval on HNSW or accept and state that loss. It costs a second query on refill pages.

**Preconditions.** The instance-wide HNSW index and its settings (`ef_search`, `iterative_scan`, `max_scan_tuples`, `semantic.rs:71-73`) are unchanged: this change builds no index and sets nothing. **Approval before work:** merging PR #817 (this proposal text) and starting any implementation group each need the user's explicit approval of P2, the key and default, the resolver-cost bound, the per-path fusion rule and the HNSW trade-off; review or merge of the text implies none of them. Other approvals needed: the key and default (D2), the amended resolver-cost bound (Maxima), the per-path fusion rule (D4), the HNSW trade-off (D5, Risks).

## Maxima

- Round 1: at most `want ≤ 101` candidates in total, across all types and including the lookahead: `want = need + 1` only when `shown + need < 200`. At `shown = 190`, `limit = 20`: `need = 10`, `want = 10`, no lookahead, no cursor, shown never passes 200. At `need = 0` no call is made. Types only split a round: one call per type present (`≤ T`).
- Request: examined `≤ budget`; rounds `≤ 1 + ceil(log2(budget / want))`; summary calls `≤ rounds × T + examined` (a NotFound answer retries its group id by id, `index.rs:1089`). Budget 600 and `limit` 20: rounds 21, 42, 84, 168, 285; `limit` 100: 101, 202, 297.
- The sequence end truncates a round and stops examination.

## Reach per path

A renderable candidate is reached iff it is in the sequence and fewer than `budget` unshown candidates precede it.

- *Lexical, prefilter:* top `D = 200 + budget` visible matches. *Post-filter:* survivors of the top `scan_window` raw rows, cut at 200, as today.
- *Semantic:* nearest `D` (prefilter) or `scan_window` (post-filter) within `max_distance`; HNSW as D5.
- *Hybrid:* the union of both lists, up to `2D` or `2 × scan_window`, in fused order; reach is by fused position, and a candidate beyond `D` in one list is absent from it.
- *Repeated omissions:* each page re-examines the stale unshown prefix; with `budget` or more stale candidates ahead, the next renderable one is unreachable on every page. Shown items never spend the budget.

## Disclosure

- **Denied versus omitted.** A denied candidate is never examined, resolved or charged: prefilter excludes it in SQL, post-filter removes it after the check and before the sequence. An omitted candidate spends the budget and is re-examined per page. No ID, count or position of either is exposed; the cursor holds only shown hashes.
- **Prefilter:** items, page length, cursor presence, facets and counts do not depend on denied objects.
- **Post-filter:** unchanged. The raw `scan_window` is still taken before authorization (C5, accepted at `search-and-activity` `design.md:288`), the cut stays at 200, and facets, `facets_exact`, checks and floor padding are as today; refill adds no dependence on denied rows there. The base scenario "Post-filter window limit" says the response reveals no hidden document, count or position: true of the payload, not of an inference from a result's presence, which is what the deferred decision is about.
- **Timing.** Rounds run after the post-filter floor, as resolver work does today, and are driven by authorized candidates only.

## Data, schema and rollback

No schema, migration, event or SDK change; the index is derived data and nothing lands on disk. No contract bump; no WIT impact. **Rollback:** deploy the previous binary after removing `ranked_render_budget` from the `[search]` section of the config file **and** unsetting `STUBE_SEARCH__RANKED_RENDER_BUDGET`: `env.rs:13-36` maps it to `search.ranked_render_budget`, and a key no section claims fails startup (`config/mod.rs:177-178`, `Config::check_unknown`).

## Risks and trade-offs

- A request may resolve up to 600 IDs against today's 200 when many authorized candidates are stale; each page re-resolves them because the cursor does not record them (rejected: it would break "only items shown").
- HNSW households may see a different first 200 and different inexact facet counts than today; privacy is unaffected as every input is authorized or prefiltered. A second `LIMIT 200` query would avoid it, at its cost.
- Post-filter households (visible set above `prefilter_limit`, or `all_objects`) keep today's false empty page until a separate amendment decides P1; this change does not deliver the outcome for them and says so.
- P2 is open; candidates beyond the reach rules stay unreachable. The latency gate covers the default depth only (maximum depth unmeasured), and a gate run on the wrong caller, mode or path would pass on unchanged code, which is why task 2.7 rejects such evidence.

## Landing stages

Each stage is traced against `main` (today's code: depth 200, fusion cut 200 on both paths, `cursor::ranked_page(&eligible, previous_shown, 200)` at `index.rs:909`, `has_more = more && displayed.len() < 200` at `:1032`).

| After | Production behavior vs `main` | #815 tests | Why it is safe |
| --- | --- | --- | --- |
| Group 1 | **Identical** on both paths. The key is validated and unread; `fuse` is path-aware but production passes today's depth and cut | None changes (no observable change) | A deeper sequence must not meet the old pager: it takes 200 *unshown* positions and checks the 200-shown cap only after the page, so with 300 matches at `limit` 30 page 7 would start at shown 180 and return 30 (210 shown), and with 150 of 230 omitted all 80 renderable would be reachable before the #815 check (task 2.1) ran |
| Group 2 | Prefilter: depth and cut `200 + budget`, bounded rounds pager; post-filter: cut 200, same items, order and cursor presence | The pin and `summary_omission_drops_hit_and_refills_page` can turn red here, so 2.1 runs before the PR and again before merge | The depth switch, the pager and the swap of both transitional guards land in one commit (2.2), which merges only after the latency gate (2.7) passes |
| Group 3 | Tests only (parity, invariants) | None | No production change |

**Timing of the latency gate.** Group 1 and group 3 change no retrieval, so neither is gated. The gate belongs to group 2 because its commit 2.2 is the only one that raises retrieval depth: the measurement is taken on the PR branch against `main` after 2.2 is implemented and before the PR merges (task 2.7), so `main` never serves the deeper depth unmeasured. A failed, rejected or missing measurement stops the merge and is reported; the threshold is a proposal the user must approve with P2, and the fallback (lazy deepening) is a separate amendment (P2).

**Why the gate names its caller, mode and depth.** `visible_ids` returns `None` for any `all_objects` page (an owner or admin, `authz.rs:36-42`, `stube-sdk/src/authz.rs:580-600`) or a visible set above `prefilter_limit` (`config.rs:95`), and the post-filter path keeps `candidate_limit = scan_window` (`index.rs:612-616`) while 2.2 leaves its cut at 200; a gate run on that path would measure unchanged code and pass. `select_mode` turns hybrid into lexical when no `QueryEmbedder` matches the space (`rank.rs:49-66`, `index.rs:532-543`), so a hybrid run without a registered embedder would measure lexical twice, and the harness must register a non-zero one. The response exposes only `facets_exact` (`index.rs:573`), so the proof comes from the throwaway database.

**Exact scan and HNSW are separate measurements; the gate covers both.** The exact scan runs when the household's embeddings in the space number at most `exact_scan_max` (50,000, `semantic.rs:45-53`); above it HNSW runs with `relaxed_order`, `ef_search` 200 and `max_scan_tuples` 200000 (`semantic.rs:69-75`) and the `visible` array as a filter, where a deeper `LIMIT` may stop early and return fewer rows. Chosen: **measure HNSW too**, because it is feasible with a test-only harness (task 2.7): an `#[ignore]`d file under `server/crates/stube/tests/` reuses the parity `Fixture` (the real `server::load` and `serve` in process on a throwaway `TestDb`) with its own deterministic non-zero embedder, since no production module contributes a `QueryEmbedder` and the existing fixture embedder returns a zero vector that cannot yield D candidates within `max_distance`. It seeds 50,001 or more synthetic vectors of the space's dimension, and the HNSW index comes from `ensure_indexes` at startup (`spaces.rs:200-241`), not manual DDL. Proof runs (`auto_explain` on the throwaway container) are separate from timing runs, which run with logging off; the exact arm is proven by a brute-force cosine comparison, the HNSW arm by an Index Scan on `search_embeddings_hnsw_<space>`. `exact_scan_max` is not lowered: `validate()` does not bound it (`config.rs:37-60`), and a lowered threshold would measure a different boundary. If the index-scan plan cannot be proven, the HNSW scenario counts as not recorded and the gate does not narrow itself; narrowing the guarantee to the exact path, with HNSW cost an open item, is the user's decision with P2.

## Readiness, dispatch and archive

**Readiness trace.** `scripts/check-requires.py` only checks that each `Requires:` reference names a real group and title; it reads no prose and cannot express an approval. The playbook (`docs/implementation-playbook.md:7`) calls a group ready when its `Requires:` groups are ticked on `origin/main` and the previous group of the change is ticked. A heading note such as "starts only after P1 is decided" is therefore not a gate: a worker could dispatch that group as soon as group 2 was ticked, and the unticked gated group would also block the parity group behind it by the "previous group" rule. So no group is gated by prose: every group is dispatchable and prefilter-only, sequenced 1 → 2 → 3 by real `Requires:` lines (group 1 observably changes nothing, group 2 is the behavior change), and none extends the post-filter path.

**Archive trace.** `openspec archive <change> --yes` (run only on a scratch copy of `openspec/`, never in the repository) merges every ADDED requirement into a new `openspec/specs/search/spec.md` as normative text, warns on incomplete tasks and continues. A delta that kept a gated post-filter requirement would archive it too, including "If accepted, post-filter ranked pages SHALL extend their sequence…" and a conditional SHALL, enacting an unapproved decision or contradicting an unbuilt group. The delta therefore holds the 6 requirements the three groups implement, with no conditional text, and archives cleanly with no P1 decision. The delta is ADDED-only because `openspec/specs/search` does not exist yet. "Ranked queries reach at most 200 items" in `search-and-activity` stays true: the added requirement states it as a cap on items shown. The two changes archive in either order.

## Deferred: post-filter extension (P1), unapproved and not part of this change

Nothing in this change's delta spec or task groups implements, schedules or presumes this. It is kept so a later amendment need not rediscover it. It becomes work only through an amendment approved by the user that (i) adds a requirement to the delta spec, (ii) adds a task group with its own `Requires:` line, and (iii) records a decision on P1; none of the three exists.

**The problem.** The post-filter path takes the raw `scan_window` before authorization (`lexical_candidates` runs `LEXICAL_SQL` with `LIMIT scan_window` and no authorization, `index.rs:612-630`, `query.rs:66-80`; then `authorize_candidates` drops denied rows, `index.rs:562`), so which survivors exist depends on how many denied rows rank ahead of them (C5, existing). Moving the post-filter cut from 200 to `200 + budget` extends that mechanism to survivor ranks 201 and beyond (C6): with `k` denied rows ahead, E sits at raw position `k + 201`, inside the window only for `k ≤ 299` at `scan_window` 500. E's presence then reveals a bound on denied rows, and `k = 299` versus `k = 300` flips it. This is not the query-less browse tail of #815's C2, which reveals that omitted objects lie beyond a full page. It applies only to callers on the post-filter path (visible set above `prefilter_limit`, or `all_objects`, `authz.rs:39`).

| Option | Gives | Gives up |
| --- | --- | --- |
| (a) Accept the extended dependence | The outcome for post-filter households: an eligible rank-201 result is found (within the raw window) | A wider inference about denied rows for those callers; the existing mechanism, longer reach |
| (b) Keep the post-filter cut at 200 (this change as written) | No new dependence on denied rows anywhere | The outcome for post-filter households, who keep the false empty page: exactly the large libraries (above 20,000 visible objects) |
| (c) Post-filter refill only when the raw window was not full, or an authorization-aware continuation of the raw scan bounded by a budget | Narrower reach, or a farther boundary | No privacy gain: the first makes presence depend on whether denied plus authorized matches total fewer than `scan_window`, the second moves the threshold to its budget and adds checks and a C2-like shape |

**Recommendation, not an approval:** (a), explicitly approved, as its own staged amendment on top of this change, because the mechanism is already accepted for exactly these callers, the extension adds reach not a channel, and (b) drops the outcome for the households with most photos. If it is never approved, this change is (b), and #815 must keep describing R1 as open for post-filter callers. Nothing here accepts the risk.

**What the amendment would add** (draft, undispatchable until approved): a requirement that post-filter pages extend their sequence past 200 survivors, limited to the authorized survivors of the top `scan_window` raw rows per list, with its scenarios; the post-filter cut moved to `200 + budget` in `rank::fuse`; and a task group requiring this change's group 2 with these tests, all on a post-filter fixture (`Grants::listing(ListedObjects::all())` before every request, `grant(id, allowed)`, `scan_window` 500 pinned, lexical only so there is one list):

- *Rank-201 proof:* `index::tests::ranked_refills_past_omitted_candidates_in_post_filter`: exactly 201 matches granted, 200 best omitted: the 201st is returned.
- *Denied-row edge:* `post_filter_refill_reach_depends_on_denied_rows_before_the_scan_window_edge`: no `QueryEmbedder` is registered, so E's raw rank is exactly `k + 201`; documents ordered by `updated_at` descending with identical text so `ts_rank_cd` ties; the `k` newest are denied, then 200 granted documents the resolver omits, then E oldest; no other match: E returned for `k` 299, missing for `k` 300.
- *Replaces:* `post_filter_cut_stays_200_when_the_first_200_are_omitted` (task 1.1, which flips only under such an approved amendment) and the delta scenario "Post-filter sequence is not deepened" would be replaced by the rank-201 proof above in the same amendment, because they assert today's behavior.
- *Unchanged by it:* the crowding and denied-do-not-spend guards of task 1.1 stay green.

It would also move the pin's post-filter transition (D9) and restate the Disclosure bullet for the post-filter path.

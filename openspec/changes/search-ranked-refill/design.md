# Design

## Context: where each limit applies today

All references are to `origin/main` d268eb8f. Candidates move through four stages, and a different limit binds each one.

| Stage | Prefilter path (visible set ≤ `prefilter_limit`) | Post-filter path |
| --- | --- | --- |
| Retrieval | SQL `LIMIT` 200 over tuple-visible ids: `candidate_limit = 200` (`index.rs:612`), bound as `scan_limit` (`query.rs:80,147,274`; `semantic.rs:25,90`). | `LIMIT scan_window` (default 500) over all matches (`index.rs:615`). |
| Authorization | Already applied in SQL; `retain_prefiltered_candidates` is a set filter (`index.rs:558`, `authz.rs:166`). | Every fetched candidate is checked, then padded to the response floor (`index.rs:562`, `authz.rs:64`). |
| Fusion | `fuse_candidates(.., 200)` (`index.rs:1009`) truncates to `MAX_RANKED_CANDIDATES = 200` (`rank.rs:10,45`). | Same. The 500-per-list survivors are cut to 200 here. |
| Rendering | `ranked_page` takes up to 200 unshown candidates (`index.rs:909`, `cursor.rs:19`), resolves all of them (`index.rs:919`), `render_page` drops those with no summary (`render.rs:33-62`), then `more = rendered.len() > limit` (`index.rs:922`). | Same. |

`has_more = more && displayed.len() < 200` (`index.rs:1032`) and `next_cursor` is `None` for an empty page (`cursor.rs:64`).

**Why an eligible rank-201 candidate is lost.** Omitted candidates are only dropped at the last stage, after the 200-position window is already fixed. In the prefilter path rank 201 is never retrieved. In the post-filter path it is retrieved and authorized, then cut by the fusion truncation. If the window holds 200 omitted candidates, `rendered` is empty, `more` is false, and the page is empty with no cursor. If it holds 190 omitted and 10 renderable ones, the page has 10 items and no cursor, so the client cannot reach rank 201. Browse differs: `browse_page` and `continue_browse` fetch further batches until the page fills, bounded by `check_budget` (`index.rs:695,788`; test `browse_refills_past_resolver_omissions`, `index.rs:2618`).

A second cost problem is visible here. Every ranked page resolves up to 200 IDs (`index.rs:909-919`), however small `limit` is. The refill below resolves `limit + 1` first, so the common page gets cheaper.

## Decisions

**D1. Walk the ranked sequence, not a bigger window.** Rendering consumes the sequence of authorized candidates in rank order, skipping the shown hashes in the cursor (free) and handing the rest to resolvers in rounds. Round 1 takes `need + 1` candidates, where `need = min(limit, 200 − shown)`. Each later round doubles, capped by what is left of the budget. A round makes one `resolve` call per object type present. Stop when rendered unshown items reach `need + 1` (one extra item proves `more`; at the cap `need` suffices), the sequence ends, or the budget is spent.

**D2. A finite ranked work bound distinct from `check_budget`.** New key `[search] ranked_render_budget`: the most unshown candidates handed to resolvers by one request.

- Default 600, range 200–1800, env `STUBE_SEARCH__RANKED_RENDER_BUDGET`, startup validation like its siblings (`config.rs:36-66`).
- 200 matches today's window, so an operator can restore today's reach with the minimum. 600 reaches three windows. 1800 keeps `200 + budget` within `MAX_SCAN_WINDOW` (2,000, `query.rs:60`).
- It is not `check_budget`: that counts authorization checks of a browse scan, and hidden rows consume it. The ranked budget counts only candidates the caller may view, so hidden objects never spend it (see Disclosure).
- Resolver work per request is at most `budget` IDs and at most `1 + ceil(log2(budget / (need + 1)))` rounds per type. The existing NotFound fallback (`index.rs:1089`, retries ids one at a time per the `ObjectResolver` contract) is also bounded by `budget` calls.

**D3. Preserving the 200-shown cap.** A page holds at most `min(limit, 200 − shown_before)` items, so shown items across pages never exceed 200 (spec: "Ranked queries reach at most 200 items"). Today the same total is kept only because the 200-position window also contains the shown items; the explicit bound also holds when new documents shift ranks. `has_more` still requires `displayed < 200`. `limit` stays at most 100 (`MAX_LIMIT`, `stube-sdk/src/search.rs:34`).

**D4. Tiered fusion keeps today's order and extends it.** The sequence needs candidates beyond position 200. Scoring deeper lists with plain RRF would change the order of the first 200 in hybrid mode whenever a list has more than 200 matches. Instead `rank::fuse` scores each candidate with ranks ≤ 200 only, as today (tier 0), then appends candidates that appear only beyond rank 200 (tier 1) ordered by RRF over their deeper ranks, then `updated_at` and `object_id`. The first 200 positions are identical to today in every case. Retrieval depth rises only where it was 200: prefilter lists use `LIMIT min(200 + budget, 2000)`; the post-filter lists already hold `scan_window` survivors and only stop truncating. The sequence is cut at `200 + budget`.

**D5. Cursor and ordering.** The sealed cursor stays `Ranked { shown: Vec<u64> }`: no new field, so existing cursors keep decoding and the spec's "encode only positions of items the caller was shown" holds. Omitted candidates are never recorded; each page re-examines the stale ones ahead of the next renderable item, within the budget. Consequences:

- No duplicate: shown hashes are excluded. No skip: a page takes the first `need` renderable unshown candidates in sequence order, so the next page resumes at the next one.
- Every cursor issued implies a non-empty next page absent index changes: the extra item proving `more` was found within the budget, and the next page reaches it with fewer unshown candidates ahead of it.
- New documents: the sequence is recomputed per page, so a newer higher-ranked document may appear on a later page and a candidate pushed beyond the sequence may drop out. This is today's behavior (`cursor::tests::no_repeats_while_documents_are_indexed`).

**D6. Exhaustion.** If the budget is spent before `need + 1` renderable candidates are found, the page returns what it has (possibly empty) and `next_cursor` is `null`, even if unexamined candidates remain. A cursor could not guarantee progress, because the same stale prefix would spend the next page's budget again. Reaching further needs a larger budget. This is a bounded residual limit like `scan_window` (`search-and-activity` `design.md:288`).

**Decisions needing approval:** (1) the key `ranked_render_budget`, default 600, range 200–1800; (2) amending "one resolver call per module per page" (`search-and-activity` `design.md:405`) to "one call per object type per round, at most `budget` IDs per request"; (3) tiered rather than plain deeper RRF (D4); (4) explicit per-page cap `min(limit, 200 − shown)` (D3). A reviewer who prefers plain RRF accepts that hybrid order within the first 200 may change when a list exceeds 200 matches.

## Disclosure analysis

The response reveals today that a short page with `next_cursor: null` means the window held no further renderable item. The new behavior reveals the same fact over a deeper window. What can an observer learn about objects the caller cannot see?

- **Prefilter path:** hidden objects are excluded in SQL and never retrieved. They cannot spend the budget or alter the page.
- **Post-filter path:** hidden candidates are retrieved and checked exactly as today (all fetched candidates, floor-padded; `search-and-activity` `design.md:285-287`) and removed before rendering. Only authorized candidates enter the sequence, so budget use depends on authorized stale objects alone. An authorized object is one the caller may already view, so counting its omission discloses nothing hidden.
- **Cursor:** unchanged format, sealed, and holds only hashes of items shown. It carries no omitted or hidden ID, count or position. Presence of a cursor means a further renderable item was observed.
- **Facets and snippets:** facet counts keep today's candidate set (the first 200 per list in prefilter, `scan_window` in post-filter), so `facets` and `facets_exact` are unchanged; no totals. Snippets are built only for rendered items, from the same query as today.
- **Timing:** hidden candidates add no resolver rounds. The floor padding of the post-filter path (`index.rs:562`) is unchanged, and rounds run after it, as the resolver work does today.

## Data, schema and portability

No schema, migration, event or SDK change. The change reads `core.search_documents` and `core.search_embeddings` as today and emits nothing. Nothing lands on disk. The index is derived data. **Rollback:** deploy the previous binary. A configuration file that sets `ranked_render_budget` must drop it first, because unknown `[search]` keys fail startup. The SDK and web contract versions are untouched; there is no WIT impact.

## Risks and trade-offs

- A request may now resolve up to `budget` (600) IDs against today's 200. That happens only when many authorized candidates are stale; ordinary pages resolve `limit + 1`. Mitigation: the key's range, doubling rounds, and one resolver call per type per round.
- Each page re-resolves stale candidates ahead of the next renderable one. Reindex and tombstone expiry remove them for good. Persisting omitted IDs in the cursor is rejected: it breaks "only items shown".
- Candidates beyond `200 + budget` stay unreachable; documented as the residual limit above.

## Archive order

The delta spec is ADDED-only. Both `search-and-activity` (group 15 still open) and this change target the capability `search`, and `openspec/specs/search` does not exist yet, so a MODIFIED delta could not archive. The existing sentence "Ranked queries reach at most 200 items" stays true: the added requirement "Ranked results show at most 200 items" states it as a cap on items shown and says examination may go deeper. The two changes archive in either order; the requirement names are distinct.

## ADDED Requirements

### Requirement: Ranked pages refill past candidates without a summary

A ranked query SHALL fill a page from the candidates the caller may view, in rank order, skipping each whose summary step returns no summary. On the prefilter path the sequence SHALL hold up to `200 + [search] ranked_render_budget` candidates; on the post-filter path it SHALL hold at most 200, as before. Denied candidates SHALL be excluded before the summary step, and omissions SHALL be judged per caller.

#### Scenario: Eligible result behind 200 omitted candidates

- **WHEN** Alice's visible set fits `prefilter_limit`, `ranked_render_budget` is at its default 600, a lexical query matches exactly 201 documents and she may view all of them, the resolver omits the best-ranked 200, and no other document matches
- **THEN** the response is 200 with exactly the 201st item and `next_cursor` `null`, and the page never exceeds `limit`

#### Scenario: Partial page after omissions

- **WHEN** Alice's visible set fits `prefilter_limit`, `ranked_render_budget` is at its default 600, a lexical query matches exactly 205 documents and she may view them, the resolver omits the best-ranked 195, and `limit` is 20
- **THEN** the response has the other 10 items in rank order and `next_cursor` `null`

#### Scenario: Every candidate omitted

- **WHEN** Alice's visible set fits `prefilter_limit`, `ranked_render_budget` is at its default 600, a lexical query matches exactly 205 documents and she may view them, and the resolver omits all of them
- **THEN** the response is 200 with no items and `next_cursor` `null`, the same shape as a query that matches nothing

#### Scenario: No repeats or skips across pages

- **WHEN** Alice's visible set fits `prefilter_limit`, `ranked_render_budget` is at its default 600, and she follows `next_cursor` with `limit=25` through a lexical query with exactly 260 matching documents she may view, of which the resolver omits every third
- **THEN** each of the 174 renderable items appears exactly once, in rank order

#### Scenario: A cursor leads to a non-empty page

- **WHEN** Alice's visible set fits `prefilter_limit`, `ranked_render_budget` is at its default 600, a lexical query matches exactly 230 documents and she may view them, the resolver omits the best-ranked 150, `limit` is 20, and the index does not change between requests
- **THEN** the first page has 20 items and a `next_cursor`, and every page reached by a `next_cursor` holds at least one item

#### Scenario: Hybrid mode

- **WHEN** Alice's visible set fits `prefilter_limit`, `ranked_render_budget` is at its default 600, her household's embeddings in the space number at most `exact_scan_max` (the exact semantic scan, not HNSW), exactly 205 documents match a hybrid query lexically and all lie within `max_distance`, she may view them, and the same 200 documents rank first in both lists and are omitted
- **THEN** the response contains the other 5 documents in fused order

#### Scenario: Omissions are per caller

- **WHEN** both visible sets fit `prefilter_limit`, `ranked_render_budget` is at its default 600, a lexical query matches exactly 230 documents, both may view them, and the summary step omits the best-ranked 150 for Alice and none for Bob
- **THEN** Bob's pages and budget are the same as when Alice does not search, and Alice's omissions do not change his reach

#### Scenario: Another summary source omits a candidate

- **WHEN** `ranked_render_budget` is at its default 600 and the summary step, whether an object resolver or a later search-only summary source, omits an authorized candidate of a lexical query on the prefilter path
- **THEN** the page continues with the next candidate and the omission spends `ranked_render_budget`

#### Scenario: Nothing omitted

- **WHEN** no candidate on the pages a client reads is omitted, for a lexical query or a hybrid or semantic query on the exact semantic scan without distance ties at the cut
- **THEN** items and order equal those before this requirement, `next_cursor` is present exactly when it was, and each page's first summary round receives at most `limit` plus one IDs in total; on the HNSW path no first-200 identity is claimed

#### Scenario: REST and MCP return the same 80 items

- **WHEN** Alice's visible set fits `prefilter_limit`, `ranked_render_budget` is at its default 600, a lexical query matches exactly 230 documents and she may view them, the resolver omits the first 150 in rank order, and each surface (`GET /api/v1/search` and the `core_search` tool, which both re-resolve through the same resolver) uses `limit` 20 and follows its own `next_cursor`
- **THEN** each surface returns four pages of 20 items, `next_cursor` is present on the first three and `null` on the fourth, and the 80 items on each surface are exactly the 80 renderable IDs in rank order, ranks 201 to 230 included; wire cursors are never compared, because each seal uses a fresh nonce

### Requirement: Ranked pages examine candidates in rounds

A ranked page SHALL hold at most `need = min(limit, 200 − shown)` items and SHALL examine no candidate when `need` is 0. Round 1 SHALL take `need` candidates, plus one lookahead only when another page is allowed (`shown + need < 200`). Each later round SHALL take twice the previous, clamped to the budget still unspent and the candidates still in the sequence. Examination SHALL stop when the page is full and any lookahead has rendered, the sequence ends, or the budget is spent.

#### Scenario: The cap leaves no lookahead

- **WHEN** 190 items have been shown and `limit` is 20
- **THEN** the page holds at most 10 items, its first round examines exactly 10 candidates with no lookahead, `next_cursor` is `null`, and at most 200 items have been shown

#### Scenario: Round sizes

- **WHEN** on the prefilter path a lexical (or exact-semantic) request over an unchanged index, with `limit` 20 and `ranked_render_budget` 600, meets 400 omitted candidates before 20 renderable ones and at least 600 candidates match in all; HNSW traversal is not covered
- **THEN** its rounds examine (hand to the summary step) 21, 42, 84, 168 and 285 candidates at most, the 21st being the lookahead, and snippets are built for the 20 items shown only

#### Scenario: Rounds are clamped to the budget

- **WHEN** on the prefilter path with a lexical query over an unchanged index `ranked_render_budget` is 200, `limit` is 20, and Alice may view 300 matching candidates, all omitted
- **THEN** the rounds examine 21, 42, 84 and 53 candidates (200 in all, never more), the response is 200 with no items, and `next_cursor` is `null`

#### Scenario: Rounds are clamped to the end of the sequence

- **WHEN** on the prefilter path with a lexical query over an unchanged index `limit` is 20 and exactly 25 candidates Alice may view match, all omitted
- **THEN** the rounds examine 21 and then 4 candidates (IDs handed to the summary step), and the response has no items and `next_cursor` `null`

### Requirement: Ranked refill work is bounded

A request SHALL examine at most `[search] ranked_render_budget` unshown candidates (default 600, range 200 to 1800). An omitted candidate SHALL spend the budget; a candidate the caller may not view SHALL NOT. When the budget is spent before the page and its wanted lookahead are complete, `next_cursor` SHALL be `null`. Snippets SHALL cover only page items.

#### Scenario: Budget spent

- **WHEN** on the prefilter path `ranked_render_budget` or more candidates Alice may view are omitted ahead of the next renderable one
- **THEN** the response is 200 with the items found so far, possibly none, and `next_cursor` is `null`

#### Scenario: Budget exhausted before the first item

- **WHEN** on the prefilter path with a lexical query `ranked_render_budget` is 200 (the minimum), exactly 201 documents match and Alice may view them, the resolver omits the best-ranked 200, and `limit` is 20
- **THEN** the 200 omissions spend the whole budget before the 201st is examined, so the response is 200 with no items and `next_cursor` `null`, the shape of a query that matches nothing; the same data with the default 600 returns the 201st item (see "Eligible result behind 200 omitted candidates")

#### Scenario: Budget exhausted with a partial page

- **WHEN** on the prefilter path with a lexical query `ranked_render_budget` is 200, exactly 300 documents match and Alice may view them, the resolver omits the best-ranked 190, and `limit` is 20
- **THEN** the first 200 candidates examined hold the other 10 renderable ones, so the response has those 10 items in rank order and `next_cursor` `null`, even though 100 candidates were never examined

#### Scenario: Budget outside its range

- **WHEN** the configuration sets `search.ranked_render_budget` to 199 or 1801
- **THEN** startup fails naming `search.ranked_render_budget` and `STUBE_SEARCH__RANKED_RENDER_BUDGET`

#### Scenario: Denied candidates do not spend the budget

- **WHEN** a lexical query runs with `ranked_render_budget` 200, 300 matches Bob may not view outrank his 5 renderable matches, his visible set fits `prefilter_limit` (the 300 are not in it), and no other document matches
- **THEN** his 5 matches are returned and no denied ID reaches a summary step

### Requirement: Ranked order keeps its first 200 positions

Where retrieval is exact (lexical lists, and the exact semantic scan up to distance ties at the cut), the first 200 positions SHALL keep the order ranked results had before this change. Post-filter fusion SHALL score every authorized survivor and cut at 200. Prefilter fusion SHALL score ranks 1 to 200 of each list only and follow them with deeper candidates. The approximate (HNSW) path SHALL yield one sequence per index state, with no first-200 guarantee.

#### Scenario: Post-filter scores every survivor

- **WHEN** on the exact semantic scan (embeddings at most `exact_scan_max`) Carol's survivor X is rank 201 in both lists and Y is rank 100 in one list, or Z is semantic rank 5 and lexical rank 300 while W is lexical rank 1 only
- **THEN** X comes before Y and Z before W, as before this requirement

#### Scenario: Post-filter order and cut are unchanged

- **WHEN** Carol is on the post-filter path with `scan_window` 500, a hybrid query matches exactly 300 documents she may view, none is omitted, and `limit` is 100
- **THEN** she receives the same 200 items in the same order as before this requirement, over two pages, and the second page's `next_cursor` is `null`

#### Scenario: Post-filter sequence is not deepened

- **WHEN** Carol is on the post-filter path with `scan_window` 500 and `ranked_render_budget` above 200, a lexical query matches exactly 201 documents she may view, and the resolver omits the best 200
- **THEN** the response has no items and `next_cursor` is `null`, as before this requirement, because the post-filter sequence holds at most 200 candidates

#### Scenario: Prefilter scores ranks 1 to 200 only

- **WHEN** on the exact semantic scan (embeddings at most `exact_scan_max`) Alice's candidate P is lexical rank 5 and semantic rank 250, and Q is lexical rank 1 only
- **THEN** Q comes before P, as before this requirement

#### Scenario: Approximate vector search

- **WHEN** a household's vectors exceed `exact_scan_max` and a hybrid query on the prefilter path pages through omissions
- **THEN** pages follow one sequence without repeats or skips, and its first 200 positions may differ from before this requirement

### Requirement: Ranked results show at most 200 items

A ranked query SHALL show at most 200 items across all pages, and a page SHALL hold at most `limit` items and at most 200 minus the items shown on earlier pages. Examining more than 200 candidates SHALL NOT raise this cap.

#### Scenario: Shown items stay capped at 200

- **WHEN** a ranked query has 300 renderable matches and a client follows `next_cursor` with `limit=100`
- **THEN** the pages hold 100 and 100 items, and the second page has `next_cursor` `null`

### Requirement: Refill exposes no omitted or denied objects

Ranked refill SHALL expose no omitted or denied ID, count or position. A ranked cursor SHALL keep its format and hold only hashes of items shown. On the prefilter path the items, page length, `next_cursor`, `facets`, `facets_exact` and counts SHALL NOT depend on objects the caller may not view, except as the requirement on approximate search below states. Facets SHALL use the same candidates as before, and no total SHALL be returned.

#### Scenario: Denied matches do not change a prefilter page

- **WHEN** Bob's visible set fits `prefilter_limit` and he runs a lexical search for a term with exactly 5 matches he may view and 300 further matches he may not
- **THEN** the response items, the presence of `next_cursor` (never its wire bytes, which differ on every seal) and the IDs his summary step receives equal those when the 300 documents do not exist

#### Scenario: Cursor holds only shown items

- **WHEN** a client receives `next_cursor` after a page that skipped omitted candidates
- **THEN** the cursor's payload lists only items shown on earlier pages, and presenting it as another user or with another query is 400 `urn:stube:problem:search:invalid-cursor`

#### Scenario: Hybrid facets stay within the first 200 per list

- **WHEN** a hybrid or semantic-only prefilter query on the exact semantic scan asks for `facets=year`, exactly 300 documents match and lie within `max_distance`, and the 250th in every list has a year no earlier document has
- **THEN** that year is not counted, except for distance ties at the cut, and `facets_exact` is `false`

#### Scenario: Lexical facets stay exact

- **WHEN** a lexical prefilter query asks for `facets=year` over the same 300 documents
- **THEN** the unique year is counted and `facets_exact` is `true`, as before this requirement

### Requirement: Approximate search may tip on inaccessible embeddings

The semantic exact-versus-HNSW choice SHALL count every embedding the household holds in the space, including those of objects the caller may not view (`semantic.rs:47`). Inaccessible embeddings may therefore change which authorized results appear, a limited indirect inference the user accepted. This SHALL NOT permit returning a denied or omitted ID, metadata, count or position, SHALL NOT relax any access check, and SHALL NOT apply to lexical or exact-scan results.

#### Scenario: Inaccessible embeddings tip a household to approximate search

- **WHEN** Bob may view 100 embedded documents in a space, his household holds `exact_scan_max` plus 1 embeddings in that space (the others are objects he may not view), and he runs a hybrid query on the prefilter path
- **THEN** the semantic list may come from the approximate scan under its shared candidate limits (`ef_search`, `max_scan_tuples` and the `LIMIT`), so which of his authorized results appear may differ from a household with at most `exact_scan_max` embeddings, and every returned item, count and facet belongs to an object he may view

#### Scenario: The exception grants no direct disclosure

- **WHEN** the same query runs
- **THEN** the response holds no denied or omitted ID, metadata, direct count or position, `next_cursor` holds only hashes of items shown, and the authorization check still filters every returned result

#### Scenario: Lexical and exact results are unaffected by inaccessible embeddings

- **WHEN** Bob runs a lexical query, or a semantic or hybrid query while his household's embeddings in the space number at most `exact_scan_max`, and 300 further matches exist that he may not view
- **THEN** the items, page length, `next_cursor` presence, `facets` and counts equal those when the 300 documents do not exist

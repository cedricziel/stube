## ADDED Requirements

### Requirement: Ranked pages refill past candidates without a summary

A ranked query (`lexical`, `semantic` or `hybrid`) SHALL fill a page from the candidates the caller may view, in rank order, skipping each candidate whose summary step returns no summary and continuing with the next. The summary step is the object resolver or a module's search-only summary source. A candidate the caller may not view SHALL be excluded before the summary step.

#### Scenario: Eligible result behind 200 omitted candidates

- **WHEN** exactly 201 documents match the query, Alice may view all of them, the resolver omits the best-ranked 200, and no other document matches
- **THEN** the response is 200 with exactly the 201st item and `next_cursor` `null`, and the page never exceeds `limit`

#### Scenario: Same result in the post-filter path

- **WHEN** Carol can view more than `prefilter_limit` objects, exactly 201 documents match and she may view them, the resolver omits the best-ranked 200, and no other document matches
- **THEN** the response contains exactly the 201st item, with the authorization checks the post-filter path spends today

#### Scenario: Partial page after omissions

- **WHEN** exactly 205 documents match and Alice may view them, the resolver omits the best-ranked 195, and `limit` is 20
- **THEN** the response has the other 10 items in rank order and `next_cursor` `null`

#### Scenario: Every candidate omitted

- **WHEN** exactly 205 documents match and Alice may view them, and the resolver omits all of them
- **THEN** the response is 200 with no items and `next_cursor` `null`, the same shape as a query that matches nothing

#### Scenario: No repeats or skips across pages

- **WHEN** Alice follows `next_cursor` with `limit=25` through exactly 260 matching documents she may view, of which the resolver omits every third
- **THEN** each of the 174 renderable items appears exactly once, in rank order

#### Scenario: A cursor leads to a non-empty page

- **WHEN** exactly 230 documents match, Alice may view them, the resolver omits the best-ranked 150, `limit` is 20, and the index does not change between requests
- **THEN** the first page has 20 items and a `next_cursor`, and every page reached by a `next_cursor` holds at least one item

#### Scenario: Search-only summary source omits a candidate

- **WHEN** a module's search-only summary source omits an authorized candidate, for example an asset the caller hid
- **THEN** the page continues with the next candidate, the omission spends `ranked_render_budget`, and another account's results are unaffected

#### Scenario: Hybrid mode

- **WHEN** the best fused candidates of a hybrid query are omitted by their resolvers
- **THEN** the page is filled from later fused candidates

#### Scenario: Nothing omitted

- **WHEN** no candidate on the pages a client reads is omitted
- **THEN** items, order and `next_cursor` equal those before this requirement, and each page's first summary round receives at most `limit` plus one IDs in total

#### Scenario: REST and MCP return the same page

- **WHEN** Alice sends the same ranked search over `GET /api/v1/search` and the `core_search` tool while the resolver omits the best-ranked 150 matches, and REST re-resolves the returned hits
- **THEN** both return the same items and the same `next_cursor`

### Requirement: Ranked order keeps its first 200 positions

Where retrieval is exact, the first 200 positions of a ranked sequence SHALL be in the order ranked results had before this change. Post-filter fusion SHALL score every authorized survivor. Prefilter fusion SHALL score ranks 1 to 200 of each list only and follow them with candidates ranked deeper. The approximate semantic (HNSW) path SHALL yield one sequence per index state and no first-200 guarantee.

#### Scenario: Post-filter scores every survivor

- **WHEN** Carol's survivor X is rank 201 in both lists and Y is rank 100 in one list, or Z is semantic rank 5 and lexical rank 300 while W is lexical rank 1 only
- **THEN** X comes before Y and Z before W, as before this requirement

#### Scenario: Prefilter scores ranks 1 to 200 only

- **WHEN** Alice's candidate P is lexical rank 5 and semantic rank 250, and Q is lexical rank 1 only
- **THEN** Q comes before P, as before this requirement

#### Scenario: Deeper candidates follow

- **WHEN** exactly 201 documents match a lexical query Alice may view and the resolver omits none
- **THEN** the 201st is reachable after the first 200

#### Scenario: Approximate vector search

- **WHEN** a household's vectors exceed `exact_scan_max` and a hybrid query pages through omissions
- **THEN** pages follow one sequence without repeats or skips, and its first 200 positions may differ from before this requirement

### Requirement: Ranked refill work is bounded

A request SHALL examine at most `[search] ranked_render_budget` unshown candidates (default 600, range 200 to 1800), in rounds that start at `limit` plus one and double, and SHALL stop when the page holds `limit` items and one more renders, the sequence ends, or the budget is spent. An omitted candidate SHALL spend the budget; a candidate the caller may not view SHALL NOT. When the budget is spent first, `next_cursor` SHALL be `null`. Snippets SHALL cover only page items.

#### Scenario: Budget spent

- **WHEN** `ranked_render_budget` or more candidates Alice may view are omitted ahead of the next renderable one
- **THEN** the response is 200 with the items found so far, possibly none, and `next_cursor` is `null`

#### Scenario: Budget outside its range

- **WHEN** the configuration sets `search.ranked_render_budget` to 199 or 1801
- **THEN** startup fails naming `search.ranked_render_budget` and `STUBE_SEARCH__RANKED_RENDER_BUDGET`

#### Scenario: Denied candidates do not spend the budget

- **WHEN** `ranked_render_budget` is 200, 300 matches Bob may not view outrank his 5 renderable matches, and no other document matches
- **THEN** his 5 matches are returned and no denied ID reaches a summary step, in the prefilter and the post-filter path

#### Scenario: Short and default scan windows

- **WHEN** Carol is on the post-filter path and exactly 100 denied matches outrank her only eligible match
- **THEN** the match is missing with `scan_window` 100, as before this requirement, and returned with `scan_window` 500

#### Scenario: Snippets follow rendering

- **WHEN** 400 omitted candidates precede 20 renderable ones and `limit` is 20
- **THEN** snippets are built for those 20 items only

### Requirement: Ranked results show at most 200 items

A ranked query SHALL show at most 200 items across all pages, and a page SHALL hold at most `limit` items and at most 200 minus the items shown on earlier pages. Examining more than 200 candidates SHALL NOT raise this cap.

#### Scenario: Shown items stay capped at 200

- **WHEN** a ranked query has 300 renderable matches and a client follows `next_cursor` with `limit=100`
- **THEN** the pages hold 100 and 100 items, and the second page has `next_cursor` `null`

### Requirement: Refill adds no disclosure about omitted or denied objects

Refill SHALL add no dependence of items, page length, `next_cursor`, `facets`, `facets_exact` or counts on objects the caller may not view, and SHALL expose no omitted or denied ID, count or position. A ranked cursor SHALL keep its format and hold only hashes of items shown. Where retrieval is exact, facets SHALL be computed over the same candidates as before; no total SHALL be returned.

#### Scenario: Denied matches do not change the page

- **WHEN** Bob searches a term with exactly 5 matches he may view and 300 further matches he may not, fewer than `scan_window` in total
- **THEN** the response, its `next_cursor` and the IDs his summary step receives equal those when the 300 documents do not exist

#### Scenario: Cursor holds only shown items

- **WHEN** a client receives `next_cursor` after a page that skipped omitted candidates
- **THEN** the cursor's payload lists only items shown on earlier pages, and presenting it as another user or with another query is 400 `urn:stube:problem:search:invalid-cursor`

#### Scenario: Facets unchanged by deeper retrieval

- **WHEN** a hybrid or semantic-only prefilter query on the exact semantic scan asks for `facets=year` and exactly 300 documents match, and the 250th has a year no earlier document has
- **THEN** that year is not counted, and `facets` and `facets_exact` equal those before this requirement

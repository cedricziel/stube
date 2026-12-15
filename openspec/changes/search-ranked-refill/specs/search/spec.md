## ADDED Requirements

### Requirement: Ranked pages refill past candidates their resolver omits

A ranked query (`lexical`, `semantic` or `hybrid`) SHALL fill a page from the candidates the caller may view, in rank order, skipping each candidate whose object resolver returns no summary. The first 200 positions of that order SHALL be those ranked results had before this requirement, and later positions follow in rank order.

#### Scenario: Eligible result behind 200 omitted candidates

- **WHEN** Alice can view a small set of objects, her 200 best-ranked matches are indexed objects whose resolver returns no summary, and the 201st match is renderable
- **THEN** the response is 200 with exactly that item, at most `limit` items and `next_cursor` `null`

#### Scenario: Same result in the post-filter path

- **WHEN** Carol can view more than `prefilter_limit` objects, her 200 best-ranked visible matches are omitted by their resolver, and the 201st is renderable
- **THEN** the response contains that item, and the authorization checks spent on her candidates are those the post-filter path spends today

#### Scenario: Partial page after omissions

- **WHEN** 195 of Alice's best-ranked matches are omitted and the next 10 are renderable, with `limit=20`
- **THEN** the response has those 10 items in rank order and `next_cursor` `null`

#### Scenario: Every candidate omitted

- **WHEN** every match Alice may view is omitted by its resolver
- **THEN** the response is 200 with no items and `next_cursor` `null`, the same shape as a query that matches nothing

#### Scenario: No repeats or skips across pages with omissions

- **WHEN** Alice follows `next_cursor` through 260 matches of which every third is omitted, with `limit=25`
- **THEN** each renderable item appears exactly once, in rank order, until the 200-item cap or the end of the matches

#### Scenario: Hybrid mode

- **WHEN** a hybrid query's best fused candidates are omitted by their resolvers
- **THEN** the page is filled from later fused candidates, and the order of the first 200 positions equals the order without this requirement

#### Scenario: Nothing omitted

- **WHEN** no candidate on the pages a client reads is omitted
- **THEN** items, order and `next_cursor` equal those of a service without this requirement, and each page's resolver call receives `limit` plus one IDs

#### Scenario: REST and MCP return the same page

- **WHEN** Alice sends the same ranked search over `GET /api/v1/search` and the `core_search` tool while some of her best-ranked matches are omitted
- **THEN** both return the same items and `next_cursor` handling, because both call the same service

### Requirement: Ranked refill work is bounded

A request SHALL hand at most `[search] ranked_render_budget` unshown candidates to resolvers, defaulting to 600 and accepting 200 to 1800. It SHALL stop when the page holds `limit` items and one more renderable item proves that more exist, when the sequence ends, or when the budget is spent. A candidate the caller may not view SHALL NOT count against the budget. When the budget is spent first, the page SHALL hold the items found and `next_cursor` SHALL be `null`.

#### Scenario: Budget spent

- **WHEN** more than `ranked_render_budget` candidates Alice may view are omitted ahead of the next renderable one
- **THEN** the response is 200 with the items found so far, possibly none, and `next_cursor` is `null`

#### Scenario: Budget outside its range

- **WHEN** the configuration sets `search.ranked_render_budget` to 199 or 1801
- **THEN** startup fails naming `search.ranked_render_budget` and `STUBE_SEARCH__RANKED_RENDER_BUDGET`

#### Scenario: Hidden candidates do not spend the budget

- **WHEN** Bob may not view 300 matches that outrank his renderable ones and `ranked_render_budget` is 200
- **THEN** his renderable matches are returned and no hidden ID reaches a resolver

### Requirement: Ranked results show at most 200 items

A ranked query SHALL show at most 200 items across all pages, and a page SHALL hold at most `limit` items and at most 200 minus the items shown on earlier pages. Examining more than 200 candidates SHALL NOT raise this cap.

#### Scenario: Shown items stay capped at 200

- **WHEN** a ranked query has 300 renderable visible matches and a client follows `next_cursor` with `limit=100`
- **THEN** the pages hold 100 and 100 items, and the second page has `next_cursor` `null`

### Requirement: Refill reveals nothing about omitted or hidden objects

The items, page length, presence of `next_cursor`, `facets`, `facets_exact` and counts of a ranked response SHALL depend only on objects the caller may view. A ranked cursor SHALL keep its format and hold only hashes of items shown: no omitted or hidden identifier, no count and no examination position. Facets SHALL be computed over the same candidates as before this requirement, and no total SHALL be returned.

#### Scenario: Hidden matches do not change the page

- **WHEN** Bob searches a term with 5 matches he may view and 300 further matches he may not
- **THEN** the response, its `next_cursor` and the IDs his resolvers receive are the same as when those 300 documents do not exist

#### Scenario: Cursor holds only shown items

- **WHEN** a client receives `next_cursor` after a page that skipped omitted candidates
- **THEN** the cursor's payload lists only items shown on earlier pages, and presenting it as another user or with another query is 400 `urn:stube:problem:search:invalid-cursor`

#### Scenario: Facets unchanged

- **WHEN** a ranked query asks for `facets=year` and candidates beyond rank 200 exist
- **THEN** the facet counts and `facets_exact` equal those computed without this requirement

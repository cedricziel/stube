# Spec Delta: search-browse-tail

## Purpose

A query-less browse must not offer a Next that opens an empty page because only omitted documents follow, and must keep every result a cursor reaches today. A document is omitted when its summary step returns nothing (hidden, stale) or the caller's authorization withholds or denies it. A *row* is a candidate a request examines, counted 1-based from the request's first row, and `K` is `check_budget`. These rules describe the core `SearchPage` returned by the search service; the REST route's second summary pass can still drop items afterwards (design.md, Residuals). A browse ends in one of three outcomes: **witness** (a renderable document beyond the page was found), **end** (the scan provably ended with none) or **budget** (the check budget ended the scan before either was known). design.md holds the bounds and tasks.md the tests.

## ADDED Requirements

### Requirement: A browse cursor is issued after a witness and withheld at a proven end

A search request without `query` SHALL return a non-null `next_cursor` when, in the same request, a document after the last returned item passed the source's permission check and produced a summary. It SHALL return `null` when the scan reached its end without one. Omitted or denied documents SHALL NOT by themselves cause a cursor. The cursor format, page content and order SHALL NOT change.

#### Scenario: Omitted tail after a full page

- **WHEN** Alice requests `limit=2` with no `query`, two documents render and every older document is hidden, stale or withheld for her, within the check budget
- **THEN** the response has two items and `next_cursor` is `null`, the same as when no older document exists

#### Scenario: Denied tail after a full page

- **WHEN** Bob's authorization denies every document older than the two he is shown, within the check budget
- **THEN** Bob gets two items and `next_cursor` `null`, the same response as when no older document exists

#### Scenario: A real next item still yields a cursor

- **WHEN** Alice requests `limit=2`, two documents render and an older one renders
- **THEN** `next_cursor` is a string, and following it returns the older document first and then `next_cursor` `null`

#### Scenario: Omitted run spans several scan batches

- **WHEN** more omitted documents than one scan batch lie between the page and the next renderable document, within the check budget
- **THEN** `next_cursor` is a string and following it opens to that document

#### Scenario: Scan ends exactly on a batch boundary

- **WHEN** the visible documents fill the page and the scan window exactly and nothing follows
- **THEN** `next_cursor` is `null`

#### Scenario: Another account that may see the tail still gets a cursor

- **WHEN** a document is omitted for Alice but renders for Bob, and Bob's page ends just before it
- **THEN** Alice's response has `next_cursor` `null` and Bob's has a string that opens to the document

#### Scenario: No repeats or silent skips across pages

- **WHEN** a client follows `next_cursor` while documents are indexed, updated, hidden or deleted between requests
- **THEN** no returned document appears twice and every document unchanged during the traversal is returned once; a document hidden between two requests may end the traversal with an empty page and `next_cursor` `null`, never an error

#### Scenario: Cursor of another user is still rejected

- **WHEN** Bob sends a browse cursor issued to Alice
- **THEN** the response is 400 with problem type `urn:stube:problem:search:invalid-cursor`

### Requirement: An exhausted check budget keeps the cursor so later results stay reachable

When the post-filter budget `K`, or the pre-filter lookahead bound of `K` rows, ends a browse scan before a renderable document or the end of the scan is known and the page is not empty, `next_cursor` SHALL be non-null and the next request SHALL continue after the last returned item with a fresh bound. This is the one case where a cursor may lead to an empty or partial page; it SHALL NOT skip a result the next request's bound reaches. An empty page SHALL have `next_cursor` `null`.

#### Scenario: A result beyond the budget is reached by the next request

- **WHEN** a post-filter caller requests `limit=3` with `K` 2000, renderable documents lie at rows 1 (A), 1501 (B) and 2101 (C), and every other row is omitted or denied
- **THEN** the first response shows A and B with a non-null `next_cursor`, and following it returns C and then `null`

#### Scenario: Post-filter witness on either side of the budget

- **WHEN** the only renderable document beyond a full page of two lies at row 2000, or at row 2001, with `K` 2000
- **THEN** both responses have a non-null `next_cursor` and following it returns that document

#### Scenario: Post-filter, exactly one budget of rows

- **WHEN** the scan holds exactly 2000 rows, the page's two items among them and nothing renderable beyond, then the same with 1999 rows
- **THEN** the 2000-row response has a non-null `next_cursor` and following it returns an empty page with `null`; the 1999-row response has `null`

#### Scenario: Post-filter, beyond a second budget

- **WHEN** the next renderable document lies at distance 2000 from the last returned item, then at distance 2001
- **THEN** following the cursor returns that document in the first case and an empty page with `next_cursor` `null` in the second

#### Scenario: Pre-filter lookahead on either side of its bound

- **WHEN** a pre-filter caller's page is full, `scan_window` is smaller than `K`, and the only renderable document beyond it lies at lookahead row `K`, then at row `K + 1`
- **THEN** both responses have a non-null `next_cursor` and following it returns that document, since the next request's page fill is unbounded over the visible list

#### Scenario: A full answer to a short request is not the end

- **WHEN** a lookahead fetch asks for `n` rows (the remainder of the bound, smaller than `scan_window`) and the list holds a witness at the row after them, then holds exactly `n - 1` rows and ends
- **THEN** the first response has a non-null `next_cursor` that opens to the witness; the second has `null`

#### Scenario: Bound that is not a multiple of the window

- **WHEN** `K` is 2000 and `scan_window` 300, and the only renderable document beyond a full page lies at lookahead row 1999, 2000 or 2001
- **THEN** each response has a non-null `next_cursor` and following it returns that document

#### Scenario: Pre-filter, exactly one bound of rows

- **WHEN** exactly `K` non-renderable rows follow a full page and then the visible list ends, then `K - 1` rows
- **THEN** the first response has a non-null `next_cursor` and following it returns an empty page with `null`; the second has `null`

### Requirement: REST and MCP browse agree

`GET /api/v1/search` and the MCP tool `core_search` SHALL return the same items and the same `next_cursor` presence for the same principal and browse query, through one service and one authorization check.

#### Scenario: REST and MCP agree

- **WHEN** the same principal runs the same browse through both, with an omitted tail, a denied tail, a renderable next item and an exhausted budget in turn
- **THEN** both return the same item ids and the same `next_cursor` presence, and the denied principal gets no item and `null` over both

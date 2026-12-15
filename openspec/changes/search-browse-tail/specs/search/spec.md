# Spec Delta: search-browse-tail

## Purpose

A query-less browse must not offer a Next that opens an empty page because only omitted documents follow, and must keep every result a cursor reaches today. The one exception is an exhausted bound (outcome **budget** below), where the cursor is kept and Next may open empty or partial. A document is omitted when its summary step returns nothing (hidden, stale) or the caller's authorization withholds or denies it. A *row* is a candidate a request examines, counted 1-based from the request's first row, and `K` is `check_budget`. Rows are examined in whole batches. The pre-filter lookahead counts its own rows: its row 1 is the first row after the batch that filled the page; the rows of that batch after the last returned item (`r` of them) were already examined and omitted when the page filled, and do not count toward `K`. These rules describe the core `SearchPage` returned by the search service; the REST route's second summary pass can still drop items afterwards (design.md, Residuals). A browse ends in one of three outcomes: **witness** (a renderable document beyond the page was found), **end** (the scan provably ended with none) or **budget** (the bound ended the scan before either was known). design.md holds the bounds and tasks.md the tests and their fixtures.

## ADDED Requirements

### Requirement: A browse cursor is issued after a witness and withheld at a proven end

A search request without `query` SHALL return a non-null `next_cursor` when, in the same request, a document after the last returned item passed the source's permission check and produced a summary. It SHALL return `null` when the scan reached its end without one. Omitted or denied documents SHALL NOT by themselves cause a cursor, except at an exhausted bound (next requirement). The cursor format, page content and order SHALL NOT change.

#### Scenario: Omitted tail after a full page

- **WHEN** a pre-filter caller (`scan_window` 5) requests `limit=2` with no `query`, two documents render and the three older visible documents are withheld or stale for her, with nothing older
- **THEN** the response has two items and `next_cursor` is `null`, the same as when no older document exists

#### Scenario: Denied tail after a full authorized batch

- **WHEN** a post-filter caller (`limit` 2, so batches of 8; `K` 2000) is authorized for eight documents, two of which render and six of which the resolver omits, and is denied the ten older ones
- **THEN** the response has two items and `next_cursor` `null`, the same as when no older document exists; the response is also `null` when the two items are followed only by denied rows (that case is green on `main` already)

#### Scenario: A real next item still yields a cursor

- **WHEN** a pre-filter caller (`scan_window` 5) requests `limit=2` and five documents render
- **THEN** the pages are two items with a string `next_cursor`, two items with a string, then one item with `null`

#### Scenario: Omitted run spans several scan batches

- **WHEN** a post-filter caller (`limit` 1, so batches of 4; `K` 2000) has a rendering document, fifteen omitted ones, a rendering one and five more omitted ones
- **THEN** the first response has the first document and a string `next_cursor`, and following it returns the second rendering document and then `null`

#### Scenario: Scan ends exactly on a window boundary

- **WHEN** a pre-filter caller (`scan_window` 5) requests `limit=5`, five documents render and nothing is older
- **THEN** `next_cursor` is `null`

#### Scenario: Another account that may see the tail still gets a cursor

- **WHEN** a document is omitted for Alice but renders for Bob, and Bob's page ends just before it
- **THEN** Alice's response has `next_cursor` `null` and Bob's has a string that opens to the document

#### Scenario: No repeats or silent skips across pages

- **WHEN** a client follows `next_cursor` while documents are indexed, updated, hidden or deleted between requests
- **THEN** no returned document appears twice and every document unchanged during the traversal and within reach of the bounds (design D1) is returned once; a document hidden between two requests may end the traversal with an empty page and `next_cursor` `null`, never an error

#### Scenario: Cursor of another user is still rejected

- **WHEN** Bob sends a browse cursor issued to Alice
- **THEN** the response is 400 with problem type `urn:stube:problem:search:invalid-cursor`

### Requirement: An exhausted check budget keeps the cursor so later results stay reachable

When the post-filter budget `K`, or the pre-filter lookahead bound of `K` rows, ends a browse scan before a renderable document or the end of the scan is known and the page is not empty, `next_cursor` SHALL be non-null and the next request SHALL continue after the last returned item with a fresh bound. This is the one case where a cursor may lead to an empty or partial page; it SHALL NOT skip a result the next request's bound reaches. An empty page SHALL have `next_cursor` `null`.

#### Scenario: A result beyond the budget is reached by the next request

- **WHEN** a post-filter caller requests `limit=3` with `K` 2000, renderable documents lie at rows 1 (A), 1501 (B) and 2101 (C), every other row is omitted or denied, and nothing follows row 2101
- **THEN** the first response shows A and B with a non-null `next_cursor`, and following it returns C and then `null`

#### Scenario: Post-filter, a witness at row K or K plus 1

- **WHEN** a post-filter caller requests `limit=2` with `K` 100, rows 1 and 2 render, every other row is denied, and the only other rendering document lies at row 100, then at row 101, with nothing after it
- **THEN** both responses have a non-null `next_cursor` (at row 100 the document is found in the first scan and is a witness; at row 101 the budget is spent first) and following it returns that document and then nothing

#### Scenario: Post-filter, exactly one budget of rows

- **WHEN** the same caller's scan holds exactly 100 rows, the two items among them and the rest denied, then the same with 99 rows
- **THEN** the 100-row response has a non-null `next_cursor` and following it returns an empty page with `null`; the 99-row response has `null`

#### Scenario: Post-filter, a witness at distance K or K plus 1 from the last returned item

- **WHEN** the same caller's only further rendering document lies at row 102, then at row 103 (distance 100 and 101 from the last returned row 2), with nothing after it
- **THEN** following the first cursor returns the document with a non-null `next_cursor`, because that request spends its budget exactly on it, and following that returns an empty page with `null`; following the second cursor returns an empty page with `null`

#### Scenario: Post-filter, K that is not a multiple of the batch

- **WHEN** `limit` is 2 (batches of 8) and `K` is 10, so the fetches are 8 and 2, rows 1 and 2 render and every other row is authorized but omitted by the resolver (so the first fetch holds 8 candidates and the lookahead asks for the last 2): exactly 10 rows, then 9 rows
- **THEN** the 10-row response has a non-null `next_cursor` and following it returns an empty page with `null`; the 9-row response has `null`

#### Scenario: Pre-filter, a witness at lookahead row K or K plus 1

- **WHEN** a pre-filter caller (`scan_window` 30, `K` 100) requests `limit=2`, the filling batch is 30 rows (two render, 28 omitted), and the only rendering document after it lies at lookahead row 100, then at row 101, followed by 60 omitted rows
- **THEN** both responses have a non-null `next_cursor`; in the first the lookahead found the document after examining 100 rows, in the second it examined 100 rows and did not reach it; following either returns that document and then `null`

#### Scenario: Pre-filter, whole batches are examined

- **WHEN** the same caller's only rendering document after the filling batch lies at lookahead row 73, then at row 90, followed by 60 omitted rows
- **THEN** both responses have a non-null `next_cursor` and in both the lookahead examined 90 rows (three whole batches of 30) and found the document, so a request that counted `r` toward `K` (a bound of 72 rows) would have stopped before row 73

#### Scenario: Pre-filter, the end comes before the bound

- **WHEN** the same caller's filling batch is followed by exactly `K - r` = 72 omitted rows and the list ends, then by 99 omitted rows and the list ends
- **THEN** both responses have `next_cursor` `null`: the last fetch asked for more rows than it got (12 of 30, then 9 of 10); a lookahead that counted `r` toward `K` would have kept a cursor in the 72-row case

#### Scenario: Pre-filter, exactly K rows and no witness

- **WHEN** the same filling batch is followed by exactly 100 omitted rows and the list ends
- **THEN** the response has a non-null `next_cursor` (the last fetch asked for 10 and got 10, which is not an end) and following it returns an empty page with `null`

#### Scenario: Pre-filter, K that is not a multiple of the window

- **WHEN** the same caller (`scan_window` 30, `K` 100, `limit` 2, filling batch of 30 rows) has a lookahead whose fetches are 30, 30, 30 and then a last one that asks for exactly 10, and the only rendering document after the filling batch lies at lookahead row 99, 100 or 101, followed by 60 omitted rows
- **THEN** each response has a non-null `next_cursor`; for rows 99 and 100 the last fetch (10 of 10 asked, which is not an end) finds the document, for row 101 it does not reach it; following each returns the document

### Requirement: REST and MCP browse agree

`GET /api/v1/search` and the MCP tool `core_search` SHALL return the same items and the same `next_cursor` presence for the same principal and browse query, through one service and one authorization check.

#### Scenario: REST and MCP agree

- **WHEN** the same principal runs the same browse through both, with an omitted tail, a denied tail, a renderable next item and an exhausted budget in turn
- **THEN** both return the same item ids and the same `next_cursor` presence, and the denied principal gets no item and `null` over both

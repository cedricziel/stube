# Spec Delta: search-browse-tail

## Purpose

A query-less browse must not offer a Next that opens an empty page because only omitted documents follow, and must keep every result a cursor reaches today. A document is omitted when its summary step returns nothing (hidden, stale) or the caller's authorization withholds or denies it. A browse ends in one of three outcomes: **witness** (a renderable document beyond the page was found), **end** (the scan provably ended with none) or **budget** (the check budget ended the scan before either was known). design.md holds the bounds and tasks.md the tests.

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

When the post-filter `[search] check_budget`, or the pre-filter lookahead bound of the same size, ends a browse scan before a renderable document or the end of the scan is known, and the page is not empty, `next_cursor` SHALL be non-null, and the next request SHALL continue after the last returned item with a fresh budget. That next page MAY be empty or partial. An empty page SHALL have `next_cursor` `null`.

#### Scenario: A result beyond the budget is reached by the next request

- **WHEN** a post-filter caller requests `limit=3` with `check_budget` 2000, renderable documents lie at scan positions 0 (A), 1500 (B) and 2100 (C), and every other row is omitted or denied
- **THEN** the first response shows A and B with a non-null `next_cursor`, and following it returns C and then `null`

#### Scenario: Witness on either side of the budget

- **WHEN** the only renderable document beyond a full page of two lies at row 2000, or at row 2001, counting from the request's first row, with a 2000-check budget
- **THEN** both responses have a non-null `next_cursor` and following it returns that document

#### Scenario: Exactly one budget of non-renderable rows

- **WHEN** the scan holds exactly 2000 rows from the request's first row, the page's two items among them and nothing renderable beyond, then the same with 1999 rows
- **THEN** the 2000-row response has a non-null `next_cursor` and following it returns an empty page with `null`; the 1999-row response has `null`

#### Scenario: Beyond a second budget

- **WHEN** the next renderable document lies 2000 rows after the last returned item, then 2001 rows after it
- **THEN** following the cursor returns that document in the first case and an empty page with `next_cursor` `null` in the second

### Requirement: REST and MCP browse agree

`GET /api/v1/search` and the MCP tool `core_search` SHALL return the same items and the same `next_cursor` presence for the same principal and browse query, through one service and one authorization check.

#### Scenario: REST and MCP agree

- **WHEN** the same principal runs the same browse through both, with an omitted tail, a denied tail, a renderable next item and an exhausted budget in turn
- **THEN** both return the same item ids and the same `next_cursor` presence, and the denied principal gets no item and `null` over both

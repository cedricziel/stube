# Spec Delta: search-browse-tail

## Purpose

A query-less browse must not offer a Next that opens an empty page because only omitted documents follow. A document is omitted when its summary step returns nothing (hidden, stale) or the caller's authorization withholds or denies it. The rules are stated once here; design.md holds the bounds and tasks.md the tests.

## ADDED Requirements

### Requirement: A browse cursor is issued only when a renderable document follows

A search request without `query` SHALL return a non-null `next_cursor` only if, in the same request, at least one document after the last returned item passed the source's permission check and produced a summary. Omitted or denied documents SHALL NOT cause a cursor, wherever they sit relative to a scan-batch boundary. The cursor format, the page content and the order SHALL NOT change.

#### Scenario: Omitted tail after a full page

- **WHEN** Alice requests `limit=2` with no `query`, exactly two documents render and every older document is hidden, stale or withheld for her
- **THEN** the response has two items and `next_cursor` is `null`, the same as for a household where no older document exists

#### Scenario: Denied tail after a full page

- **WHEN** Bob's authorization denies every document older than the two he is shown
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
- **THEN** no returned document appears twice, and every document that did not change during the traversal is returned once; a document hidden between the two requests may end the traversal with an empty page and `next_cursor` `null`, never an error

#### Scenario: Cursor of another user is still rejected

- **WHEN** Bob sends a browse cursor issued to Alice
- **THEN** the response is 400 with problem type `urn:stube:problem:search:invalid-cursor`

### Requirement: An exhausted check budget gives no browse cursor

When the post-filter `[search] check_budget` ends a browse scan before a renderable document after the last returned item is found, `next_cursor` SHALL be `null`. The response SHALL NOT differ from the response for a request with no tail.

#### Scenario: Budget ends before a renderable document is found

- **WHEN** a post-filter caller's remaining `check_budget` is spent on omitted or denied rows before a renderable one is found, and a renderable one lies beyond
- **THEN** `next_cursor` is `null`, the response is otherwise unchanged, and it does not differ from the response for no tail

### Requirement: REST and MCP browse agree

`GET /api/v1/search` and the MCP tool `core_search` SHALL return the same items and the same `next_cursor` presence for the same principal and browse query, through one service and one authorization check.

#### Scenario: REST and MCP agree

- **WHEN** the same principal runs the same browse through `GET /api/v1/search` and `core_search`, with an omitted tail, a denied tail and a renderable next item in turn
- **THEN** both return the same item ids and the same `next_cursor` presence

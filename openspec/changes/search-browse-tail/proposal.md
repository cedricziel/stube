# Proposal

## Why

A query-less browse (`GET /api/v1/search` with no `query`, and the MCP tool `core_search`) can answer a full page with a `next_cursor` although nothing renderable follows. Following Next then opens an empty page, which tells the caller that documents it cannot see (hidden, stale, withheld or denied) lie beyond the page. It also happens when nothing is hidden: a scan that ends exactly on a batch boundary does the same. The design of `photos-online-search` records this as open decision C2 and gates that change's group 2 on it.

Verified on `fce9f9c5`. `browse_page` (`stube-search/src/index.rs:928-950`) stops once the page is full and returns `continuation.more` (`:943`). That flag means only "the last scan batch was full" (`:680`, `:782`, `:808`, `:733-734`) or "the check budget ran out" (`:707`, `:791`), not "a renderable document follows". `render_results` seals a cursor whenever `more` holds and the page is not empty (`:1031-1035`; `cursor.rs:55-84`). The cursor encodes only the last shown item, so the next request restarts from that key.

`search-and-activity` D5 (`design.md:303`) already says ids the resolver drops are skipped and the page is refilled. This change **proposes** the narrowest fix for browse and writes no code; implementation is a later, separately approved group.

## What Changes

The proposed rule prefers reachability: no cursor that today leads to a result may be removed. A browse page distinguishes three outcomes after the page is full or the scan stops:

- **(i) Witness.** One renderable document beyond the last returned item was found: cursor.
- **(ii) End.** The scan provably reached its end with no witness: `next_cursor` is `null`, the same response as for no tail.
- **(iii) Budget.** The post-filter `check_budget`, or the pre-filter lookahead bound, ran out before the answer was known: the cursor is kept, as today, and the next request continues with a fresh bound. This is the one explicit exception: a cursor here may lead to an empty or partial page. It is not a skip, since following it reaches the next item the next request's bound reaches. A named, bounded residual, not a fix.

The post-filter bound is the existing `check_budget`, counted from the request's first row; the pre-filter lookahead gets its own bound of the same size, counted from the first row after the batch that filled the page. Guarantees are scoped to the core `SearchPage` that `stube-search` returns. Rows are counted 1-based. The cursor format, page content, order and the REST and MCP shapes do not change. Ranked queries, feeds, facets, snippets and `limit` are untouched.

## Capabilities

### New Capabilities

- None. The delta in `specs/search` adds requirements to the existing search capability.

### Modified Capabilities

- `search` (`search-and-activity`): browse cursor semantics (D5 "Browse", D6 "When post-filter exhausts its budget").

## Impact

- **Core, not a module.** The change is in `stube-search`, a core crate; it serves every module that contributes a `SearchSource` and every caller of the shared browse API. `photos-online-search` is the first change to name the need. No SDK, `Module` or `ModuleCtx` surface changes.
- **Interfaces.** REST: no new or changed route, parameter or response member; `next_cursor` is `null` in case (ii) where it was a string. MCP: `core_search` calls the same `search::execute` (`stube/src/core_module.rs:127`). No OpenAPI change, so no `make api-client`. No new problem type; `urn:stube:problem:search:invalid-cursor` (400) is unchanged.
- **Standard.** JMAP-style cursors as in `search-and-activity` D6 (R30), unchanged.
- **Data and migrations.** None.

## Non-goals

- Ranked search (`search-ranked-refill`) and its 200-candidate window.
- Files, and the text of `photos-online-search` and `search-ranked-refill`: this change names what they would need (design, "Landing order and compatibility") and edits neither.
- A total, a "has hidden items" flag, a new `[search]` key or a new cursor field.
- Constant response time (design D3).
- The REST route's second summary pass (design, "Residuals").

## Open decisions (all unapproved)

`design.md` "Decisions needing approval" lists them: the rule and its case (iii) residual, the pre-filter bound, response padding, and (O5) whether the landed fix lets `photos-online-search` group 2 rely on it. O5 is the user's decision alone, taken after both per-path disclosure rows are presented, and it gates no work in this change. Accepting the case (iii) residual covers only what remains after the fix lands; before production group 1 is on `main`, an acceptance that `photos-online-search` relies on must explicitly cover the wider behavior on `main` too (design O5). Merging this text approves none of them.

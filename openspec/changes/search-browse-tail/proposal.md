# Proposal

## Why

A query-less browse (`GET /api/v1/search` with no `query`, and the MCP tool `core_search`) can answer a full page with a `next_cursor` although nothing renderable follows. Following Next then opens an empty page. That page tells the caller that documents the caller cannot see (hidden, stale, withheld or denied) lie beyond the page, and it happens even when nothing is hidden: a scan that ends exactly on a batch boundary does the same. The design of PR #815 (`photos-online-search`) records it as open decision C2 and gates that change's group 2 on it.

Verified on `fce9f9c5`. `browse_page` (`stube-search/src/index.rs:928-950`) stops once the page is full and returns `continuation.more` (`:943`), which means only "the last scan batch was full" (`:680`, `:782`, `:808`, `:733-734`) or "the check budget ran out" (`:707`, `:791`). It does not mean "a renderable document follows". `render_results` then seals a cursor whenever `more` holds and the page is not empty (`:1031-1035`; `cursor.rs:55-84`). The cursor encodes only the last shown item, so the next request restarts from that key, scans the same rows and finds nothing.

`search-and-activity` already promises the opposite. D5 (`design.md:303`) says ids the resolver drops are skipped and the page is refilled, and the search spec says hidden matches leave no trace in cursors. This change **proposes** the narrowest fix for browse; it writes no code. Implementation is a later, separately approved group.

## What Changes

- A browse page reports `next_cursor` only after it has observed one renderable document beyond the last returned item (a witness): it looks ahead past omitted and denied rows, batch by batch, until it finds one or the scan ends. The witness is discarded; the cursor still holds only the last shown item's key.
- When the scan ends without a witness, or the post-filter `check_budget` is spent first, `next_cursor` is `null`. The budget cannot finish a lookahead, so the answer is the same as for no tail. The cursor format, the page content and the order do not change.
- Post-filter lookahead spends the request's remaining `check_budget` and adds no key. Pre-filter lookahead walks the visible set (at most `prefilter_limit` ids) and stops at the witness or the end.
- Ranked queries, activity feeds, facets, snippets and the `limit` cap are untouched.

## Capabilities

### New Capabilities

- None. The delta in `specs/search` adds one requirement to the existing search capability.

### Modified Capabilities

- `search` (`search-and-activity`): browse cursor semantics (D5 "Browse", D6 "When post-filter exhausts its budget").

## Impact

- **Core, not a module.** The change is in `stube-search`, a core crate, and serves every module that contributes a `SearchSource`, and every caller of the shared browse API; Photos (#815) is the first change to name the need. It adds no SDK, `Module` or `ModuleCtx` surface.
- **Interfaces.** REST: no new or changed route, parameter or response member; `next_cursor` is `null` in cases where it was a string. MCP: `core_search` calls the same `search::execute` (`stube/src/core_module.rs:127`), so it changes identically. No OpenAPI change, so no `make api-client`. No new problem type; `urn:stube:problem:search:invalid-cursor` (400) is unchanged.
- **Standard.** JMAP-style cursors as in `search-and-activity` D6 (R30); sealed cursors, RFC 9457 problems and OIDC are untouched.
- **Data and migrations.** None. No schema, event, job or on-disk change.

## Non-goals

- No change to ranked search (#817, `search-ranked-refill`) or its 200-candidate window.
- No change to Files, to the Photos proposal (#815) or to its pin test text; this change only says how they interact (design, "Landing order").
- No total, no "has hidden items" flag and no new `[search]` key. No new cursor field.
- No claim that response time is constant (design, "Timing").
- The REST route's second summary pass (`stube/src/search.rs:269-304`) drops hits whose `objects::resolve` has no summary after core built the page; that layer is a separate question, owned by #815 group 1, and is left alone here.

## Open decisions (all unapproved)

See `design.md` "Decisions needing approval": the witness rule, the post-filter lookahead bound, the pre-filter bound, timing padding, and whether this fix, rather than a recorded residual-risk acceptance, unblocks #815 group 2. Merging this text approves none of them.

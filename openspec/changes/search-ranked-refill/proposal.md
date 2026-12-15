# Proposal

## Why

A signed-in user can lose an eligible search result today. When the 200 best-ranked visible candidates are all ones their module's `ObjectResolver` omits (indexed but stale, for example a file removed before its tombstone ran), the eligible candidate ranked 201st is never examined. The page comes back empty with `next_cursor: null`. Review finding R1 on PR #815 (<https://github.com/cedricziel/stube/pull/815#discussion_r4930969586>) found this while reviewing Photos search.

`search-and-activity` already promises the opposite: D5 (Rendering, `design.md:303`) says "IDs the resolver drops are skipped and the page is refilled from the next candidates", and the search spec says an object its resolver omits is simply "omitted". Browse honours that (`browse_page`, bounded by `[search] check_budget`). The ranked path does not: its candidate window is fixed at 200 sequence positions before rendering, so omitted candidates consume window slots instead of being skipped. The fix is a bounded refill for the ranked path, with its own work bound distinct from browse's `check_budget`.

This change **proposes** that fix. It writes no code. Implementation is a later, separately approved task group.

## What Changes

- Ranked pages walk the ranked sequence past authorized candidates whose summary step returns nothing (an `ObjectResolver` today, or a search-only summary source such as the one `photos-online-search` proposes), in doubling rounds, until the page is full and one extra item proves more exist, the sequence ends, or a new `[search] ranked_render_budget` (default 600, range 200–1800) of unshown candidates has been examined. Denied candidates never spend it.
- The first 200 positions keep today's order where retrieval is exact. Post-filter fusion is untouched (every survivor still scores); prefilter fusion appends deeper candidates after the scored ones. The approximate HNSW path gets one sequence per index state and no first-200 guarantee.
- The "at most 200 items" ranked cap becomes an explicit cap on items shown across pages. Examination may go deeper than 200 candidates.
- The sealed ranked cursor keeps its format (hashes of shown items). Refill adds no dependence on denied objects; today's raw `scan_window` crowding in the post-filter path stays as it is.
- Facets keep today's inputs, `limit` stays at most 100, snippets are built only for page items, and no totals are added.

## Capabilities

### New Capabilities

- None.

### Modified Capabilities

- `search`: the ranked-result requirements of `search-and-activity`. The delta spec is ADDED-only (five requirements: refill, order, work bound, the 200-shown cap, no added disclosure), because the target spec is not archived yet and a MODIFIED delta could not archive. It is written against `openspec/changes/search-and-activity/specs/search/spec.md`; this change does not edit that change.

## Impact

- **Owner: core.** This is a fix to existing core behavior in `stube-search` (`kind = "core"`), not a new core capability. The cross-cutting concern it serves is every module whose `ObjectResolver` can omit indexed objects: Files and Music today (`server/crates/stube-files/src/resolvers.rs`, `server/crates/stube-music/src/resolve.rs`), Photos next, through a search-only summary source rather than a resolver (`photos-online-search`).
- **REST and MCP:** none added or changed. `GET /api/v1/search` and `core_search` both call `search::execute` (`stube/src/search.rs:334`, `core_module.rs:127`), which runs `SearchService::query` and re-resolves the hits. Parity is proved by a test-only case with an omitting resolver (tasks 3.2), not by a new surface. **No OpenAPI change**, so no client regeneration.
- **Standards:** none apply to ranked refill. Cursors stay sealed and RFC 9457 problems are unchanged.
- **Smallest implementation boundary:** `server/crates/stube-search/src/{index,rank,config}.rs`, with tests in those files, plus one test-only parity case in `server/crates/stube/tests/parity.rs`. No product-code change outside `stube-search`, no module, SDK, Files, Photos or `stube-testkit` edit, no migration, no gateway change.
- **Decisions needing approval:** the new `ranked_render_budget` key and default; the amended resolver-cost bound (`design.md` Maxima); the per-path fusion rule (D4); the HNSW trade-off (D5 and Risks); the `photos-online-search` sequencing and pin flip (D9).
- **Relation to #815:** that proposal describes its R1 fix as `index.rs` only within the existing check budget. This change supersedes that description for the ranked path (D9). It edits nothing there and authorizes no implementation.

## Non-goals

- The query-less browse tail signal (the browse `more` flag at the end of a scan). It is a separate finding with a separate fix.
- Recording any risk acceptance or approval, changing `openspec/changes/search-and-activity/` or `photos-online-search`, or touching PR #815.
- Making stale index rows disappear (reindex and tombstones own that), changing resolvers, or persisting omitted IDs anywhere.

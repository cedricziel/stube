# Proposal

## Why

A signed-in user can lose an eligible search result today. When the 200 best-ranked visible candidates are all ones their module's `ObjectResolver` omits (indexed but stale, for example a file removed before its tombstone ran), the eligible candidate ranked 201st is never examined. The page comes back empty with `next_cursor: null`. Review finding R1 on PR #815 (<https://github.com/cedricziel/stube/pull/815#discussion_r4930969586>) found this while reviewing Photos search.

`search-and-activity` already promises the opposite: D5 (Rendering, `design.md:303`) says "IDs the resolver drops are skipped and the page is refilled from the next candidates", and the search spec says an object its resolver omits is simply "omitted". Browse honours that (`browse_page`, bounded by `[search] check_budget`). The ranked path does not: its candidate window is fixed at 200 sequence positions before rendering, so omitted candidates consume window slots instead of being skipped. The fix is a bounded refill for the ranked path, with its own work bound distinct from browse's `check_budget`.

This change **proposes** that fix. It writes no code. Implementation is a later, separately approved task group.

## What Changes

- Ranked pages walk the ranked sequence past authorized candidates whose summary step returns nothing (an `ObjectResolver` today, or a search-only summary source such as the one `photos-online-search` proposes), in doubling rounds, until the page is full and any lookahead has rendered, the sequence ends, or a new `[search] ranked_render_budget` (default 600, range 200–1800) of unshown candidates has been examined. Denied candidates never spend it. **The sequence holds up to `200 + budget` candidates on the prefilter path only; the post-filter path keeps its cut at 200, exactly as today.** The change therefore delivers the outcome for prefilter households. Extending the post-filter path is a separate privacy decision (P1), **unapproved and deferred** in `design.md`: no requirement or task here depends on it.
- Where retrieval is exact (lexical, and the exact semantic scan up to distance ties at the cut) the first 200 positions keep today's order. Post-filter fusion is untouched (every survivor still scores); prefilter fusion appends deeper candidates after the scored ones. The approximate HNSW path gets one sequence per index state and no first-200 guarantee.
- The "at most 200 items" ranked cap becomes an explicit cap on items shown across pages; a page holds `min(limit, 200 − shown)` items.
- The sealed ranked cursor keeps its format (hashes of shown items). On the prefilter path nothing depends on denied objects. **On the post-filter path the raw `scan_window` is taken before authorization, so reaching rank 201 there would depend on how many denied rows rank ahead; that is why its cut does not move (deferred P1). Post-filter households keep today's behavior.**
- Facets keep today's inputs, `limit` stays at most 100, snippets are built only for page items, and no totals are added.

## Capabilities

### New Capabilities

- None.

### Modified Capabilities

- `search`: the ranked-result requirements of `search-and-activity`. The delta spec is ADDED-only (six requirements: refill, rounds, work bound, order, the 200-shown cap, no exposure), so it archives with no decision pending, because the target spec is not archived yet and a MODIFIED delta could not archive. It is written against `openspec/changes/search-and-activity/specs/search/spec.md`; this change does not edit that change.

## Impact

- **Owner: core.** This is a fix to existing core behavior in `stube-search` (`kind = "core"`), not a new core capability. The cross-cutting concern it serves is every module whose `ObjectResolver` can omit indexed objects: Files and Music today (`server/crates/stube-files/src/resolvers.rs`, `server/crates/stube-music/src/resolve.rs`), Photos next, through a search-only summary source rather than a resolver (`photos-online-search`). Photos callers are prefilter at or below `prefilter_limit` and post-filter above it (no household term on `photos/asset`, design D9), so refill helps them only at or below that threshold.
- **REST and MCP:** none added or changed. `GET /api/v1/search` and `core_search` both call `search::execute` (`stube/src/search.rs:334`, `core_module.rs:127`), which runs `SearchService::query` and re-resolves the hits. Parity is proved by a test-only case with an omitting resolver that follows each surface's own cursors (task 3.3), not by a new surface. **No OpenAPI change**, so no client regeneration.
- **Standards:** none apply to ranked refill. Cursors stay sealed and RFC 9457 problems are unchanged.
- **Smallest implementation boundary:** `server/crates/stube-search/src/{index,rank,config}.rs`, with tests in those files, plus a `#[cfg(test)]`-only snippet-input recorder in `server/crates/stube-search/src/query.rs` (task 2.5, compiled out of production; it lands with 2.5's tests-only baseline commit and production change, not in a green-only pre-layer), one test-only parity case in `server/crates/stube/tests/parity.rs` with its fixture in `parity/mod.rs` (task 3.3), and the `#[ignore]`d, test-only latency harness `server/crates/stube/tests/search_latency.rs` (task 2.7). No product-code change outside `stube-search`, no module, SDK, Files, Photos or `stube-testkit` edit, no migration, no gateway change.
- **Decisions (approved by the user as recommended, as recorded in the approval section of #874):** P2, retrieval cost and a proposed latency gate on the group-2 PR before it merges (a test-only `#[ignore]`d harness file; three scenarios: lexical, hybrid exact scan, hybrid HNSW, as a bounded prefilter caller, with separate untimed proof runs of path, mode, depth and plan; default depth only; **only this gate, task 2.7, was waived** by the user's decision after the hosted run 50030942076 stopped before timing, and the cost stays unmeasured: see `tasks.md` 2.7); the key `ranked_render_budget` and default; the amended resolver-cost bound; the per-path fusion rule; the HNSW trade-off. Precondition: the instance-wide HNSW index and settings stay unchanged. **Deferred, not approved and not part of this change:** P1, the post-filter privacy extension (the approval section of #874: "P1 (extending the post-filter path) is not approved and nothing here extends it"; it is deferred, not waived), with its options, the `k` 299/300 counterexample and its proof design, in "Deferred: post-filter extension" of `design.md`. See `design.md`.
- **Relation to #815:** #815 (`photos-online-search`) now names this change as its R1 fix, on the prefilter path only (a `photos/asset` library at or below `prefilter_limit`), and keeps the post-filter window and a bounded prefilter residual (beyond `ranked_render_budget` or the depth) as explicit residuals; its "`index.rs` only" wording now applies to its separate C2 browse-tail clause alone. This change edits nothing there, assigns no rewrite of its artifacts and authorizes no implementation: the real Photos provider proof and the positive form of its pin are #815's owner's, after refill has landed. Refill groups 1–3 are self-contained with resolver-shaped fakes; group 1 changes no observable behavior, so the behavior change and the #815 coordination begin at group 2. This change cannot edit `server/crates/stube/tests/photos_search.rs`; if #815's negative pin already sits on `main` for its stated prefilter caller, refill group 2 stops and reports (task 2.1) until the flip has a named owner. The landing orders, the pin-path check (before the PR and again before merge), who owns the flip, and what #815's owner must update once refill lands (flag only) are in D9.

## Approval before work

Merging PR #817 (the proposal text) and starting any implementation group each require the user's explicit approval of P2 (retrieval cost), the `ranked_render_budget` key and its default, the resolver-cost bound, the per-path fusion rule and the HNSW trade-off. Nothing in review or merge of this text implies it, and no approval was recorded at the time of this text. The user has since approved all of them as recommended (the approval section of #874); P1 is deferred and not approved.

## Non-goals

- The query-less browse tail signal (the browse `more` flag at the end of a scan). It is a separate finding with a separate fix.
- Recording any risk acceptance or approval, changing `openspec/changes/search-and-activity/` or `photos-online-search`, or touching PR #815.
- Making stale index rows disappear (reindex and tombstones own that), changing resolvers, or persisting omitted IDs anywhere.

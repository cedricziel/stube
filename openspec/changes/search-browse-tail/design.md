# Design

## Context: where browse says "more" today

All lines are on `fce9f9c5`, `server/crates/stube-search/src/index.rs` unless noted.

| Signal | Where | What it means |
| --- | --- | --- |
| Pre-filter scans | `:680`, `:782` | the batch was full (`scan_window`) |
| Post-filter first scan | `:733-734`, `:718` | the batch was full (`4 × limit` rows, denied rows included) |
| Post-filter next scans | `:808` | the batch was full |
| Budget spent | `:706-707`, `:790-791` | `remaining == 0` sets `more = true` and ends the scan |
| Page full | `:937-943` | `more_in_batch` (a rendered surplus: truthful) `\|\| continuation.more` (scan state: not) |
| Cursor | `:1031-1035`, `cursor.rs:55-84` | `more && !page_hits.is_empty()`, sealing `{updated_at, id}` of the last shown item |

**Numbering.** Throughout, a *row* is one candidate a request examines, counted 1-based from the request's first row in browse order (`(updated_at, id)` descending); "row n" is the n-th, and "distance d" is the d-th row after the last returned item. `K` is `[search] check_budget`.

The post-filter check counter `checked` is shared by the first scan and `continue_browse`; each fetch asks for `min(4 × limit, budget − checked)` rows, so a post-filter request examines at most `K` rows. The pre-filter path has no counter: `browse_candidates` fetches one `scan_window` batch (`:671-680`) and `continue_browse` fetches further `scan_window` batches over the visible id list until the page fills or the list ends (`:766-786`), so its page fill is unbounded up to `prefilter_limit` ids. Rows the authorizer denies count as checks, as do rows the resolver later omits. Cursors use a fresh nonce (`stube-db/src/sealer.rs:266`), so only presence is observable.

The next request restarts at the last shown key with `checked = 0`. When a request ended on the budget, that is how a later request reaches rows beyond it: today a cursor in that state is the only route to them.

## Interfaces

No route, parameter, response member, problem type, OpenAPI line, tool schema or `SearchConfig` key changes. `SearchPage.next_cursor` is `None` in case (ii) where it was `Some`. `GET /api/v1/search` and `core_search` share `search::execute`, so the parity case compares one service. The sealed `Browse { updated_at, id }` payload and R30 ("only positions of items the caller was shown") stay as written; cursors from either binary decode in the other.

## D1. The three outcomes

`browse_page` keeps its fill loop. Today it breaks as soon as the page is full (`:942-943`). The change keeps going when the page is full, the last batch left no surplus and `continuation.more` holds, calling `continue_browse` and a render step as the fill loop already does:

1. A rendered hit in the next batch is the witness: **(i)**, cursor; the hit is discarded.
2. A batch that is empty or short ends the scan: `continuation.more` is false: **(ii)**, no cursor.
3. The bound is spent before either is known: **(iii)**, cursor kept (below).
4. A rendered surplus in the last batch (`more_in_batch`) is a witness already: **(i)** with no extra read.

A partial page (the scan stopped before the page filled) takes the same exits. An empty page still gets no cursor (`has_more` requires `!page_hits.is_empty()`, `:1031-1035`), so rows beyond the budget of a first request that shows nothing stay unreachable, as today.

**The bound, per path.**

- **Post-filter.** `K` rows counted from the request's first row, shared with the page fill (`continue_browse` returns `None` with `more = true` at `checked == K`, `:790-791`). Row `K` is the last check; row `K + 1` is beyond. Each fetch is `min(4 × limit, K − checked)` rows, so the request examines at most `K` rows.
- **Pre-filter.** The page fill stays unbounded. The lookahead has its own counter, started at lookahead row 1, the first row after the batch that filled the page; each lookahead fetch asks for `min(scan_window, K − lookahead_rows)` rows: at most `K` rows after the filling batch, not counting what the fill examined, remainder included. A new field on `BrowseContinuation` holds the counter.

**Whole batches.** A request examines rows in whole fetches, and a fetch is rendered whole. A witness is therefore found when its batch is fetched, not when its row number is reached: with `scan_window` 30, a witness at lookahead row 73 or 90 is found after 90 rows are examined (three batches), one at row 100 after 100. Only a lookahead that ends on its bound has examined exactly `K` rows. The bound decides which batches are fetched, never how a fetched batch is read.

**End detection.** A fetch that asks for `n` rows proves the end only when it returns fewer than `n`. A full answer is not an end, even when `n` is smaller than `scan_window`. Today's pre-filter test `len >= window` (`:680`, `:782`) is correct only because those fetches always ask for `window`; the lookahead asks for `min(scan_window, K − rows)` and must compare with that number, or a full short answer would be read as the end and answer `null` where a witness lies beyond. The post-filter path already compares with the request (`full_batch = batch.len() == fetch_limit`, `:718`; `:808`).

**Where the pre-filter lookahead starts.** The batch that fills the page is fetched and rendered whole (`render_browse_batch` takes the whole batch, `:938`; the page keeps its first `limit` hits). Rows of that batch beyond the last returned item are therefore already examined: a rendered one is a surplus witness (case (i)), the others were omitted. Lookahead row 1 is the first row after the last fetched batch; the already-examined remainder does not count toward `K`, and no unexamined remainder is carried over. The lookahead counter starts at 0 there, and its first fetch asks for `min(scan_window, K)`. One convention everywhere: post-filter counts every examined row from the request's first row, pre-filter lookahead counts from this row 1.

**`K` not a multiple of the window.** With `K` 2000 and `scan_window` 300 the lookahead asks for 300 six times (rows 1 to 1800), then exactly 200 (rows 1801 to 2000) and never more. A witness at row 2001 is not fetched; the last fetch returns 200 for 200 asked, which is not an end, and the counter is spent: case (iii), and the next request, whose fill is unbounded, reaches it. A witness at row 2000 is found: (i). With exactly 1999 rows then the end, the last fetch returns 199 for 200 asked: (ii). Post-filter does the same with `min(4 × limit, K − checked)`: `limit` 30 gives batches of 120, sixteen of them, then 80.

**Case (iii) is an explicit exception.** It is the one case where a cursor may lead to an empty or partial page. It is not a skip: following it reaches the next renderable item, if the next request's own bound reaches it, with a fresh bound. The next request starts after the last returned item.

**Worked example (B1).** Post-filter, `limit` 3, `K` = 2000, renderable rows at row 1 (A), row 1501 (B) and row 2101 (C), every other row omitted or denied, and the list ends at row 2101. The first request examines rows 1..2000 and shows A and B; C is beyond. Outcome **(iii)**: cursor after B. The next request starts after B and reaches C at distance 600. A rule that answered `null` at the budget would lose C; that is why (iii) keeps the cursor.

**Boundaries, post-filter** (rows from the request's first row; the page's items count as rows):

- no witness and fewer than `K` rows: the last fetch is short, **(ii)**; exactly `K` rows: the last fetch is full with `remaining == 0`, **(iii)**, and the next request, which starts later and has fewer rows, opens empty with `null`;
- a witness at row `K` is **(i)**; at row `K + 1` the request ends **(iii)** and the next one reaches it;
- from the last returned item the next request reaches a witness at distance `K`, and returns it with a non-null cursor because that request spends its budget exactly on it (the page after is empty with `null`); a witness at distance `K + 1` is not reached, and the next request opens empty with `null`.

**Boundaries, pre-filter** (lookahead rows, counted from the first row after the filling batch; `r` is the number of rows of that batch after the last returned item, already examined and omitted (a rendered one would be a witness) and not counted, with `K` 100, `scan_window` 30 and `r` 28 in the examples):

- a witness at lookahead row `K` is **(i)**; at `K + 1` the lookahead ends **(iii)** and the next request, whose fill is unbounded over the visible list, reaches it at any distance; no pre-filter witness is unreachable;
- exactly `K` non-renderable rows then the end of the list: **(iii)** (the last fetch is full), next request empty with `null`; fewer than `K`: **(ii)**;
- **example (a), the end comes first:** only `K − r` = 72 rows follow the filling batch, then the list ends. The lookahead asks 30, 30 and 30, gets 12 on the third, sees the end: **(ii)**, `null`, which is right because nothing is left. A lookahead that counted `r` toward `K` would have a bound of 72 rows, would see its last fetch answered in full, and would keep a cursor;
- **example (b), `K` rows and no witness:** 100 omitted rows follow, then more rows or the end. All 100 are examined, none a witness: **(iii)**, cursor kept. With a witness at lookahead row 73 to 100 (`K − r + 1` to `K`) the correct rule finds it, **(i)**: at rows 73 and 90 after 90 rows examined, at row 100 after 100 (whole batches of 30). A lookahead that counted `r` toward `K` stops at row 72 and answers **(iii)** without the resolver ever seeing the witness. Rows 73 to 100 are why `r` must not count.

Task 2.1 walks each position ±1 on each path.

**Cost.** Each lookahead batch is a keyset scan, on the post-filter path a `check_batch`, a body read of up to 16 KiB per candidate through `query::snippets` (`query.rs:216`, called by `render_browse_batch` at `:834`) and one resolver call per module type. A lookahead needs only whether a summary exists, so it SHOULD resolve summaries without building snippets. Post-filter batches per request: at most `⌈K / (4 × limit)⌉`, as for the fill: at defaults (`K` 2000) 25 for `limit` 20, 5 for 100, 500 for 1; at the maximum `K` 10000, 25 for `limit` 100 and 2500 for 1. Pre-filter lookahead batches: `⌈K / scan_window⌉`: 4 at defaults (`scan_window` 500, `K` 2000), 5 at the maxima (2000, 10000; `config.rs:37-60`), and 100 at the worst pairing of the allowed ranges (`scan_window` 100, `K` 10000).

## D2. Reachability

The intended property is that every result a cursor reaches today stays reachable. By construction the new cursor set is a subset of today's, differing only where the scan provably ended with no witness; the boundary tests of group 2, not this statement, are the proof, and concurrent changes between requests are out of it (D4). The guarantee is about the core `SearchPage` that `stube-search` returns. The REST route can still drop items afterwards (Residuals).

## D3. Privacy, stated per case

- **(i) and (ii).** Cursor presence depends only on renderable documents. An omitted or denied tail with a scan that reaches its end gives the same response as no tail; a real next item gives a cursor either way. These cases get the indistinguishability scenarios, with denied variants.
- **(iii), per path.** A cursor kept at an exhausted bound, and the empty Next that can follow it, disclose different things on the two paths, because they count differently:

| Path | Where counting starts | What an empty Next reveals | Denied rows counted |
| --- | --- | --- | --- |
| Pre-filter | lookahead row 1 = the first row after the batch that filled the page; that batch's remainder is not counted | at least `K` visible but omitted candidates (stale, withheld or summary-omitted) lie after the filling batch | No: the scan runs over the caller's visible id list (`d.object_id = ANY($1)`, `query.rs:87`), so denied rows are never fetched |
| Post-filter | the request's first row | the request examined at least `K` candidates in total, the rendered ones included, with no witness after the last returned item; at least `K − j` lie after it, `j` being the row number of the last returned item, not the rows examined through its batch | Yes: denied, omitted and unknown rows count together (`checked += batch.len()` before `authorize_batch`, `:722`) |

  The pre-filter bound is on rows the caller is already allowed to see; the caller learns that at least `K` of them cannot be rendered. The post-filter bound is weaker in number, because the first `j` rows of the budget were spent before the last returned item, so only `K − j` rows after it are guaranteed, between 0 and `K − 1`. It is wider in kind, since it counts rows the caller may not see. Both are today's behavior in kind; they are named, not removed, and no id, timestamp, snippet or count is added.
- **Per account.** A document withheld for one account (Photos hides per account) still gives another account that may see it a cursor.
- **Timing.** The response floor `post_filter_floor_ms` exists only on the post-filter path; the pre-filter path has no floor. The minimum is applied once at the end of the post-filter request, after any lookahead (O4, approved), measured from the start of the post-filter scan; it adds nothing when the floor has already passed. Not constant-time: time above the floor, and on the pre-filter path, can still reveal how deep the lookahead went. A wall-clock assertion would be flaky, so the test records the order of the last batch and the pad.

## D4. Cursor stability

The cursor stays a keyset on `(updated_at, id)` descending. No returned document repeats (an updated one re-sorts above the cursor); a document changed during the traversal may be skipped, as in any keyset; a document that becomes omitted between two requests can turn the next page empty (no error). Statements below hold "absent a change between the two requests".

## Residuals

- **Case (iii).** Next may open empty or partial, with the lower-bound disclosure in D3.
- **REST second pass.** After core builds the page, the REST route re-resolves its hits and drops any without a summary (`stube/src/search.rs:269-304`). A race there can drop the witness, so Next may open empty. Not part of the core guarantee; "`null` on a proven end" is scoped to the core `SearchPage`. Summary providers are the business of `photos-online-search` group 1.
- **Empty first page.** No cursor, so rows beyond the first request's budget stay unreachable.
- **Distance.** An empty Next reached through a case (iii) cursor reveals what the table in D3 says for its path: on pre-filter, at least `K` visible-but-omitted candidates after the filling batch; on post-filter, at least `K` candidates examined in total and at least `K − j` after the last returned item (`j` as in D3), denied rows included. The empty page carries `null`, so the caller cannot tell an exhausted bound from a list that ended exactly at it.

## Test support

The `stube-search` index tests cannot run cursor, budget or per-account tests as they stand. Verified on `fce9f9c5`: the fixture's cursor service `NoCursors` has `seal` and `open` that are `unreachable!` (`index.rs:2066-2087`, installed at `:2104` and `:2161`); the service config is built inline (`SearchConfig { post_filter_floor_ms: 0, ..default }`, `:2154-2157`); `Grants` grants per object and ignores the principal; `NoteResolver` omits a fixed set for everyone (`:1906-1935`). Plan, task 1.0 (test code only, no behavior):

- a principal-bound, token-keyed `Cursors` fake in `crate::testing` that seals many cursors, rejects a token from another principal or query fingerprint and an unknown token, like `cursor.rs`'s test `BoundCursors` (`:207-238`), which keeps one state and returns one fixed string and so cannot walk pages;
- `Fixture::with_config(SearchConfig, contributions)` for `check_budget`, `scan_window` and the floor;
- `Grants::grant_for(principal, id, bool)` for per-account denied variants, and a resolver that records the ids it is asked for.

Placement: cursor walks, budget and batch boundaries, stability and denied variants by grant go in-crate (`index::tests`); per-account resolver omission, real tuples (Alice denied, Bob allowed) and REST and MCP parity go in `server/crates/stube/tests` over the real server. The in-crate fixture work counts toward group 1's size (about 120 to 180 lines). The REST harness (`parity/mod.rs`) cannot omit chosen ids (`NoteResolver` returns every id) or seed an explicit `updated_at` or account (`seed_search_note` uses `now()` and the fixture account), so task 2.4 adds test-only support for both (about 130 to 170 lines, counted in group 2's PR 2b); REST has no fetch counter, so REST tests assert only items, cursors and `facets_exact`, and fetch counts are read in-crate through `Grants::batch_sizes()` and the recording resolver.

## Landing order and compatibility

Production edits are confined to `browse_page` and `continue_browse` in `index.rs` (plus the lookahead counter on `BrowseContinuation`); no ranked, `rank.rs`, `config.rs` or `cursor.rs` code changes.

- **`photos-online-search`.** Group 1 task 1.2 moves the `resolve_summaries` call sites (`:861`, `:919`) into a search-render function. **That group owns the browse call site and is the coordination point:** if it lands first, our production group 1 adapts the render step; if ours lands first, theirs swaps the call. Its `summary_omission_drops_hit_and_refills_page` stays green, since omitted summaries are the rows lookahead skips. Its group 2 is blocked on C2; the preferred order is **our production group 1, then its group 2**, as a recommendation only: no group or task here waits on `photos-online-search` or on O5.
  - **The exhausted-budget outcome, exactly, for quoting:** case (iii) keeps the cursor, and Next may be empty or partial. An empty first page gets no cursor.
  - **Its 5.2 pin.** The pin `browse_full_page_then_empty_last_page_pins_the_open_omitted_tail_signal` lives in `photos-online-search` task 5.2, in its own test file. Just before `photos-online-search` group 5 merges, it checks whether our production group 1 (task 1.2 onward, i.e. 1b or the production part, not the test-only 1a) is on `main`. If it is, its owner writes 5.2 in the fixed form. If its group 5 lands first, our production PR flips that single named test, and only through an approved amendment to `photos-online-search` naming it (task 1.4). This change does not decide either.
  - Already in its current text (no change needed): it names this change as the C2 fix, says C2 is narrowed and not closed, keeps the exhausted-budget and empty-first-page residuals, defers to O5, and says its pin flips only for the cases fixed. Its tasks already pin the exhausted-budget residual as `browse_exhausted_budget_keeps_a_cursor_and_next_may_open_empty_or_partial_pins_the_residual_c2_case`.
  - Before merge, recheck every `photos-online-search` or `search-ranked-refill` name used here against that change's current head; pin no SHA: `summary_omission_drops_hit_and_refills_page`, the two pin tests above, task 1.2, task 5.2 and group 2's C2 gate.
- **`search-ranked-refill`.** Ranked path only; it shares only `render_results` lines (ours leaves `has_more` as written) and owns no browse call site. It also extends the same in-crate fixture: its tasks seal cursors through `cursor::seal` and need a sealing `Cursors` in place of `NoCursors`. Whichever change lands second adapts to the other's fixture extension and keeps both suites green; neither is edited here, and in either order any edit to the other change's tests needs an approved amendment to that change. Ours keeps its group 1 baselines and `ranked_*` tests green (ranked queries carry no `BrowseContinuation`, `:553-557`).
- **Files.** Not edited.

## Decisions needing approval

Status, per decision. A green `make spec-check`, a merged proposal or a ticked task is not an approval of any of them.

- **O1 to O3:** approved by the user, as recommended (the bounded rules below).
- **O4:** the user chose "Apply the minimum once at the end (recommended)".
- **O5:** held. It is the user's decision alone and gates only `photos-online-search` group 2.

- **O1. The rule.** Outcomes (i)–(iii), with the cursor kept at the bound so reachability is preserved (recommended), or keep today's behavior and record residual-risk acceptance of C2. Rejected: `null` at the budget, which loses C in the example above.
- **O2. Post-filter bound.** Lookahead uses the remaining `K`; the work bound stays `K` checks per request.
- **O3. Lookahead bound.** (a, recommended) post-filter: remaining `K`; pre-filter: `K` rows counted from the lookahead start, then (iii); (b) pre-filter walks the visible list to its end (up to 20,000 ids, 40 batches at `scan_window` 500, no (iii) there, higher cost on a fully omitted tail); (c) post-filter only: look `K` rows past the last returned item, at most `2K` rows per request, so a cursor means the next request finds a witness and the post-filter budget cursor of (iii) disappears; it needs raw-row accounting past the last returned item (denied rows are dropped by `authorize_batch`, so the count comes from the raw batch) and doubles the worst-case work. The pre-filter path keeps its own lookahead bound under (a) or (b); (c) does not apply to it.
- **O4. Padding.** Approved by the user as "Apply the minimum once at the end (recommended)": pad the post-filter response once at the end of the request (task 2.5).
- **O5. Gate.** Whether the landed fix, with the case (iii) residual, lets `photos-online-search` group 2 rely on it, or that group still needs the user's residual-risk acceptance for (iii). **The user decides O5 alone, after both rows below (pre-filter and post-filter) are put in front of them. No reviewer, agent or lead can make or infer it for the user, and green checks or review comments are not an O5 decision. A reviewer may confirm that the two rows state what the code does; that is evidence, never a decision, and no part of the gate. The `photos-online-search` group 2 PR may only link or quote an actual, explicit user decision that already exists.** Accepting the case (iii) residual alone covers only what remains after the fix lands: the cursor is kept, and Next may be empty or partial. It cannot cover the wider behavior on `main` before the fix: a within-budget full page whose only remaining documents are omitted, followed by an empty page, plus the exhausted-budget risk. Until this change's production group 1 (1b) is on `main`, any user acceptance that `photos-online-search` relies on must say explicitly that it covers that wider behavior. O5 gates only `photos-online-search` group 2; it gates no group or task of this change. The two statements, from the D3 table:

| Path | Where counting starts | What an empty Next reveals | Denied rows counted |
| --- | --- | --- | --- |
| Pre-filter | the first row after the batch that filled the page; its remainder is not counted | at least `K` visible but omitted candidates after the filling batch | No |
| Post-filter | the request's first row | at least `K` candidates examined in total, at least `K − j` after the last returned item, `j` being the row number of the last returned item | Yes |

## Data, schema and rollback

No schema, table, event, job, migration or on-disk format; reads only `core.search_documents` and the resolvers as today. Portability is unchanged. Rollback: revert the commit; cursors are valid across both binaries.

## Risks

- Case (iii) still opens empty or partial pages, with the disclosure in D3.
- Lookahead adds snippet reads and resolver calls on a fully omitted tail (batch counts in D1), and its time is observable (D3).
- The REST second pass can still drop the witness.
- Fixture work grows group 1; it splits at 1.1 if over about 500 lines.

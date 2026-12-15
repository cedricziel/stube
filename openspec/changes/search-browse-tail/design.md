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

The check counter `checked` is shared by the first scan and `continue_browse`; each fetch asks for `min(4 × limit, budget − checked)` rows, so a request examines at most `check_budget` rows. Rows the authorizer denies count as checks, as do rows the resolver later omits. Cursors use a fresh nonce (`stube-db/src/sealer.rs:266`), so only presence is observable.

The next request restarts at the last shown key with `checked = 0`. When a request ended on the budget, that is how a later request reaches rows beyond it: today a cursor in that state is the only route to them.

## Interfaces

No route, parameter, response member, problem type, OpenAPI line, tool schema or `SearchConfig` key changes. `SearchPage.next_cursor` is `None` in case (ii) where it was `Some`. `GET /api/v1/search` and `core_search` share `search::execute`, so the parity case compares one service. The sealed `Browse { updated_at, id }` payload and R30 ("only positions of items the caller was shown") stay as written; cursors from either binary decode in the other.

## D1. The three outcomes

`browse_page` keeps its fill loop. Today it breaks as soon as the page is full (`:942-943`). The change keeps going when the page is full, the last batch left no surplus and `continuation.more` holds, calling `continue_browse` and `render_browse_batch` as the fill loop already does:

1. A rendered hit in the next batch is the witness: **(i)**, cursor; the hit is discarded.
2. A batch that is empty or short ends the scan: `continuation.more` is false: **(ii)**, no cursor.
3. `continue_browse` finds `checked == check_budget`: it leaves `more = true` and returns `None`: **(iii)**, cursor kept.
4. A rendered surplus in the last batch (`more_in_batch`) is a witness already: **(i)** with no extra read.

A partial page (the scan stopped before the page filled) takes the same exits: `continuation.more` false is **(ii)**, true after the budget is **(iii)**. An empty page still gets no cursor (`has_more` requires `!page_hits.is_empty()`, `:1031-1035`; D6 of `search-and-activity` names this), so rows beyond the budget of a first request that shows nothing stay unreachable, as today.

**Worked example (B1).** Post-filter, `limit` 3, `check_budget` 2000, renderable items A at scan position 0, B at 1500 and C at 2100, every other row omitted or denied. The first request checks 2000 rows and shows A and B; C is beyond the budget. Outcome **(iii)**: cursor after B. The next request starts after B with a fresh budget and reaches C (600 rows later). A rule that answered `null` at the budget would lose C; that is why (iii) keeps the cursor.

**Boundaries.** Count rows from the request's first row; `K` is `check_budget`. If the scan has fewer than `K` rows and no witness, the last fetch is short: **(ii)**. If it has exactly `K` rows and no witness, the last fetch is full with `remaining == 0`: **(iii)**, and the next request, which starts later and so has fewer rows, opens empty with `null`. A witness at row `K` (the last check) is **(i)**; at row `K + 1` the first request ends **(iii)** and the next one reaches it. From the last shown item, the next request reaches a witness at distance up to `K` and not beyond; that bound and an empty first page are the residual limits on reachability. Task 2.1 walks each position ±1.

**Pre-filter.** Rows come from the visible id list (at most `prefilter_limit`, D5). The fill loop is unbounded today and stays so. Lookahead is bounded by `check_budget` rows (at most four `scan_window` batches and the resolver calls they need), then **(iii)**; the next request walks on. That is the same budget key as post-filter, so no `[search]` key is added; decision O3 lists the alternative of walking the whole visible set (up to 40 batches, no case (iii) on this path).

## D2. Reachability

The intended property is that every result a cursor reaches today stays reachable. By construction the new cursor set is a subset of today's, differing only where the scan provably ended with no witness; the boundary tests of group 2 (not this statement) are the proof, and concurrent changes between requests are out of it (D4).

## D3. Privacy, stated per case

- **(i) and (ii).** Cursor presence depends only on renderable documents. An omitted or denied tail with a scan that reaches its end gives the same response as no tail; a real next item gives a cursor either way. These cases get the indistinguishability scenarios, with denied variants.
- **(iii).** A cursor with no witness reveals that the request examined `check_budget` rows without finding a witness or the end. The rows that rendered were at most the shown items, so roughly `check_budget` minus those are omitted, denied, or unknown. That is a lower bound on the omitted-or-denied count, and today's behavior; it is named, not removed, and no id, timestamp, snippet or count is added.
- **Per account.** A document withheld for one account (Photos hides per account) still gives another account that may see it a cursor.
- **Timing.** The response floor `post_filter_floor_ms` is applied once after the first post-filter scan (`:741-745`) and exists only on that path; later batches and any lookahead add unpadded time, and the pre-filter path has no floor. Response time can therefore reveal how deep the lookahead went, in both modes. Not claimed constant. O4 proposes padding once at the end of the post-filter request; a wall-clock assertion would be flaky, so none is proposed.

## D4. Cursor stability

The cursor stays a keyset on `(updated_at, id)` descending. No returned document repeats (an updated one re-sorts above the cursor); a document changed during the traversal may be skipped, as in any keyset; a document that becomes omitted between two requests can turn the next page empty (no error). Statements below hold "absent a change between the two requests".

## Residuals

- **Case (iii).** Next may open empty or partial, with the lower-bound disclosure above.
- **REST second pass.** After core builds the page, the REST route re-resolves its hits and drops any without a summary (`stube/src/search.rs:269-304`). A race there can drop the witness, so Next may open empty. Out of scope; summary providers are the business of `photos-online-search` group 1.
- **Empty first page.** No cursor, so rows beyond the first request's budget stay unreachable.

## Landing order and compatibility

Production edits are confined to `browse_page` and `continue_browse`'s budget answer in `index.rs`; no ranked, `rank.rs`, `config.rs` or `cursor.rs` code changes.

- **`photos-online-search`.** Group 1 task 1.2 moves the `resolve_summaries` call sites (`:861`, `:919`) into a search-render function. **That group owns the browse call-site interaction and is the coordination point:** if it lands first, our group 1 adapts `render_browse_batch` to it; if ours lands first, theirs swaps the call. Its tests stay green (`summary_omission_drops_hit_and_refills_page`), since omitted summaries are the rows lookahead skips. Its group 2 is blocked on C2 until a recorded residual-risk acceptance or the fix landed; preferred order is **our group 1, then its group 2**. As it stands, its C2 text says the narrowest fix is "in `index.rs` only", resolving ahead "before reporting `more`, within the existing check budget", and its task 5.2 pins `browse_full_page_then_empty_last_page_pins_the_open_omitted_tail_signal`. This change fits that text except in case (iii), where `more` is reported on budget exhaustion. **Text its owner would need (not edited here):** name `search-browse-tail` as the fix; say the fix narrows C2 to case (iii) (a bounded residual) instead of closing it; keep a (iii) variant of the pin and flip only the (i)/(ii) variants. Whether the landed fix still blocks group 2's gate, or the (iii) residual needs the user's recorded acceptance, is O5.
- **`search-ranked-refill`.** Ranked path only; it is not the owner of any browse call site and shares only `render_results` lines (ours leaves `has_more` as written). Either order works; the group that lands second adapts one call site. Ours keeps its group 1 baselines and `ranked_*` tests green (no ranked code changes; ranked queries carry no `BrowseContinuation`, `:553-557`); theirs keeps ours green.
- **Files.** Not edited.

## Decisions needing approval

All unapproved; a green `make spec-check`, a merged proposal or a ticked task is not an approval.

- **O1. The rule.** Outcomes (i)–(iii), with the cursor kept at the budget so reachability is preserved (recommended), or keep today's behavior and record residual-risk acceptance of C2. Rejected: `null` at the budget, which loses C in the example above.
- **O2. Post-filter bound.** Lookahead uses the remaining `check_budget`; the work bound stays `check_budget` checks per request. No separate window: case (iii) already preserves reachability.
- **O3. Pre-filter bound.** `check_budget` rows then (iii) (recommended: at most four batches of resolver calls), or walk the visible set to the end (up to 40 batches, no (iii) here, higher cost on a fully omitted tail).
- **O4. Padding.** Pad the post-filter response once at the end of the request (group 2 task 2.5), or leave it.
- **O5. Gate.** Whether the landed fix, with the case (iii) residual, satisfies the C2 gate of `photos-online-search` group 2, or that group still needs the user's residual-risk acceptance for (iii).

## Data, schema and rollback

No schema, table, event, job, migration or on-disk format; reads only `core.search_documents` and the resolvers as today. Portability is unchanged. Rollback: revert the commit; cursors are valid across both binaries.

## Risks

- Case (iii) still opens empty or partial pages, with the disclosure in D3.
- Lookahead adds resolver calls (pre-filter: up to four batches) on requests whose tail is fully omitted, and its time is observable (D3).
- The REST second pass can still drop the witness.

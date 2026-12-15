# Design

## Context: where browse says "more" today

All lines are on `fce9f9c5`, `server/crates/stube-search/src/index.rs` unless noted.

| Signal | Where | What it really means |
| --- | --- | --- |
| Pre-filter first scan | `:680` `more = len >= scan_window` | the batch was full, nothing about what follows |
| Pre-filter next scans | `:782` | same |
| Post-filter first scan | `:733-734`, `:718` | the batch was full (`4 × limit` rows, denied rows included) |
| Post-filter next scans | `:808`, `:790-791` | same; budget spent sets `more = true` |
| Page full | `:937-943` | `more_in_batch` (a rendered surplus: truthful) `\|\| continuation.more` (scan state: not) |
| Cursor | `:1031-1035`, `cursor.rs:55-84` | `more && !page_hits.is_empty()`; seals `{updated_at, id}` of the last shown item |

So a cursor is issued for "the scan may continue", never for "a renderable document follows". Each cursor is sealed with a fresh nonce (`stube-db/src/sealer.rs:266`), so two responses never compare equal byte for byte; presence is the only signal a caller reads, which is why presence must not depend on omitted rows.

The next request restarts at the last shown key with a fresh budget. When the budget ended a scan before page fill, the rows between that key and the scan end were all non-renderable, so the next request scans them again and ends the same way. Budget-exhausted cursors therefore never lead anywhere today; task 1.1 pins that on unchanged `main` instead of asserting it here.

## Interfaces

No route, parameter, response member, problem type, OpenAPI line or tool schema changes. `SearchPage.next_cursor` is `None` where it was `Some`. `GET /api/v1/search` and `core_search` share `search::execute`; one service, one authorization check, so the parity case compares them. `SearchConfig` gains no key. The sealed `Browse { updated_at, id }` payload and `search-and-activity` R30 ("only positions of items the caller was shown") stay as written; cursors issued before or after the change decode in either binary, so rollback is a binary revert.

## D1. Witness rule

`browse_page` keeps its fill loop. When the page is full and the last rendered batch left no surplus (`more_in_batch` false), it asks for one more renderable document instead of trusting `continuation.more`:

1. If `continuation.more` is false, the scan ended: no cursor.
2. Otherwise `continue_browse` fetches the next batch (authorization first on the post-filter path) and `render_browse_batch` resolves it, exactly the calls the fill loop already makes.
3. One rendered hit is the witness: `more = true`, hit discarded. An empty render repeats from step 1.
4. `continue_browse` returns `None` when a post-filter budget is spent: `more = false`.

`render_results` keeps `has_more = more && !page_hits.is_empty()`; `browse_page` now returns an honest `more`. The partial page case (the page not full, the scan ended or the budget ended) uses the same final answer: the loop only returns `more = true` after a witness.

## D2. Boundaries

- **Scan-batch boundary.** A full batch is not proof of more rows. If nothing follows it, the next fetch is empty and ends the scan (`:779`, `:805`): no cursor. A page that fills on the last row of a batch must fetch the next batch before it may answer.
- **Omitted run longer than a batch.** Lookahead walks batches until a witness appears, so an omitted run of any length before a real item yields a cursor, bounded by D3.
- **Surplus in the batch.** If the page's last batch rendered more than the remaining slots, that surplus is the witness; no extra read and no extra resolver call.
- **Post-filter budget (`check_budget`, 2,000 checks, `config.rs:97`).** Lookahead draws from the same counter as page fill, so one request never exceeds `check_budget` checks. If the budget ends first the answer is "no cursor", the same shape as no tail. That loses nothing today's cursor reached when the page filled early and the witness lies between `check_budget` rows after the request's first row and `check_budget` rows after the last shown row (the "band"); decision O2 names it.
- **Pre-filter.** Rows come from the caller's visible id list, at most `prefilter_limit` (20,000, D5), so lookahead is bounded by that list: at most 40 `scan_window` batches and the resolver calls they need, only for a request whose whole tail is omitted. Decision O3 offers a tighter cap.

## D3. Privacy

The response for "omitted tail" (hidden, stale, withheld, denied) and for "no tail" must be the same: the same items and `next_cursor: null`. The rule makes cursor presence a function of renderable documents only, which the caller may see anyway. A cursor still reveals that more renderable documents exist, as D6 already says. It no longer reveals anything about documents that are omitted or denied. A document that is withheld for one account (Photos: hidden per account) still yields a cursor for another account that may see it; tests cover both accounts. No count, id, timestamp or hint is added to any payload.

**Timing.** The response floor `post_filter_floor_ms` is applied once after the first post-filter scan (`:741-745`), before later batches (`continue_browse`) run, so response time already varies with the later batches and lookahead adds more. This change does not claim constant time. Decision O4 proposes padding once at the end of the request; a test asserting an upper time bound would be flaky, so none is proposed.

## D4. Cursor stability

The cursor stays a keyset on `(updated_at, id)` descending. Across pages: no document appears twice (a document updated after being shown re-sorts above the cursor); a document that changes after the first page may be skipped for that traversal, which every keyset cursor does and R30 accepts; a document that becomes omitted between the two requests can turn the next page empty (null cursor, no error). The acceptance statements below therefore hold "absent a change between the two requests".

## Landing order and compatibility

Production edits are confined to `browse_page` in `index.rs` (and `continue_browse`'s budget answer); no ranked, `rank.rs`, `config.rs` or `cursor.rs` code changes.

- **#817 (`search-ranked-refill`, head `b9ddf203`, ranked path only).** Independent: either order works. Shared lines are `render_results` (ours leaves `has_more` as written; theirs changes the ranked branch and `ranked_page`) and the `resolve_summaries` calls at `:861` (browse) and `:919` (ranked). Whoever lands second adapts one call site. Ours keeps its tests green: `ranked_*`, `post_filter_cut_stays_200_when_the_first_200_are_omitted` and the other baselines of its group 1 stay green because no ranked code changes. Theirs keeps ours green: `browse_refills_past_resolver_omissions` and every test of group 1 below, since ranked queries carry no `BrowseContinuation` (`:553-557`).
- **#815 (`photos-online-search`, head `e8930683`).** Its group 1 task 1.2 moves the two `resolve_summaries` call sites into a search-render function; ours calls that function from `render_browse_batch` and adapts if it lands second. Its summary omissions (hidden, stale, withheld) are exactly the rows lookahead skips, so `summary_omission_drops_hit_and_refills_page` stays green. Its group 2 is blocked on C2 until a recorded residual-risk acceptance or this fix has landed; the preferred order is **our group 1, then #815 group 2**. Its task 5.2 pin `photos_search::browse_full_page_then_empty_last_page_pins_the_open_omitted_tail_signal` asserts today's behavior and flips with this fix; task 1.5 below flips it in our PR if the file exists on `main`, otherwise its owner updates it. Its text "`index.rs` only, within the existing check budget" holds for post-filter (lookahead shares the budget) and for production code; pre-filter lookahead is bounded by the visible set, not by `check_budget`, so its owner should say "bounded".
- **Files.** Not edited.

## Decisions needing approval

All unapproved. A green `make spec-check`, a merged proposal or a ticked task is not an approval.

- **O1. The rule.** Issue `next_cursor` only after a witness (recommended), or keep today's behavior and record residual-risk acceptance of C2 instead.
- **O2. Post-filter bound.** (R, recommended) lookahead uses the remaining `check_budget`; undecided means no cursor, work stays at `check_budget` checks, and the band above is unreachable by cursor. (P) a lookahead window of `check_budget` rows after the last shown row, exact (a cursor opens to its witness and nothing in the band is lost) but up to twice the checks and it needs raw-row accounting past the last shown item, which today's batches do not keep. Rejected: always returning the cursor on exhaustion, because it reveals a long omitted or denied run.
- **O3. Pre-filter bound.** (Recommended) walk the visible set to the witness or its end, up to 20,000 rows. Alternative: cap at `check_budget` rows, which bounds resolver cost but makes a witness beyond that unreachable where today's cursor reaches it.
- **O4. Padding.** Pad the post-filter response once, at the end of the request (recommended, group 2 task 2.5), or leave it where it is.
- **O5. Gate.** Whether this fix, once landed, satisfies the C2 gate of #815 group 2 instead of a recorded residual-risk acceptance.

## Data, schema and rollback

No schema, table, event, job, migration or on-disk format; reads only `core.search_documents` and the module resolvers as today. Portability is unchanged. Rollback: revert the commit; cursors are valid across both binaries.

## Risks

- A caller with a very long omitted run beyond the budget gets no cursor (documented band, O2). Today that cursor opened an empty page or an unreachable tail.
- Pre-filter requests with a fully omitted tail pay extra resolver calls (O3).
- Whoever reads a null cursor as "everything was shown" is right for renderable documents only, which is the contract.

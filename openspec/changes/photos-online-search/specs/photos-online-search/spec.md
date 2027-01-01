# Spec Delta: photos-online-search

## Purpose

Defines the narrow, online-only lexical search of a signed-in member's own Photos library: a search-only hit-summary contribution in core, the Photos search source and summaries, how core search authorizes and renders them, and the Photos app's search screen from query to still preview and back. It adds no REST route, MCP tool, event, table or migration; it enables no resolver, share, link or activity behavior for assets, and leaves photos groups 16 and 17 and mobile-apps task 19.3 as they are.

## ADDED Requirements

### Requirement: Photos indexes eligible assets with library permission

Photos SHALL declare the `search` capability and contribute one `SearchSource` for `photos/asset` with permission `library`, no embedding space and a `DocumentSource`, and SHALL submit one document per eligible asset. An asset is eligible only when it is not trashed, is `ready` and is not a Live Photo clip.

#### Scenario: Find a photo by an indexed field

- **WHEN** a member searches a word from a ready photo's description, file name, camera model or capture month in their own library
- **THEN** core search returns that photo as a `photos/asset` result

#### Scenario: Denied variant, another household

- **WHEN** a member of another household searches a word that appears only in this household's photo description
- **THEN** no result is returned for it and its document is never paged for that household

### Requirement: Documents hold only shipped, readable metadata

A document SHALL hold only the title (first non-empty description line, else file name), the description, the file name and its words (split at `_`, `-` and `.`), camera make, model, lens, the capture month (German and English) and year, the city, region and country the detail shows (German and English), and `video`. It SHALL carry no facets and SHALL NOT hold person or face data, ids, embeddings, folder or file paths, coordinates, Files identity, `source`, hashes, ratings or per-account flags.

#### Scenario: Fields outside the contract are not searchable

- **WHEN** a member searches a folder name, a person's name or a coordinate that exists only in non-indexed fields of their own photo
- **THEN** no result matches and no snippet contains that text

### Requirement: Search authorizes the library permission at query time

Core search SHALL return a `photos/asset` result only to a caller who holds `library` on the asset when the query runs, using live authorization tuples. A holder of only album membership SHALL receive a successful result without that asset, and a real link token (it carries no `core:read`) SHALL be refused by core search with `403`, and a link principal SHALL never receive an asset summary. Per-account `hidden` SHALL NOT be an authorization tuple; it is honored when results are rendered.

#### Scenario: A Files grant adds and its revocation removes the match

- **WHEN** a member is granted view on a file whose photo matches, searches, then the grant is revoked and they search again
- **THEN** the first search returns the photo and the second returns none, with no reindex between them

#### Scenario: Denied variant, album-only access

- **WHEN** a person who can view a photo only through a shared album searches a word in its description
- **THEN** the search succeeds and returns no `photos/asset` result for it

#### Scenario: Denied variant, share-link token

- **WHEN** a real redeemed link token on a Files source file, which holds `files:read` but not `core:read`, calls `GET /api/v1/search?type=photos/asset`
- **THEN** the response is `403` with problem type `urn:stube:problem:forbidden`, and a link token whose claims are forged to `core:read photos:read` receives the same `403`, because a link principal's scopes come from the persisted link and not from the token's claims; that the summary provider omits link principals is proven separately at provider level by `summaries::tests::link_principal_gets_no_summary`

#### Scenario: Missing scope or disabled module

- **WHEN** a token without `core:read` searches, or one with `core:read` but without `photos:read`, or the household turned Photos off
- **THEN** the first gets `403` with `urn:stube:problem:forbidden`; the others get `200` without `photos/asset` items, because core search cannot tell this from no matches

### Requirement: Core renders search hits through search-only summaries

`SearchSource` SHALL be able to carry a summary provider that core search uses only to render that source's hits, in the shared search service and in the REST and MCP renderers. It SHALL NOT make the type resolvable by `POST /api/v1/objects/resolve`, creatable or listable as a share or share link, or renderable in activity. It is an additive module-contract change.

#### Scenario: Hit renders without a resolver

- **WHEN** a source with a summary provider and no `ObjectResolver` has a matching document the caller may access
- **THEN** the hit is returned with the provider's summary through REST and `core_search` alike

#### Scenario: Denied variant, no other surface is enabled

- **WHEN** a client calls `POST /api/v1/objects/resolve` or `core_resolve`, `POST /api/v1/shares` or `POST /api/v1/share-links` for such an object, or lists shares, links or activity
- **THEN** both resolve paths list the id as not found, creation answers `404` with `urn:stube:problem:not-found`, and listings and activity are unchanged

### Requirement: Photos summaries omit what a caller must not see

Photos SHALL contribute no `photos/asset` `ObjectResolver`. Its search summaries SHALL cover only assets that are, at query time, not trashed, `ready` and without `motion_of`, and SHALL omit the calling account's hidden assets and every asset for a link principal or accountless principal. A summary SHALL carry no folder path, location or Files identity, and its `deep_link` SHALL be `/photos/asset/{id}` with the full global asset ID.

#### Scenario: Open a photo from a trip search

- **WHEN** a member finds a shared photo and document in one trip query over REST or `core_search`
- **THEN** each result links to its own viewer and the member can read both objects
- **WHEN** the owner revokes the document and then the photo without reindexing
- **THEN** each revoked result disappears immediately from both responses, including its snippet and any facet counts, while the remaining share stays usable
- **AND** opening either revoked object returns HTTP 404 `urn:stube:problem:not-found`

#### Scenario: Hidden by the caller

- **WHEN** a member hid a matching photo and searches
- **THEN** the photo is omitted from their results; a query-less browse continues past it, and a ranked search does so only within its 200-candidate window (open decision R1)

#### Scenario: Hidden by someone else

- **WHEN** another member hid a photo and this member, who can see it, searches
- **THEN** the photo is still returned to this member

#### Scenario: Denied variant, stale document of an ineligible asset

- **WHEN** a photo became pending, failed or trashed, or was paired as a clip, and its old document is still indexed
- **THEN** it is omitted at query time and no result or thumbnail request is possible for it

### Requirement: Search discloses no count of hidden, stale or ineligible photos

Photos documents SHALL carry no facets, so no facet count over `photos/asset` exists. A `facets` request SHALL return no values for photos, and no response SHALL carry a total.

#### Scenario: Rare term of a hidden photo

- **WHEN** a rare term matches only the caller's hidden photo, through REST and `core_search`
- **THEN** the page has no items, snippet or `next_cursor` and empty `kind` and `year` facets, while another authorized account still finds the photo

#### Scenario: Query-less browse tail

- **WHEN** a query-less browse page fills and only omitted `photos/asset` documents follow
- **THEN** with #825's production group 1 on `main`, a page whose look-ahead reaches the end of the omitted documents carries `next_cursor: null`, on the prefilter and the post-filter path, as pinned by `photos_search::browse_full_page_then_empty_last_page_pins_the_open_omitted_tail_signal` (199 omitted rows follow the one visible photo, beyond the first scan batch); the exhausted-budget residual remains and is pinned, not promised, by `photos_search::browse_exhausted_budget_keeps_a_cursor_and_next_may_open_empty_or_partial_pins_the_residual_c2_case`: the cursor is kept and Next may open an empty or partial page; no stronger claim is made

#### Scenario: Ranked window

- **WHEN** a `type=photos/asset` lexical query ranks 200 hidden or stale photos before an eligible 201st
- **THEN** for a prefilter caller (a library at or below `prefilter_limit`) the eligible photo is returned, because the landed core refill (`search-ranked-refill`, on `main` at abacd347) continues past the omitted candidates; a post-filter caller, or a prefilter page beyond the landed `ranked_render_budget`, can still be empty, and then the empty state shows the one defined copy, "No photos found in these search results. If photos you expect are missing, a household owner or admin can rebuild the search index."; the positive pin is `photos_search::two_hundred_hidden_matches_hide_an_eligible_201st_until_core_refill`, separate from the browse tail

#### Scenario: Facet request

- **WHEN** a member requests `facets=kind,year` while hidden, pending and trashed photos exist
- **THEN** REST and `core_search` return no photo facet values

### Requirement: The index follows asset changes

Photos SHALL submit or remove an asset's document in the transaction that changes it (ready, rename, file trash, file restore, pair, unpair); a failure SHALL roll the change back with `search-index-failed`. A folder trash or restore moves rows only; the per-file events Files publishes for each file below it settle each asset the same way.

#### Scenario: A new photo becomes searchable

- **WHEN** derivation sets an asset `ready`
- **THEN** its document is submitted in that transaction and a later search finds it

#### Scenario: A renamed photo is found by its new name

- **WHEN** the file is renamed
- **THEN** a search for the new name finds it and a search for the old name does not

#### Scenario: Denied variant, a trashed photo leaves search

- **WHEN** a photo is moved to the trash
- **THEN** its document is removed and a search no longer returns it

#### Scenario: A clip freed by unpairing is searchable again

- **WHEN** a clip is paired (removed), its still is trashed and the pair is cleared
- **THEN** the clip is resubmitted at a higher revision and found by search, through the pair job and reindex alike

#### Scenario: A clip freed by permanent deletion is searchable again

- **WHEN** a paired clip's still is permanently deleted
- **THEN** the inline hook from `delete_file` resubmits the clip under current eligibility at a higher revision, and a later reindex keeps it

#### Scenario: Folder trash and restore

- **WHEN** a folder holding photos is trashed and later restored
- **THEN** trashed photos are hidden at query time at once and a restored row is eligible at once, but its document returns, eventually, as Files delivers an event for each file's current state (a durable job in batches of 500, resumed from a cursor), which settles the asset even when the folder restore already cleared its trash mark; the stale documents of the trashed set stay in the index and use candidate slots, yet every hit is checked against live eligibility and the caller's authorization, so nothing trashed is shown; a handler that fails retries the same event with capped backoff, and that retry is the first repair; an event skipped while Photos is disabled is lost and never retried; a household owner or admin's reindex refreshes or adds the documents of rows eligible in Photos' own state and, once it completes successfully, removes older-generation documents its source no longer yields, so a stale document can persist until a reindex completes and is then removed; it never revives a trashed row, cannot apply a Files transition Photos never received, and promises nothing about hidden rows or repaired events while Photos' own state is stale; a restored photo a writer without a hook left `pending` or `failed` is not searchable until it becomes `ready`, which is not guaranteed

#### Scenario: A photo that turns ready while its folder is trashed

- **WHEN** derivation finishes a photo whose folder is trashed, the folder is restored, and then its per-file restored event is delivered
- **THEN** derivation and the folder restore submit nothing, a reindex run before the event submits the same document the event submits, and the event submits it at the current revision

#### Scenario: Denied variant, a photo trashed on its own in a restored folder

- **WHEN** a photo trashed on its own sits in a folder that is trashed and restored
- **THEN** it stays hidden and gets no document from the folder restore, the file events or a reindex

#### Scenario: Existing library

- **WHEN** photos were ingested before this change and no household manager has reindexed
- **THEN** before the app release discovery lists `photos/asset` and, per household, an owner or admin (`core:admin`) has a completed `POST /api/v1/search/reindex` for `photos/asset` verified by its run state and a smoke search; this change runs none against a live household

#### Scenario: A deleted photo is dropped

- **WHEN** a photo's file is deleted
- **THEN** it disappears from search after core processes the shipped `dev.stube.photos.asset.deleted` event, without a Photos call

#### Scenario: Reindex rebuilds the same documents

- **WHEN** a household owner or admin (`core:admin`) reindexes `photos/asset`
- **THEN** the rebuilt documents equal those that submission produced, and a lower revision never replaces a higher one

### Requirement: Search runs only through the active account and core search

The Photos app SHALL search through the active signed-in account's `AccountSession` and core `GET /api/v1/search`, restricted to `type=photos/asset` with a non-empty trimmed query, one request in flight. It SHALL send no `mode`, so that the server decides whether photos are also found by what they show (change `photo-intelligence`). It SHALL send no request for a guest or share-link session, SHALL NOT send an empty query, and SHALL NOT use filters or facets.

#### Scenario: Submit a query

- **WHEN** a signed-in person submits a non-empty query in the search screen
- **THEN** one request is made through the active account with `type=photos/asset` and without a `mode`, and the results show only matching photos they can access

#### Scenario: Empty input

- **WHEN** the query is empty or whitespace
- **THEN** no request is made and the idle state is shown

#### Scenario: Denied variant, guest or link session

- **WHEN** the current session is a guest or share-link session
- **THEN** the app makes no search or thumbnail request and shows no retained account data

#### Scenario: More results

- **WHEN** a page returns a `next_cursor`
- **THEN** the next page is requested with that cursor as the person scrolls, and after the last page the screen ends without another request

### Requirement: Search sends a typed query after a pause

The Photos search field SHALL send what is typed 200 ms after the last edit, from two characters, never for unchanged text, one request in flight, closing a replaced one on the wire. Earlier results stay, marked as updating, until the answer replaces them in the same account, server and session; under two characters they go at once. Enter searches at once. A `429` while typing stays quiet: results stay, the latest text goes after `Retry-After`, and Enter shows it.

#### Scenario: Typing a word

- **WHEN** a member types `sunset` and stops, with results of `sun` on screen
- **THEN** one request for `sunset` is sent 200 ms later, the `sun` results stay marked as updating until its answer replaces them, and a request for `sun` still in flight is closed

#### Scenario: Wort tippen

- **WHEN** ein Mitglied `Sonne` tippt und innehält, und die Ergebnisse von `Son` sind zu sehen
- **THEN** wird 200 ms später genau eine Anfrage für `Sonne` gesendet, die alten Ergebnisse bleiben als aktualisierend markiert, und bei zu vielen Anfragen bleiben sie stumm stehen, bis die Wartezeit des Servers um ist

#### Scenario: Under two characters

- **WHEN** the field is cleared or holds one character
- **THEN** the results go at once, the request in flight is closed and nothing is sent

### Requirement: Search reports empty, denied, disabled and retryable outcomes distinctly

The search screen SHALL distinguish no matches, denied access, a disabled Photos module, a retryable failure and a rate limit, using RFC 9457 problem types and never inferring access from a status alone. It SHALL offer retry only for retryable failures.

#### Scenario: No matches

- **WHEN** the first page has no items and `GET /api/v1/household/modules` lists `photos`
- **THEN** the empty state shows exactly "No photos found in these search results. If photos you expect are missing, a household owner or admin can rebuild the search index.": the first sentence says only what was searched and the second is a neutral, conditional pointer, so the copy claims neither an empty library nor completeness, shows no total and blames and infers nothing about hidden, stale or trashed photos; a non-empty page shows no total or completeness claim; the Library bucket list is never requested

#### Scenario: Photos is disabled

- **WHEN** the first page has no items and the household modules list has no enabled `photos` item
- **THEN** the disabled state is shown and no thumbnail request is made

#### Scenario: Denied

- **WHEN** a search returns `403` with `urn:stube:problem:forbidden` or `urn:stube:problem:household-required`, or the probe returns `403` with either type
- **THEN** the results are cleared, the query text of this identity stays, the denied problem is shown and no retry repeats the forbidden request

#### Scenario: Session expired

- **WHEN** a search, the probe, a thumbnail or the preview returns `401` with `urn:stube:problem:unauthenticated`
- **THEN** the preview closes, results already shown stay with a sign-in notice and a retry the person starts, and no account is signed out; with none shown the scoped reauthentication state is shown
- **AND** when the sign-in has ended, or the phone keeps no token, the active session's results, decoded images and preview are cleared

#### Scenario: Transient failure

- **WHEN** a search, the probe, a thumbnail or the preview returns `429` with `urn:stube:problem:rate-limited` or `503` with `urn:stube:problem:unavailable`, or fails in transport
- **THEN** a retry is offered for that request only, `Retry-After` delays only that request and no other tile or request, already shown results remain, a limited asset's wait survives Back and reopening it in the same generation, and a failed request is never shown as no matches

#### Scenario: Unrecognized error

- **WHEN** a search or the probe returns any `404`, or a `403` or any status without a recognized problem `type`, or a non-JSON body
- **THEN** a generic retryable error is shown with results kept, and access is never inferred as denied, disabled or no matches from the status

#### Scenario: Invalid cursor

- **WHEN** a next page returns `400` with `urn:stube:problem:search:invalid-cursor`
- **THEN** the shown results stay, the cursor is dropped and a new search is offered without retrying the cursor

### Requirement: Stale and revoked results are cleared

The search screen SHALL clear results, decoded images, semantics and any preview, and ignore late responses, when a submitted query changes, the active account, server or session changes, or access is lost, and SHALL accept a response only while its session and generation match. A new query or access loss SHALL NOT erase the text just submitted. Everything SHALL stay in memory only.

#### Scenario: New query

- **WHEN** a second query is submitted while the first is loading
- **THEN** the first query's results and late responses never appear, and the second query's text stays in the field

#### Scenario: One asset is no longer visible

- **WHEN** a thumbnail returns `403` with `urn:stube:problem:forbidden` or `404` with `urn:stube:problem:not-found` for one result
- **THEN** only that result and its bytes are removed and it is not retried

#### Scenario: Derivative unavailable or untyped failure

- **WHEN** a thumbnail or the preview returns `404` with `urn:stube:problem:derivative-unavailable`, or a `403` or `404` without a typed problem
- **THEN** the item stays with a retry for that item only, with no fallback to `thumb` or the original

#### Scenario: Page failure keeps loaded pages

- **WHEN** a next page fails in the same generation
- **THEN** the loaded pages stay and only that page is retried with the same cursor

#### Scenario: Nothing durable

- **WHEN** the person searches, leaves the screen or closes the app
- **THEN** no query, result, thumbnail, preview or validator is written to durable storage

### Requirement: An identity switch clears the query and sends nothing

A change of active account, server or session SHALL clear the query text, pages, results, decoded images, semantics and pending requests, render or announce nothing from the old identity, and send nothing for the new identity before its own submit. Only a same-identity foreground return retains the text, and it re-runs it once from page 1 only after a successful refresh that lists `photos/asset`.

#### Scenario: Same-identity session replacement keeps the screen open and empty

- **WHEN** the session is replaced for the same account and server (a sign-in again after a 401) while Search is open
- **THEN** the Search screen stays open with the same clearing as an identity switch, replays no query, and sends the next deliberate search with the new sign-in; a different account or server removes the screen

#### Scenario: Denied variant, identity switch

- **WHEN** the active account, server or session changes, also while the app was in the background, while results, thumbnails or a query are pending
- **THEN** the query text, results, thumbnails and pending requests are cleared immediately, late responses are discarded without rendering or accessibility announcement, and no request carries the old query for the new identity

#### Scenario: Foreground return clears before it revalidates

- **WHEN** the app returns to the foreground with the same account, server and session
- **THEN** results, decoded images, semantics and any open preview are removed before the new request and stay removed if it fails, paging and scroll reset, a loading state shows with no query sent while the refresh is pending, a failed refresh shows the retryable "cannot confirm search on this server" state, and only after a successful refresh with the same identity and `photos/asset` still listed does the retained query text re-run once from the first page, with focus moving once to the results heading, deferred while a covering route is on top, under the focus rule of the capability requirement's scenarios

### Requirement: A still result opens in a single-result preview and Back returns to the results

An `image/*` result SHALL open one still in a new single-result preview that reads `preview` through the active account without a `thumb_v`, builds no timeline item, month or count, and offers Back plus local zoom and pan on the loaded image. Back SHALL return to the results with query, pages, cursor and scroll retained, focus on the opened tile and preview memory evicted. A denial SHALL remove only that asset from the retained results.

#### Scenario: Unsupported tile

- **WHEN** a result's MIME is absent or neither `image/*` nor `video/*`
- **THEN** its tile shows the thumbnail with an accessible name stating it is not available here and cannot be activated, so no preview request is made

#### Scenario: Open a video result

- **WHEN** a person opens a `video/*` result, whether or not its thumbnail loaded
- **THEN** the app asks the server for that video, then streams it as from the Library, and Back returns to the same results without a new search
- **AND** a denial removes only that result, a refused sign-in closes the video and asks to sign in again, keeping the results while the sign-in has not ended, and a return to the foreground, a new session or Photos turning off closes the video

#### Scenario: Open and return

- **WHEN** a person opens a still result and presses Back
- **THEN** the same query, pages and scroll position are shown with focus on that tile, without new search or thumbnail requests, and preview bytes are gone

#### Scenario: Late body after Back

- **WHEN** a preview body completes after Back or an identity switch
- **THEN** it is discarded without rendering, caching or accessibility announcement

#### Scenario: Denied variant, asset hidden or trashed after the search

- **WHEN** opening a result returns `404` with `urn:stube:problem:not-found` or `403` with `urn:stube:problem:forbidden`
- **THEN** only that asset is removed from the retained results across Back, with no tile, semantics or reopen action, and sibling order and cursor are preserved

### Requirement: Discovery lists registered search source kinds

`GET /.well-known/stube` SHALL add to its `search` object an optional `source_types` list of the `SearchSource` kinds registered by instance-enabled modules. The document is identical for every caller, so it cannot reflect per-household enablement, which stays on `GET /api/v1/household/modules`. Clients SHALL treat an absent member as unsupported. It extends, and does not edit, "Discovery advertises search capabilities".

#### Scenario: Source registered

- **WHEN** Photos registers its `photos/asset` source
- **THEN** discovery lists `photos/asset` under `search.source_types`

#### Scenario: Same-version server without the source

- **WHEN** a server with the same module versions registers no Photos source
- **THEN** discovery omits `photos/asset`, or the member, and a client offers no Search

#### Scenario: Identical for every caller

- **WHEN** an anonymous caller and a signed-in member of a household with Photos disabled fetch it
- **THEN** both receive the same document, and the disabled household is detected by the modules probe

### Requirement: Search follows the active server's current capability

The Photos app SHALL offer and send a Search only from the current round's own `supported` (`photos/asset` listed) for the current (origin, account), refreshed on launch, foreground, account change, confirmed switch, session replacement (reauthentication included) and manual retry. A refresh SHALL be read-only and open no prompt. A failed one, `serverIdentityChanged` included, SHALL NOT offer Search, and no availability SHALL cross accounts or origins.

#### Scenario: Server upgrade

- **WHEN** a signed-in account's server is upgraded to list `photos/asset` at an unchanged version and the app is next launched or foregrounded
- **THEN** Search appears without sign-in

#### Scenario: Downgrade or stale cache

- **WHEN** a refresh no longer lists `photos/asset` while an earlier round said supported
- **THEN** Search disappears, results clear and no search request is sent

#### Scenario: Refresh failure or other server

- **WHEN** a refresh fails, or another server or account is active
- **THEN** Search is not offered from that round, an open screen shows the retryable "cannot confirm search on this server" state, and no availability crosses servers or accounts

#### Scenario: Refresh that would change the server or OpenID link

- **WHEN** a refresh response names another normalized `public_url`, omits a `public_url` the stored document had, or has a changed, missing or cross-origin `openid-configuration` link
- **THEN** each ends the round as `serverIdentityChanged`: no prompt opens, nothing is written or switched, no OpenID metadata is fetched and Search is not offered; only a person-initiated add or confirmed switch, outside the refresh, changes the server

#### Scenario: Sign-out or confirmed switch

- **WHEN** the account signs out or a server switch is confirmed
- **THEN** Search availability is unbound and stays so until sign-in produces the new account, and no previous account's availability or Search action is shown in between

#### Scenario: Fresh cycle after an identity change

- **WHEN** the account switches, a server switch is confirmed (it unbinds, and the sign-in on the new origin binds), or the session is replaced, reauthentication included
- **THEN** the old results and query are discarded, a discovery fetch of the active server starts and reaches a terminal status, nothing is sent before, and only after success with `photos/asset` listed does a fresh user submit work, without backgrounding; the confirmed-switch fetch itself does not confirm the new identity's cycle

#### Scenario: No retry inside a failed round

- **WHEN** a round fails, `unexpectedStatus` (401, 403 or another 4xx) included
- **THEN** no timer or retry runs inside it, credentials are never resent, and only a later qualifying foreground or identity event, or a manual retry, starts a new round, subject to the per-origin `Retry-After`

#### Scenario: Manual retry after a failed refresh

- **WHEN** a person taps Retry on "cannot confirm search on this server"
- **THEN** `DiscoveryAvailability.refresh(manualRetry)` fetches discovery of the active server subject to #826's Retry-After rules, its status goes pending then terminal, bound to the current account, server, session and generation; success with `photos/asset` listed enables a user submit and starts no search, failure keeps the retryable state, and a changed identity discards the outcome and sends nothing

#### Scenario: Foreground reruns only after its own confirmed result

- **WHEN** the app returns to the foreground with a retained query on the same account, server and session
- **THEN** the rerun follows one rule: whether a foreground sends, joins, reuses or is held, and every timing rule behind it, is decided by #826's decision table (foreground column) and its tests, and none of that is copied here. The foreground rerun rule is as follows. The foreground clears first, as today. The open Search screen then acts on the latest trigger's own `DiscoveryResult`, never on the snapshot kind alone, and the reachable states are those of the "Reachable states" table in the design. A state recovers only when the result `confirms` (#826's getter: not discarded, not held, and its round ended `succeeded`, whether the caller's own, a joined or a reused round), the snapshot lists `photos/asset` for the same current identity, and the trigger's token is current; `confirms` alone is not enough, for a Retry and a later trigger alike. The gate never compares discovery generations, which only #826's coordinator does and the app reads as opaque values: it keys on the app's bind lifecycle, so each `bind` or `unbind` call invalidates the gate's token, each trigger gets a token, and the gate checks `confirms`, identity and token currency. The gate also resets on any actual loss of binding, which has two kinds of cause: an app `unbind` (sign-out, a confirmed switch), and the coordinator's own idle-and-unbound results with no app call, namely row 6 (a bind, foreground or Retry that finds the stored server missing or mismatched) and a reply-time `storedServerChanged` on a current round (a 2xx whose stored server is missing at reply time). The app's own `bind` and `unbind` calls invalidate the token; the coordinator's own loss is observed only as a `snapshots` event whose `status` is `idle`, which invalidates the token too, never from the discarded result and never through `identity == null`, a bound flag or a generation comparison. When recovery holds, a foreground reruns the retained query once from page 1 and a Retry runs nothing. A joined foreground that is still pending shows loading and sends nothing. A non-discarded result of the latest trigger that is `held` (`heldUntil` set), failed or one this change cannot classify shows "cannot confirm" with Retry. A result that `confirms` while `photos/asset` is not listed clears the results and query state, sends nothing and shows the disabled state of 7.2 with its own readable, announced reason (for example "Search isn't available on this server right now", not the household-disabled wording), without Retry, and the Library loses its Search action. This change uses #826's names `confirms`, `held` and `heldUntil` and rechecks them against #826's head before group 7 merges, together with the contract #826 must state: `status` is `idle` exactly when no identity is bound, and `snapshots` emits on every transition to `idle`, including `unbind`, a row 6 result and a reply-time `storedServerChanged` (expected as an #826 test such as `snapshot_is_idle_exactly_when_unbound_and_snapshots_emits_on_every_transition_to_idle_including_row_6`, rechecked by meaning, not by exact name); if the contract is absent, group 7 is blocked. A pending Retry never ends held: a Retry that sends and gets a 429 ends `failed(rateLimited, retryAt)`, so the snapshot is failed and the Library offers nothing. Held happens only when a trigger is stopped by a hold that already exists (#826 row 3). A held foreground and a held Retry behave alike: nothing is sent and the snapshot and confirmation stay unchanged, so the Library offer is exactly what it was before the trigger (kept only if that snapshot is a confirmed success listing `photos/asset`, and not offered otherwise, for example over `failed(rateLimited)`), the screen shows "cannot confirm" with the held time, and submit sends nothing. A held bind is different: it binds, sets `failed(rateLimited, retryAt)`, clears the confirmation and offers nothing. The gate's stored `heldUntil` is copied from the held trigger's own `DiscoveryResult.heldUntil` (never null on a held result, a held bind's own result included) or, for a sent request that ended `failed(rateLimited)` (a 429 or 503), from the snapshot's `retryAt`, which is null when the response had no usable Retry-After (#826: no hold, the next trigger sends at once); every use of `heldUntil` and `retryAt` handles null. Two kinds of result are never applied. A stale callback, the result of an older trigger or of a token that a `bind` or `unbind` invalidated, is ignored entirely: nothing reads it and nothing derives from it, whatever its kind. A `discarded` result of the latest trigger is also not applied and never sends; the screen derives a safe terminal UI from the current binding and gate, never from the discarded result and never by recovering from an earlier success: `storedServerChanged` (row 6) ends unbound (the coordinator unbinds itself with no app call, and the gate resets on the idle `snapshots` event, not because of the discarded result), so the screen leaves loading, clears its results and query state, shows the disabled state of 7.2 without Retry and with the same readable reason (and no Search action in the Library) and sends nothing, and the same holds only when the binding is actually gone (an app `unbind` such as sign-out or a confirmed switch, or the coordinator's own row-6 or reply-time `storedServerChanged` result). A joined round discarded while the app is still bound is not a gone binding: the screen reads the current snapshot and gate. Loading shows only while the current snapshot is `pending`, which #826 guarantees has a request in flight. While a Retry is pending, the screen shows loading with submit and the Retry control disabled, so no Retry is tapped while a round is in flight (a joined manual Retry is an SDK-level case that #826 covers, not a UI trigger), and a foreground can still arrive as a newer trigger. Reopening is decided by the Library's offer, which comes from the snapshot: a pending or failed snapshot offers no Search action, so Search cannot be reopened then, and only a confirmed success listing `photos/asset` offers it, which is also the unchanged snapshot under a hold. A Retry that completes while Search is closed either recovers the gate, so the Library offer returns and Search reopens into the idle state with submit enabled, with no automatic query, no discovery request on reopening and nothing of the earlier screen instance, or fails (a 429 included), so the Library offers nothing. A later foreground F2 while Search is closed and S1 pending resolves by #826's table: soon after S1's send it joins (row 2) and both get S1's result; later it sends one new request (row 7), S1 is `discarded(superseded)` and F2 is the latest token; with the stored server missing it ends unbound (row 6) with no offer. A held outcome is impossible there, since under a hold a round in flight is joined, and nothing stale is ever sent. "Cannot confirm" lives in the app's search-availability gate (a flag, the stored `heldUntil` and the trigger sequence), keyed by identity and not held by a screen instance. A foreground sets it (held or failed) or clears it (a recovering result) even while Search is closed: a foreground held while the Library is visible leaves the snapshot, and so the Library offer, as it was (offered only over a confirmed success listing `photos/asset`), and where Search is offered, opening it then shows "cannot confirm" (held, with the time) and a submit sends nothing, with no bypass, and a later foreground that recovers clears it before Search opens. Back followed by reopening Search from the Library opens straight into the gate's state with Retry in the same way, even where the SDK guard would allow a send. The gate owns the trigger sequence, not the screen: the sequence carries across Back and across foregrounds while the screen is closed, and it advances before a refresh is triggered, so a result can never belong to a sequence that did not exist yet. The screen generation (the results counter of the screen, a different counter from #826's) increments on a new query, Back or reopen and never resets the gate. An identity change (account, server or session) resets the gate and clears the results, and nothing carries over; a `bind` within the same identity resets only the gate (its flag, `heldUntil` and sequence start over, the first result after the bind decides, and the existing session rows govern whether the query and results clear); a recovering result clears the gate too, and so does a binding loss (an app `unbind` or an idle `snapshots` event), and nothing else does. The gate keeps only the flag, `heldUntil` and the sequence, never a query, results, images or page state, so nothing private survives Back (Back from the preview still retains, and Back from the screen clears). While the screen shows "cannot confirm" or the disabled state, the submit control is disabled, with disabled semantics and a readable reason, not a silent no-op; when the stored `heldUntil` is non-null (a held result always has one, a rate-limited failure only when its response carried a usable Retry-After) it shows it in a localized "Try again after <time>" sentence, with the time formatted by `MaterialLocalizations.of(context).formatTimeOfDay(TimeOfDay.fromDateTime(heldUntil.toLocal()), alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context))` (signatures checked against the installed Flutter SDK), which honors the device 12/24 h preference, so there is no fixed format string; when it is null (no usable Retry-After, or a failure that is not rate-limited) the screen shows "cannot confirm" with Retry, no time sentence, and never calls the formatter; each change of state (entering cannot confirm, held, disabled, and recovered) is announced once through a live region, and each Retry gives feedback once, so a Retry that returns the same unchanged held or failed result is announced once for that Retry, with no duplicate and no silent state; it uses the existing `ui-components` and names any missing variant instead of a one-off. Focus has one destination per case: whenever a pending foreground, bind or Retry disables or removes a focused control (a Retry control, a results tile or the scoped reauthentication action), focus moves once to the loading state's heading. A pending bind is reachable on an open screen only as a session replacement: a search 401 shows the scoped reauthentication action, activating it opens and awaits the reauthentication dialog (the covering route), the dialog pops, and the app's `_openAccount(adopted, reauthenticated: true)` binds, so while that bind is pending the scoped reauthentication action is removed (not a Retry control, since "cannot confirm" sends nothing and has no 401); an account change or a confirmed server switch clears everything first, so no focused control is carried to the new identity; on held or failed it goes to the "cannot confirm" heading, including when a results tile that had focus is removed by the clear; a foreground recovery with a retained query goes to the results heading, a manual-Retry recovery to the search field, and the disabled state to its heading. The only covering route that can be on top when a result lands is the reauthentication route (the preview is cleared before any refresh, so it cannot cover); when it is, focus and the announcements are deferred together to the current, visible instance and happen once only if that instance is still in the state they were for (for example still loading), and are dropped if the state changed by then; nothing is ever announced for a previous instance or a stale state. A manual Retry on the open screen follows the same latest-trigger result and recovery rule: a held result stays "cannot confirm", sends 0, shows the stored `heldUntil` and leaves the Library offer exactly as it was; a result that recovers enables submit and starts no search automatically; a confirmed result without `photos/asset` goes to the disabled state of 7.2; a failed or unclassifiable result stays "cannot confirm"; a `discarded` result changes nothing. The screen and the gate act only on the result of the latest applicable trigger, tracked by the gate's token: a result from an older trigger, whatever its kind, is ignored entirely, changes no state, reruns nothing, sends nothing and is never treated as a fresh confirmation. #826 completes a superseded or abandoned caller in its own turn, before any later result, so from the coordinator an older result cannot arrive after a newer one; the gate still ignores it by token, which is proven at gate level by delivering the results in either order. No send ever comes from a held, discarded, failed or earlier-token result. Search is offered only from the current round's own `confirmed` (`supported`)

#### Scenario: Held foreground over a succeeded snapshot

- **WHEN** a foreground returns to an open Search screen with a retained query, a hold from an earlier dropped 429 is still ahead and the snapshot is an unchanged confirmed success listing `photos/asset` (row 3)
- **THEN** the foreground's result is `held` with `heldUntil`, the screen shows "cannot confirm" with Retry and the held time, the query does not rerun and nothing is sent, and the Library still offers Search because the unchanged snapshot is a confirmed success

#### Scenario: Held while Search is closed

- **WHEN** a foreground's result is `held` while the Library is visible and Search is closed, over a confirmed success listing `photos/asset` (the only snapshot a held foreground leaves offered), and the person then opens Search and submits
- **THEN** the screen opens into "cannot confirm" (held, showing the local time), the submit sends nothing, and there is no bypass

#### Scenario: A foreground while Search is closed sets or clears the gate

- **WHEN** a foreground returns while Search is closed and its result is `held` or failed, or later a foreground's result recovers
- **THEN** the held or failed result sets the gate and the recovering result clears it, so Search opens into "cannot confirm" in the first case (when the Library still offers it) and into its idle state, with no automatic query, in the second

#### Scenario: A pending Retry never ends held

- **WHEN** a Retry sends and the server answers 429
- **THEN** the round ends `failed(rateLimited)` with `retryAt` when the response had a usable Retry-After, the snapshot is failed, the Library offers nothing and the screen shows "cannot confirm", with the time from `retryAt` only when it is non-null; a held result needs a hold that already existed (row 3)

#### Scenario: Submit on the cannot-confirm screen

- **WHEN** a person submits while the open Search screen shows "cannot confirm", even where the SDK guard would allow a send
- **THEN** nothing is sent and nothing is queued, the submit control is disabled with a readable reason, and the state clears only when a later result recovers

#### Scenario: A Retry stopped by an existing hold

- **WHEN** a person taps Retry on "cannot confirm" while a hold from an earlier 429 is still ahead (row 3)
- **THEN** the result is `held` exactly like a held foreground, zero requests are sent, the snapshot and confirmation are unchanged, the screen stays "cannot confirm" and shows the held result's `heldUntil`, and the Library offer is exactly what it was before the Retry

#### Scenario: A held foreground then a held Retry preserve the existing offer

- **WHEN** the snapshot is a confirmed success listing `photos/asset`, a hold from a dropped 429 is ahead, a foreground is held and the person then taps Retry, which is held too
- **THEN** both results are `held`, zero requests are sent, the Library keeps its Search action through both, the screen stays "cannot confirm" with the held time, submit is disabled and sends nothing with no bypass; over a `failed(rateLimited, retryAt)` snapshot neither offers Search and the screen still shows "cannot confirm" with the held time

#### Scenario: Rate limited without a usable Retry-After

- **WHEN** a foreground, a Retry or a bind sends and the server answers 429 or 503 with a missing or unparsable Retry-After
- **THEN** the round ends `failed(rateLimited)` with no `retryAt` and no hold, the stored `heldUntil` is null, the screen shows "cannot confirm" with Retry, no time sentence, the time formatter is never called, the Library offers nothing, and the next trigger sends at once

#### Scenario: A pending Retry shows loading with Retry disabled

- **WHEN** a Retry is pending on the open screen
- **THEN** the screen shows loading with submit and the Retry control disabled, no Retry is tapped while the round is in flight, and the Library, the only entry point, offers no Search action while it is pending

#### Scenario: A Retry that confirms while Search is closed

- **WHEN** a Retry S1 is pending, the person goes Back (the Library shows no Search action), S1 then confirms with `photos/asset` listed while Search is closed, and the person reopens Search
- **THEN** the gate has recovered, the Library offer has returned, Search opens into the idle state with submit enabled, no query runs automatically, no discovery request is made on reopening, and no query, results, pages or images of the earlier screen instance are kept

#### Scenario: A Retry that fails while Search is closed

- **WHEN** a Retry S1 completes while Search is closed and its result is failed, a 429 included
- **THEN** the snapshot is failed (`failed(rateLimited)` after a 429 or 503, with `retryAt` only when Retry-After was usable), the Library offers no Search, and the result is never held

#### Scenario: A foreground soon after S1 while Search is closed

- **WHEN** a Retry S1 is pending, the person goes Back and a foreground F2 arrives soon after S1's send (#826 row 2)
- **THEN** F2 joins S1's round and both get S1's result: `confirms` and listed returns the Library offer, failed leaves none, and `confirms` but unlisted leaves none; F2 is the latest token and nothing stale is sent

#### Scenario: A foreground long after S1 while Search is closed

- **WHEN** a Retry S1 is pending, the person goes Back and a foreground F2 arrives later than S1's join window (#826 row 7)
- **THEN** one new request is sent, S1 is `discarded(superseded)` and ignored, F2 is the latest token, and F2's result decides: `confirms` and listed returns the Library offer, failed leaves none, `confirms` but unlisted leaves none

#### Scenario: A foreground with the stored server missing while Search is closed

- **WHEN** a Retry S1 is pending, the person goes Back and a foreground F2 arrives when the stored server is missing (#826 row 6)
- **THEN** F2 and S1's callers are discarded, the app is unbound with no Library offer, and nothing is sent

#### Scenario: A result from before a bind or unbind

- **WHEN** a result belongs to a token that a `bind` or `unbind` call invalidated
- **THEN** nothing is sent or rerun from it and the screen reads the current snapshot

#### Scenario: Recovery needs the source listed

- **WHEN** a Retry or a later trigger returns a result that `confirms` on an open Search screen showing "cannot confirm"
- **THEN** the state clears only if the snapshot also lists `photos/asset` for the same current identity and the trigger's token is current; `confirms` alone does not recover it

#### Scenario: Confirmed but not listed

- **WHEN** a foreground or a Retry on the open screen returns a result that `confirms` while `photos/asset` is not listed
- **THEN** the results and query state clear, nothing is sent, the disabled state of 7.2 shows without Retry and with submit disabled and its own readable, announced reason (not the household-disabled wording), and the Library loses its Search action because the snapshot no longer lists the member

#### Scenario: A discarded latest-trigger result is not applied

- **WHEN** the latest trigger's own result is `discarded`, for any reason
- **THEN** the discarded result itself is never applied and sends nothing, and the screen derives a safe terminal UI from the current binding and gate, never from the discarded result and never by recovering from an earlier success; a gate reset that accompanies it comes only from the idle `snapshots` event, as in the next scenario

#### Scenario: A row 6 unbind resets the gate from the idle snapshots event

- **WHEN** a bind, a foreground or a Retry reaches #826 row 6, or a current round's 2xx finds the stored server missing at reply time, so the coordinator ends idle and unbound with no app `unbind` call, and a `snapshots` event with `status` `idle` is emitted
- **THEN** the gate resets on that idle event (never through `identity == null`, a bound flag or a generation comparison), not because of the result (`discarded(storedServerChanged)` for a foreground or Retry), the discarded result is never applied, the screen shows the disabled state of 7.2 with its reason and no Retry, the Library offers nothing and nothing is sent

#### Scenario: Unbound or stored server changed while loading

- **WHEN** the screen is loading and the binding is actually gone (an app `unbind` such as sign-out or a confirmed switch, or the coordinator's own row-6 or reply-time `storedServerChanged` result, which ends idle and unbound)
- **THEN** the screen leaves loading, clears its results and query state, shows the disabled state of 7.2 without Retry and with its own readable, announced reason (for example "Search isn't available on this server right now", not the household-disabled wording), the Library has no Search action, and nothing is sent

#### Scenario: A bind that lands on a hold

- **WHEN** a bind replaces a joined round (the joiner is discarded as `identityChanged`) and lands on a hold (#826 row 3), so the app is still bound with `failed(rateLimited, retryAt)`, a cleared confirmation and the bind's own `heldUntil`
- **THEN** the screen shows "cannot confirm" with Retry and the bind's held time, never the disabled state, the Library offers nothing (unlike a held foreground or Retry, which leave the snapshot unchanged), and nothing is sent

#### Scenario: Reopening Search keeps cannot confirm

- **WHEN** a person leaves the Search screen while it shows "cannot confirm" after a held foreground or Retry and reopens Search from the Library, which the unchanged confirmed snapshot still offers (pending, failed and held-bind snapshots offer none)
- **THEN** the reopened screen opens straight into "cannot confirm" with Retry and the held time and a submit sends nothing, and the gate retained only its flag, `heldUntil` and sequence, never a query, results, images or page state

#### Scenario: The screen generation never resets the gate

- **WHEN** a new query, Back or a reopen increments the screen generation while the gate holds "cannot confirm"
- **THEN** the gate is unchanged; it clears only on a recovering result, a `bind` or `unbind`, an identity change, an app `unbind` or an idle `snapshots` event

#### Scenario: An identity change resets everything

- **WHEN** the account, server or session changes while the gate holds "cannot confirm"
- **THEN** the gate resets, the results and query clear and nothing carries over to the new identity

#### Scenario: A bind within one identity resets only the gate

- **WHEN** a `bind` call for the same identity (for example a session replacement) arrives while the gate holds "cannot confirm"
- **THEN** the gate's token is invalidated, its flag, `heldUntil` and sequence start over and the first result after the bind decides; the existing session rows alone govern whether the query and results clear

#### Scenario: The gate never compares generations

- **WHEN** a result arrives after a `bind` or `unbind`
- **THEN** the gate checks `confirms`, identity and token currency, never a discovery generation, which only #826's coordinator compares

#### Scenario: The gate owns the trigger sequence

- **WHEN** foregrounds arrive while Search is closed, the screen is closed and reopened, and a Retry starts
- **THEN** the sequence carries across Back and the closed foregrounds, and each trigger advances it before its refresh starts, so no result belongs to a sequence that did not exist yet

#### Scenario: The held time has one source

- **WHEN** the gate shows a held or rate-limited time
- **THEN** it is the stored `heldUntil`, copied from the held trigger's own `DiscoveryResult.heldUntil` (non-null, a held bind's own result included) or, after a sent request that ended `failed(rateLimited)`, from the snapshot's `retryAt`, which is null without a usable Retry-After (then no time sentence is shown and the formatter is never called), formatted with `MaterialLocalizations.of(context).formatTimeOfDay(TimeOfDay.fromDateTime(heldUntil.toLocal()), alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context))` with no fixed format string

#### Scenario: Disabled submit and announcements

- **WHEN** the screen shows "cannot confirm" or the disabled state, or a state changes
- **THEN** the submit control is disabled with disabled semantics and a readable reason, each change (cannot confirm, held, disabled, recovered) is announced once through a live region, and announcements are deferred with focus to the current visible instance, applied once only if that instance is still in that state and dropped if the state changed by then, and never made for a previous instance or a stale state

#### Scenario: A repeated Retry gives feedback once

- **WHEN** a person taps Retry again and the result is the same unchanged held or failed result
- **THEN** that Retry is announced once, with no duplicate announcement and no silent state, and an identical state without a new Retry is not announced again

#### Scenario: A pending foreground moves focus to the loading heading

- **WHEN** a foreground enters loading on the open screen while focus is on a results tile (the clear removes the tile) or on the Retry control (loading disables it)
- **THEN** focus moves once to the loading state's heading in both cases, and no announcement is made for a previous instance or a stale state

#### Scenario: A pending bind moves focus to the loading heading where reachable

- **WHEN** a search 401 shows the scoped reauthentication action, the person activates it, the reauthentication dialog (the covering route) opens, is awaited and pops, and the session-replacement bind goes pending while the action had focus and is now removed; an account change or a confirmed server switch clears everything first and carries no focused control to the new identity
- **THEN** focus moves once to the loading state's heading, the same single destination as for a pending foreground or Retry; the focus move and the announcement apply only if this screen instance is current, visible and still loading, are deferred to the visible instance if a cover is still on top, and are dropped if the state changed by then

#### Scenario: Focus has one destination per case

- **WHEN** a pending foreground, bind or Retry disables or removes a focused control (the Retry control, a results tile or the scoped reauthentication action), a result is held or failed, a foreground recovers with a retained query, a Retry recovers, or the disabled state shows
- **THEN** focus moves once to the loading heading when the focused Retry, results tile or scoped reauthentication action is disabled or removed, to the "cannot confirm" heading on held or failed (also when a focused results tile is removed), to the results heading on a foreground recovery with a retained query, to the search field on a Retry recovery and to the disabled state's heading; when the reauthentication route, the only covering route that can be on top at a result, covers the screen, focus and the announcement are deferred together to the current visible instance, apply once and only if that instance is still in that state, and are dropped if the state changed by then

#### Scenario: Older trigger results are ignored by token

- **WHEN** two triggers F1 and F2 overlap and their results reach the gate in either order
- **THEN** the older trigger's result is ignored entirely and the newer applies: from #826 the superseded caller is completed first, so the order F2 then F1 occurs only at gate level, where it changes nothing, reruns nothing and sends nothing

#### Scenario: Discarded or superseded outcome

- **WHEN** a refresh call returns a `discarded` result (any reason), or completes as `superseded` for a caller that joined a superseded round, a manual retry included
- **THEN** the caller ignores its own outcome and reads the current snapshot; Search is offered only when that snapshot's current round is `confirmed` (`supported`) and lists `photos/asset`, and before any bind or while unbound nothing is offered or sent

#### Scenario: Pending or failed availability on an open Photos screen

- **WHEN** the availability is pending (a round in flight, or `unknown` after an unbind or foreground) or failed
- **THEN** the Library shows no Search and no new action in either state and clears nothing of its own content or state (the Search screen's results and query clear by their own rows), and stays visible and usable; a capability that is absent (`confirmed` without `photos/asset`) or a Library read that has not succeeded in this session means no Search action in every availability state (7.1); recovery from failed uses only the existing triggers, a later foreground or identity event, subject to `Retry-After`, and Retry exists only on an already-open Search screen

#### Scenario: Submit or resume while capability is unconfirmed

- **WHEN** a person submits, or launch, foreground or retry would resume a query, while the refresh is pending, has failed, or succeeded without `photos/asset` or for a changed identity
- **THEN** no search request is sent and nothing is queued for later; pending disables submit with loading, failure shows the retryable "cannot confirm search on this server" state, a successful manual retry confirms the cycle and re-runs no query, and no matches is never shown

#### Scenario: Rollback during a query

- **WHEN** a refresh removes support while a query is in flight
- **THEN** results are cleared, no matches is not shown, and the late response is discarded without rendering or announcement

### Requirement: Search adds no other surface or inactive control

The search screen SHALL be reached from one active, accessibly named Search action on the Photos Library destination only and SHALL show no filter, semantic mode, person, place, backup or other inactive control. The change SHALL NOT alter shared navigation, `StubeScaffold` or the existing Library and album requirements, and SHALL NOT add a REST route, MCP tool, `ParityCase` or `ParityExemption`, or a migration.

#### Scenario: Open and leave search

- **WHEN** a person activates Search in the Library and then presses Back
- **THEN** the search screen opens and the Library is shown again

#### Scenario: Search is offered only where it can be trusted

- **WHEN** the Library is not the active destination, has not read successfully in this session, or discovery does not list the `photos/asset` source (an older server at the same version included)
- **THEN** no Search action is shown and no search request is made

#### Scenario: REST and MCP agree

- **WHEN** a member runs the same lexical `photos/asset` query through `GET /api/v1/search` and `core_search`
- **THEN** both return the same asset ids in the same order for that member, and a different member receives only the assets they hold

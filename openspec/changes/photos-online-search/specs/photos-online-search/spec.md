# Spec Delta: photos-online-search

## Purpose

Defines the narrow, online-only lexical search of a signed-in member's own Photos library: a search-only hit-summary contribution in core, the Photos search source and summaries, how core search authorizes and renders them, and the Photos app's search screen from query to still preview and back. It adds no REST route, MCP tool, table or event, enables no resolver, share, link or activity behavior for assets, and leaves photos groups 16 and 17 and mobile-apps task 19.3 as they are.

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

A document SHALL hold only the title (the first non-empty line of the effective description, else the file name), the description, the file name, camera make, model and lens, English month and year words and `video` for videos. It SHALL carry no facets and SHALL NOT hold person or face data or ids, embeddings, place names, folder or file paths, coordinates, Files identity or `source`, content hashes, ratings or per-account flags.

#### Scenario: Fields outside the contract are not searchable

- **WHEN** a member searches a folder name, a place name, a person's name or a coordinate that exists only in non-indexed fields of their own photo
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
- **THEN** the response is `403` with problem type `urn:stube:problem:forbidden`, and the same token given `core:read` and `photos:read` by fixture still receives no `photos/asset` item, because the summary provider omits link principals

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

Photos SHALL contribute no `photos/asset` `ObjectResolver`. Its search summaries SHALL cover only assets that are, at query time, not trashed, `ready` and without `motion_of`, and SHALL omit the calling account's hidden assets and every asset for a link principal or accountless principal. A summary SHALL carry no folder path, location or Files identity, and its `deep_link` SHALL be `/photos`, which opens because no per-asset route exists.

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

#### Scenario: Open decision, query-less browse tail

- **WHEN** a query-less browse page fills and only omitted `photos/asset` documents follow
- **THEN** current core behavior returns a `next_cursor` and then an empty page; this is pinned (the pin follows #825's production behavior on `main`, never O5), not accepted or approved, and it blocks group 2 until one of two paths holds: path A, an affirmative O5 (the user's explicit decision that the landed #825 fix satisfies C2), evidenced by a link to that decision plus #825's named production tests passing on `main`, rechecked against its tasks before merge; or path B, the user's explicit acceptance of the C2 behavior actually on `main`, available whether O5 is negative or undecided, evidenced by a link to or quote of that acceptance, with no O5 link and no proof that a fix landed. Before #825's production group 1 (tasks 1.2 to 1.4, not the test-only 1.0 and 1.1) is on `main`, the acceptance must cover both today's within-budget signal (a cursor on a full page whose only remaining documents are omitted, then an empty page) and the exhausted-budget risk; once it is on `main`, it must cover the case (iii) residual (the cursor is kept, and Next may open empty or partial); an acceptance covering only the residual never authorizes the pre-fix behavior. The group-2 PR records which behavior applies on `main`, with its evidence (whether #825's named production tests are on `main`, rechecked against its tasks), and the matching user evidence, checked before group 2 starts and again immediately before it merges: a fix landing in between narrows the exposure and keeps the acceptance valid, while anything wider, or a mismatch, stops the work and group 2 does not merge. Landing #825 alone, or a negative or undecided O5 without path B, leaves group 2 blocked. O5 and any risk acceptance are made only by the user and never made or inferred by a reviewer, agent or lead; the group-2 PR may only link or quote an actual, explicit user decision that already exists, such as the user's own comment or message; #825 would narrow it and leaves an exhausted-budget residual (Next may open an empty or partial page), and whether that suffices is its unapproved O5, not decided here (#825 is the separate, unapproved `search-browse-tail` proposal)

#### Scenario: Open decision, ranked window

- **WHEN** a `type=photos/asset` lexical query ranks 200 hidden or stale photos before an eligible 201st
- **THEN** the eligible photo is not returned today (it is returned only once one of the 200 leaves the caller's candidates) and the empty state shows the one defined copy, "No photos found in these search results. If photos you expect are missing, a household owner or admin can rebuild the search index."; this is pinned, neither accepted nor approved, separate from the browse tail, and the separate core refill fix is unapproved and does not block group 2; it turns positive only when that fix's implementation group lands, for a prefilter caller (a library at or below `prefilter_limit`) in either landing order, and a post-filter caller or a prefilter page beyond the fix's proposed render budget can still be empty

#### Scenario: Facet request

- **WHEN** a member requests `facets=kind,year` while hidden, pending and trashed photos exist
- **THEN** REST and `core_search` return no photo facet values

### Requirement: The index follows asset changes

Photos SHALL submit or remove an asset's document in the transaction that changes it (ready, rename, trash, restore, pair, unpair); a failure SHALL roll the change back with `search-index-failed`. When a trash or restore touches more than 500 assets, the same transaction SHALL enqueue a durable `photos.search-sync` job and an enqueue failure SHALL roll it back; the job then runs asynchronously, as an explicit exception, and cannot undo the commit.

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
- **THEN** the clip is resubmitted at a higher revision and found by search, through the pair job, the bulk job and reindex alike

#### Scenario: A clip freed by permanent deletion is searchable again

- **WHEN** a paired clip's still is permanently deleted
- **THEN** the inline hook from `delete_file`, with no bulk scan, resubmits the clip under current eligibility at a higher revision, and a later reindex keeps it

#### Scenario: Bulk trash and restore

- **WHEN** a folder or file holding more than 500 photos is trashed and later restored
- **THEN** trashed photos are hidden at query time at once and restored ones return as the job's batches of at most 500 commit; if the job fails it retries from the same cursor and never undoes the restore, and a household owner or admin's reindex repairs what it left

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

The Photos app SHALL search through the active signed-in account's `AccountSession` and core `GET /api/v1/search`, restricted to `type=photos/asset` with `mode=lexical` and a non-empty trimmed query, one request in flight. It SHALL send no request for a guest or share-link session, SHALL NOT send an empty query, and SHALL NOT use semantic or hybrid mode, filters or facets.

#### Scenario: Submit a query

- **WHEN** a signed-in person submits a non-empty query in the search screen
- **THEN** one request is made through the active account with `type=photos/asset` and `mode=lexical`, and the results show only matching photos they can access

#### Scenario: Empty input

- **WHEN** the query is empty or whitespace
- **THEN** no request is made and the idle state is shown

#### Scenario: Denied variant, guest or link session

- **WHEN** the current session is a guest or share-link session
- **THEN** the app makes no search or thumbnail request and shows no retained account data

#### Scenario: More results

- **WHEN** a page returns a `next_cursor`
- **THEN** the next page is requested with that cursor as the person scrolls, and after the last page the screen ends without another request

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
- **THEN** only the active session's results, decoded images and preview are cleared, the scoped reauthentication state is shown, no retry repeats the request and no account is signed out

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

The search screen SHALL clear results, decoded images, semantics and any preview, and ignore late responses, when the query changes, the active account, server or session changes, or access is lost, and SHALL accept a response only while its session and generation match. A new query or access loss SHALL NOT erase the text just submitted. Everything SHALL stay in memory only.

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

#### Scenario: Denied variant, identity switch

- **WHEN** the active account, server or session changes, also while the app was in the background, while results, thumbnails or a query are pending
- **THEN** the query text, results, thumbnails and pending requests are cleared immediately, late responses are discarded without rendering or accessibility announcement, and no request carries the old query for the new identity

#### Scenario: Foreground return clears before it revalidates

- **WHEN** the app returns to the foreground with the same account, server and session
- **THEN** results, decoded images, semantics and any open preview are removed before the new request and stay removed if it fails, paging and scroll reset, a loading state shows with no query sent while the refresh is pending, a failed refresh shows the retryable "cannot confirm search on this server" state, and only after a successful refresh with the same identity and `photos/asset` still listed does the retained query text re-run once from the first page, with focus moving once to the results heading, deferred while a covering route is on top, under the focus rule of the capability requirement's scenarios

### Requirement: A still result opens in a single-result preview and Back returns to the results

An `image/*` result SHALL open one still in a new single-result preview that reads `preview` through the active account without a `thumb_v`, builds no timeline item, month or count, and offers only Back. Back SHALL return to the results with query, pages, cursor and scroll retained, focus on the opened tile and preview memory evicted. A denial SHALL remove only that asset from the retained results.

#### Scenario: Unsupported tile

- **WHEN** a result's MIME is `video/*`, absent or not `image/*`
- **THEN** its tile shows the thumbnail with an accessible name stating it is not available here and cannot be activated, so no preview request is made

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
- **THEN** the rerun follows one rule: whether a foreground sends, joins, reuses or is held, and every timing rule behind it, is decided by #826's decision table (foreground column) and its tests, and none of that is copied here. The foreground rerun rule is as follows. The foreground clears first, as today. The open Search screen then acts on the foreground's own `DiscoveryResult`, never on the snapshot kind alone, and a state recovers only when the result `confirms` (#826's getter: not discarded, not held, and its round ended `succeeded` in the current discovery generation, whether the caller's own, a joined or a reused round) and the snapshot lists `photos/asset` for the same current identity (origin, account, session) and discovery generation; `confirms` alone is not enough, for a Retry and a later trigger alike. When both hold, the retained query reruns once from page 1 after a foreground and nothing runs after a Retry; a joined round that is still pending shows loading and sends nothing; a non-discarded result of the latest trigger that is `held` (`heldUntil` set), failed or one this change cannot classify shows "cannot confirm" with Retry, and a held result also shows `heldUntil`; a result that `confirms` while `photos/asset` is not listed clears the results and query state, sends nothing and shows the disabled state of 7.2 with its own readable, announced reason (for example "Search isn't available on this server right now", not the household-disabled wording), not "cannot confirm" and without Retry, and the Library loses its Search action because the snapshot no longer lists the member. This change uses #826's names `confirms`, `held` and `heldUntil` and rechecks them against #826's head before group 7 merges. Two kinds of result are never applied. A stale callback, the result of an older trigger, is ignored entirely: nothing reads it and nothing derives from it, whatever its kind. A `discarded` result of the latest trigger is also not applied and never sends; the screen instead derives a safe terminal UI from the current binding and gate, never from the discarded result and never by recovering from an earlier success that is now stale: for example row 6, `storedServerChanged`, ends unbound, so the screen leaves loading, clears its results and query state, shows the disabled state of 7.2 without Retry and with the same readable reason (and no Search action in the Library) and sends nothing, and the same holds only when the app is actually unbound (sign-out or a confirmed switch; `storedServerChanged` ends unbound too). A joined round that is discarded while the app is still bound is not a gone binding: the screen reads the current snapshot and gate, so a pending rebind shows loading and a held rebind (bound, `failed(rateLimited, retryAt)`, `heldUntil`) shows "cannot confirm" with Retry and the held time, never the disabled state; loading shows only while the current snapshot is `pending`, which #826 guarantees has a request in flight. While a Retry is pending, the screen shows loading with submit and the Retry control disabled (a Retry never joins another Retry; a foreground can still arrive as a newer trigger); the reopened screen shows the same loading with Retry disabled until that Retry completes, and a Retry that completes while Search is closed leaves the gate recovered or still set, so the reopened screen shows that state immediately, with no query and no old data. A later foreground does not always supersede an in-flight round: under a Retry-After hold it is held, or it joins an in-flight round, per #826's decision table (foreground column), and in that case this change reruns the query only when the joined round's own terminal result recovers under the rule above. "Cannot confirm" lives in the app's search-availability gate, keyed by identity and the discovery generation (#826's bind generation), not in a screen instance. A foreground sets it (held or failed) or clears it (a result that recovers) even while Search is closed: a foreground held while the Library is visible leaves the Library offering Search from the unchanged snapshot, but opening Search then shows "cannot confirm" (held, with the time) and a submit sends nothing, with no bypass, and a later foreground that recovers clears it before Search opens. Back followed by reopening Search from the Library opens straight into the gate's state with Retry in the same way, even where the SDK guard would allow a send. The gate owns the trigger sequence, not the screen: the sequence carries across Back and across foregrounds while the screen is closed, and it advances before a refresh is triggered, so a result can never belong to a sequence that did not exist yet. The screen generation (the results counter of the screen, a different counter from the discovery generation) increments on a new query, Back or reopen and never resets the gate. An identity change (account, server or session) resets the gate and clears the results, and nothing carries over; a reset within the same identity, a new discovery generation from a bind, resets only the gate (its flag, `heldUntil` and sequence start over, the first result of that generation decides, and the existing session rows govern whether the query and results clear); a recovering result clears the gate too, and nothing else does. The gate keeps only the flag, `heldUntil` and the sequence, never a query, results, images or page state, so nothing private survives Back (Back from the preview still retains, and Back from the screen clears). While the screen shows "cannot confirm" or the disabled state, the submit control is disabled, with disabled semantics and a readable reason, not a silent no-op; when held it shows `heldUntil` in a localized "Try again after <time>" sentence, with the time formatted by `MaterialLocalizations.of(context).formatTimeOfDay(TimeOfDay.fromDateTime(heldUntil.toLocal()), alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context))` (signatures checked against the installed Flutter SDK), which honors the device 12/24 h preference, so there is no fixed format string; each change of state (entering cannot confirm, held, disabled, and recovered) is announced once through a live region, and each Retry gives feedback once, so a Retry that returns the same unchanged held or failed result is announced once for that Retry, with no duplicate and no silent state; focus has exactly one destination per case (a foreground recovery with a retained query goes to the results heading, a manual-Retry recovery goes to the search field, and the disabled state goes to its heading), and when a covering route such as a preview is on top at the change, focus moves once to that destination when this screen is revealed again, only if this screen instance is the current one, never over a covering route and never for a previous screen instance; it uses the existing `ui-components` and names any missing variant instead of a one-off. A manual Retry on the open screen follows the same latest-trigger result and recovery rule: a held result stays "cannot confirm", sends 0 and shows `heldUntil`; a joined round waits for that round; a result that recovers enables submit and starts no search automatically; a confirmed result without `photos/asset` goes to the disabled state of 7.2; a failed or unclassifiable result stays "cannot confirm"; a `discarded` result changes nothing; and when a pending Retry S1 is followed by Back, a reopen and a newer foreground F2 (Retry is disabled while S1 is pending), S1 is stale and ignored entirely, and F2's recovery clears the gate, runs no query and keeps no S1 query, results or pages. When a pending Retry S1 is followed by Back and a reopen with no new trigger, S1 is still the latest applicable trigger, because Back and reopen are not triggers and the gate owns the sequence across them: the reopened screen shows loading while S1 is pending and, when S1 `confirms` with `photos/asset` listed for the same identity and discovery generation, the gate recovers and the screen shows the idle search state with submit enabled, runs no query and keeps no query, results, pages or images of the earlier screen instance; in the F2 case a newer trigger makes S1 stale, while here S1 is the latest and applies. The screen and the gate act only on the result of the latest applicable trigger, the most recent foreground or Retry, tracked by the gate's sequence: a result from an older trigger, whatever its kind (a late `discarded` or `superseded` result in the same discovery generation included), changes no state, reruns nothing and sends nothing, and is never treated as a fresh confirmation; after ignoring a result the screen reads the current gate state and snapshot; only a latest-trigger result that recovers under the rule above recovers. When F2 starts while F1 is pending and F1's result arrives first, it is ignored and F2's applies; the reversed delivery order gives the same final state. No send ever comes from a held, discarded, failed or earlier-generation result. Search is offered only from the current round's own `confirmed` (`supported`)

#### Scenario: Held foreground over a succeeded snapshot

- **WHEN** a foreground returns to an open Search screen with a retained query, a Retry-After hold is ahead and the snapshot is `succeeded` from an earlier round
- **THEN** the foreground's result is `held` with `heldUntil`, the screen shows "cannot confirm" with Retry and the `heldUntil` time, the query does not rerun and nothing is sent, and the Library still offers Search because the offer is derived from the unchanged snapshot

#### Scenario: Held while Search is closed

- **WHEN** a foreground's result is `held` while the Library is visible and Search is closed, and the person then opens Search and submits
- **THEN** the screen opens into "cannot confirm" (held, showing the local time), the submit sends nothing, and there is no bypass

#### Scenario: A foreground while Search is closed sets or clears the gate

- **WHEN** a foreground returns while Search is closed and its result is `held` or failed, or later a foreground's result recovers
- **THEN** the held or failed result sets the gate and the recovering result clears it, so Search opens into "cannot confirm" in the first case and into its idle state, with no automatic query, in the second

#### Scenario: Submit on the cannot-confirm screen

- **WHEN** a person submits while the open Search screen shows "cannot confirm", even where the SDK guard would allow a send
- **THEN** nothing is sent and nothing is queued, the submit control is disabled with a readable reason, and the state clears only when a later result recovers

#### Scenario: Held manual Retry

- **WHEN** a person taps Retry on "cannot confirm" and the result is `held`
- **THEN** zero requests are sent and the screen stays "cannot confirm" and shows `heldUntil`

#### Scenario: Joined manual Retry that confirms

- **WHEN** a Retry joins an in-flight round and that round's result then `confirms` with `photos/asset` listed for the same identity
- **THEN** the screen waits while the round is pending, recovers when it confirms and enables submit, and starts no search automatically

#### Scenario: A pending Retry shows loading with Retry disabled

- **WHEN** a Retry is pending on the open screen, or the screen is reopened while it is still pending
- **THEN** the screen shows loading with submit and the Retry control disabled, a Retry never joins another Retry, and the reopened screen shows the same until that Retry completes

#### Scenario: A pending Retry, Back, reopen and a newer foreground

- **WHEN** a Retry S1 is pending, the person goes Back, reopens Search (loading, Retry disabled) and a foreground F2 arrives and succeeds with `photos/asset` listed
- **THEN** S1 is stale and ignored entirely, the gate recovers on F2, no query runs automatically, and no S1 query, results or pages are kept

#### Scenario: A Retry that completes while Search is closed

- **WHEN** a Retry S1 is pending, the person goes Back, S1 completes while Search is closed and the person then reopens Search
- **THEN** the screen shows the recovered state immediately (idle search, submit enabled) if S1 confirmed, or "cannot confirm" with Retry if it did not, with no query run and no data of the earlier screen instance

#### Scenario: A pending Retry, Back and reopen with no new trigger

- **WHEN** a Retry S1 is pending, the person goes Back, reopens Search and taps nothing, and S1's round then `confirms` with `photos/asset` listed for the same identity and discovery generation
- **THEN** S1 is still the latest applicable trigger, because Back and reopen are not triggers and the gate owns the sequence across them; the reopened screen shows loading with Retry disabled while S1 is pending, then the gate recovers and the screen shows the idle search state with submit enabled, no query runs automatically, and no query, results, pages or images of the earlier screen instance are kept; in the F2 case a newer trigger makes S1 stale, while here S1 is the latest and applies

#### Scenario: Stale discovery generation result

- **WHEN** a result belongs to an earlier discovery generation than the current snapshot
- **THEN** nothing is sent or rerun from it and the screen reads the current snapshot

#### Scenario: Recovery needs the source listed

- **WHEN** a Retry or a later trigger returns a result that `confirms` on an open Search screen showing "cannot confirm"
- **THEN** the state clears only if the snapshot also lists `photos/asset` for the same current identity (origin, account, session) and discovery generation; `confirms` alone does not recover it

#### Scenario: Confirmed but not listed

- **WHEN** a foreground or a Retry on the open screen returns a result that `confirms` while `photos/asset` is not listed
- **THEN** the results and query state clear, nothing is sent, the disabled state of 7.2 shows without Retry and with submit disabled and its own readable, announced reason (not the household-disabled wording), and the Library loses its Search action because the snapshot no longer lists the member

#### Scenario: A discarded latest-trigger result is not applied

- **WHEN** the latest trigger's own result is `discarded`, for any reason
- **THEN** it changes neither the gate nor the UI and sends nothing, and the screen derives a safe terminal UI from the current binding and gate, never from the discarded result and never by recovering from an earlier success that is now stale

#### Scenario: Unbound or stored server changed while loading

- **WHEN** the screen is loading and the app is actually unbound (sign-out, a confirmed switch, or `storedServerChanged`, which ends unbound)
- **THEN** the screen leaves loading, clears its results and query state, shows the disabled state of 7.2 without Retry and with its own readable, announced reason (for example "Search isn't available on this server right now", not the household-disabled wording), the Library has no Search action, and nothing is sent

#### Scenario: A held rebind after a discarded join

- **WHEN** a joined round is discarded and the rebind that replaced it is held, so the app is still bound with `failed(rateLimited, retryAt)` and `heldUntil`
- **THEN** the screen shows "cannot confirm" with Retry and the held time, never the disabled state, and sends nothing

#### Scenario: Reopening Search keeps cannot confirm

- **WHEN** a person leaves the Search screen while it shows "cannot confirm" and reopens Search from the Library, which the snapshot may still offer
- **THEN** the reopened screen opens straight into "cannot confirm" with Retry and a submit sends nothing, and the gate retained only its flag, `heldUntil` and sequence, never a query, results, images or page state

#### Scenario: The screen generation never resets the gate

- **WHEN** a new query, Back or a reopen increments the screen generation while the gate holds "cannot confirm"
- **THEN** the gate is unchanged; it clears only on a recovering result, a new discovery generation or an identity change

#### Scenario: An identity change resets everything

- **WHEN** the account, server or session changes while the gate holds "cannot confirm"
- **THEN** the gate resets, the results and query clear and nothing carries over to the new identity

#### Scenario: A new discovery generation within one identity resets only the gate

- **WHEN** a bind starts a new discovery generation for the same identity while the gate holds "cannot confirm"
- **THEN** the gate's flag, `heldUntil` and sequence start over and the first result of that generation decides; the existing session rows alone govern whether the query and results clear

#### Scenario: The gate owns the trigger sequence

- **WHEN** foregrounds arrive while Search is closed, the screen is closed and reopened, and a Retry starts
- **THEN** the sequence carries across Back and the closed foregrounds, and each trigger advances it before its refresh starts, so no result belongs to a sequence that did not exist yet

#### Scenario: Disabled submit, localized held time and announcements

- **WHEN** the screen shows "cannot confirm" or the disabled state, or a state changes
- **THEN** the submit control is disabled with disabled semantics and a readable reason, a held state shows `heldUntil` in a localized "Try again after <time>" sentence formatted by `MaterialLocalizations.of(context).formatTimeOfDay(TimeOfDay.fromDateTime(heldUntil.toLocal()), alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context))` (no fixed format string, the device's 12/24 h preference honored), each change (cannot confirm, held, disabled, recovered) is announced once through a live region, and focus has exactly one destination per case (results heading on a foreground recovery with a retained query, search field on a manual-Retry recovery, the state's heading for the disabled state); under a covering route such as a preview it moves once when this screen is revealed again, only if this screen instance is current, never over a covering route and never for a previous instance

#### Scenario: A repeated Retry gives feedback once

- **WHEN** a person taps Retry again and the result is the same unchanged held or failed result
- **THEN** that Retry is announced once, with no duplicate announcement and no silent state, and an identical state without a new Retry is not announced again

#### Scenario: A late result from an older trigger

- **WHEN** foreground F1 starts, a later foreground F2 starts, F2's result arrives first and recovers Search (it `confirms` and `photos/asset` is listed), and F1's result then arrives late as `discarded` or `superseded` in the same discovery generation
- **THEN** F1's result is ignored entirely: it locks nothing back into "cannot confirm", reruns no query and overwrites nothing F2 established, and the screen and the gate read the current gate state and snapshot afterwards

#### Scenario: Normal supersede order

- **WHEN** F2 starts while F1 is pending, F1's result arrives first and then F2's
- **THEN** F1's result is ignored and F2's applies under the recovery rule, with the same final state as the reversed delivery order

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

The search screen SHALL be reached from one active, accessibly named Search action on the Photos Library destination only and SHALL show no filter, semantic mode, person, place, backup or other inactive control. The change SHALL NOT alter shared navigation, `StubeScaffold` or the existing Library and album requirements, and SHALL NOT add a REST route, MCP tool, `ParityCase`, `ParityExemption` or migration.

#### Scenario: Open and leave search

- **WHEN** a person activates Search in the Library and then presses Back
- **THEN** the search screen opens and the Library is shown again

#### Scenario: Search is offered only where it can be trusted

- **WHEN** the Library is not the active destination, has not read successfully in this session, or discovery does not list the `photos/asset` source (an older server at the same version included)
- **THEN** no Search action is shown and no search request is made

#### Scenario: REST and MCP agree

- **WHEN** a member runs the same lexical `photos/asset` query through `GET /api/v1/search` and `core_search`
- **THEN** both return the same asset ids in the same order for that member, and a different member receives only the assets they hold

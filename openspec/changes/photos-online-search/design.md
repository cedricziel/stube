# Design

## Scope and what is verified

This change adds a Photos `SearchSource`, a Photos `ObjectResolver` and the submission hooks in `server/crates/stube-photos`, an account-bound search client in `clients/packages/stube_core`, and a search screen in `clients/apps/photos`. It adds no route, MCP tool, OpenAPI change, database table, migration, CloudEvent, SDK trait or contribution kind, so there is no `Module` or `ModuleCtx` change to map to WIT and no module-contract bump: it uses the shipped `Capability::Search`, `SearchSource`, `DocumentSource`, `IndexDocument` and `ObjectResolver` contracts additively.

These facts were read on `origin/main` (`d268eb8f`) and each task re-verifies the ones it relies on:

- `GET /api/v1/search` (`stube/src/search.rs`, scope `read` plus `core:read`), `core_search`, and generated `CoreApi.search(query, type, mode, limit, cursor, ...)` are shipped (search-and-activity groups 1, 7, 10, 11).
- `stube-photos` declares no `Capability::Search`, contributes no `SearchSource`, `DocumentSource` or `ObjectResolver`, and calls no `ctx.search()`. Core search renders a hit only when an `ObjectResolver` for its type returns a summary (`stube-search/src/index.rs` `resolve_summaries`, `render.rs` `render_page`); a type with no resolver yields no items.
- The `photos/asset` authorization type has `library = source->view` and `view = library | in_album->view | viewer` (`stube-photos/src/authz.rs`). Per-account `hidden`, `favourite` and `archived` live in `m_photos.asset_account_state`, not in tuples. `hidden` is read by the timeline, lookup, album listing and thumbnail paths; the API that sets it (photos 11.2c) is not shipped, so tests set it through the table.
- The thumbnail route `GET /api/photos/v1/assets/{id}/thumbnail/{variant}` checks `view`, excludes trashed assets and answers 404 to the hider of a hidden asset; its `v` query parameter is optional and only selects immutable caching.

## Dependency resolution

| Gate | Needed by this change? | Resolution |
| --- | --- | --- |
| photos 9 (geocoding, map) | No | Place columns exist but are not populated or indexed. Place-name search stays in 16.1. |
| photos 13 (albums; 13.3 link behavior) | No | Albums, `in_album` and link behavior are not read. The `library` permission excludes album-only access by construction. The album search document stays in 16.1. |
| photos 14 (intelligence hook, 14.1/14.2) | No | No `document_extras`, embedding, `EmbeddingSpace` or `PhotoIntelligence` is used. |
| photos 15 (person filter) | No | No `person=` and no person data. |
| photos 16.1 (sources, document building) | Overlaps, does not duplicate | This change ships the asset source for the shipped fields only. It does not tick 16.1 or edit its text. When 16.1 is implemented it extends `search.rs` (place names, extras, embeddings, album source) and owns any widening of `library` to `view`. Test names here differ from 16.1's named tests. |
| photos 17.1 (resolvers, surface, settings, snapshot) | Overlaps, does not duplicate | This change ships only the `photos/asset` resolver that search needs to render hits. It does not tick 17.1 or edit its text, gate or unticked state. 17.1 later extends `resolve.rs` with the other resolvers, the `ClientSurface`, settings and the snapshot source; when it lands, its test `resolve::tests::invisible_asset_in_not_found` must hold for the resolver added here. Resolver test names here differ from 17.1's. |
| photos 16.2 (facade, status) | No | The app uses core search. The resolver supplies the "drop the caller's hidden assets" behavior the facade would otherwise add. |
| photos 20 (OpenAPI and Dart client) | No | No route changes. The generated `CoreApi.search` and `PhotosApi.getAssetThumbnail` already ship. |
| photos 10.1b, 10.2d, 11, 7.x, 6.2 | No | Not read. Search reads shipped asset rows and the shipped thumbnail route. |
| mobile-apps 19.1, 19.2, 19.3 | No, and unchanged | 19.3 keeps its text, gates and unticked state. This change is a narrower, separately gated surface in the `app-photos` scope and does not satisfy 19.3. A later owner of 19.3 can reuse the client and screen. |
| mobile-apps 37/38.1, photos-online-library 1-3 | Yes, shipped | Reused unmodified: account-bound session and generation discipline, `OwnerAlbumContentsClient`, thumbnail loaders and the still preview. |
| search-and-activity 15.1 (e2e test) | No | Unticked and not a prerequisite; the search service is shipped and tested. |

The sequencing exception is capability-level. Group 1 of `tasks.md` carries it as a proposed exception that needs explicit approval on this change's PR before any implementation PR starts. If approval is not given, the groups wait for the existing gates and nothing here is implemented.

## How core search enforces visibility

Search authorizes at query time against the `SearchSource.permission`, never from the stored document.

1. `authorized_source_permissions` requires `core:read` (else 403 `forbidden`), then keeps only sources of modules that are enabled for the household and for which the token holds `<module>:read`. A disabled module or a token without `photos:read` is silently filtered out, so the query succeeds with no `photos/asset` items; it does not answer 404 or 403.
2. Candidates are authorized with `Authz::list_objects` (pre-filter, when the caller's visible set fits `prefilter_limit`) or `check_batch` (post-filter) using the source permission. Tuples are read live, so a revoked Files share or a removed `in_album` relation stops matching on the next query. There is no cached ACL on the document.
3. Each remaining hit is rendered through the type's `ObjectResolver`. A resolver that omits an id drops the hit, and browse and ranked pages continue past omissions.

Consequences for this slice:

- **Hidden per account.** Core search alone cannot honor it: the check is a tuple check and `hidden` is not a tuple. Without a resolver filter, a hider would still see their hidden photo's title. Two options exist: a Photos `GET /search` facade (16.2) that post-filters, or a resolver that omits the caller's hidden assets. The resolver is narrower (no new route, MCP tool or parity case) and is exactly the mechanism photos design D8 already prescribes for unified search. It is chosen. Because the resolver runs after authorization and uses `scope.actor()`, it filters by the calling account; other accounts are unaffected.
- **Permission `library`, not `view`.** `view` would admit album-only sharees and share-link principals. `library` is the Library surface's own rule (`source->view`), so what is searchable equals what the online Library shows, and links and album-only viewers are excluded in core's authorization step, before rendering. A share-link principal therefore receives a successful empty result for `photos/asset`, which is core's behavior for any filtered type; the app additionally never calls search for a non-account session. This is narrower than group 16's `view` and is the one decision requiring approval beyond the sequencing exception.
- **Revocation.** Revoking the caller's `source->view` (Files unshare) removes the match at the next query; a document left in the index is inert. A cached result list in the app is cleared on revalidation and on any 403/404 for an asset (see client).
- **Households.** Documents, `core.search_documents` and all `m_photos` rows are under forced RLS and every query acts in one household, so another household's assets neither match nor resolve.

## Document contract

One `IndexDocument` per eligible asset, built from `m_photos.assets`:

- `id`: `stube:photos:asset:<uuid>`; `revision`: `assets.revision`; `created_at`: `taken_at`; `updated_at`: `assets.updated_at`; `language`: unset.
- `title`: the first non-empty line of the effective description (`assets.description`, which already includes member overrides) else `file_name`, cut to 1024 bytes on a character boundary.
- `body`: the description, `file_name`, camera make, camera model and lens when present, the capture month and year as English words (`July 2026`) from `taken_local`, and `video` for videos. Nothing else.
- facets: `kind` (`photo` or `video`) and `year`.
- Excluded, each with a test: person or face data and ids; embeddings (the source declares no `EmbeddingSpace`); `place_city`, `place_region`, `place_country`; `latitude`, `longitude`, `altitude`; `folder_path` and any path; `file_id`, `space_id`, `source`, content hashes, `origin`; ratings and per-account flags; every field that `GET /assets/{id}` withholds from a caller without `library`.
- Eligibility, shared by the document builder, the reindex `DocumentSource` and the resolver in one SQL predicate: `trashed_at IS NULL AND state = 'ready' AND motion_of IS NULL`. Pending and failed assets have no extracted metadata or derivative; a clip that a still withholds is never indexed, and the resolver additionally applies the same `pair_holds!` condition the timeline uses, so a clip that stops being a partner becomes searchable again after the unpairing resubmits it. Archived assets stay searchable (photos D8). This is deliberately narrower than the timeline, which also lists pending assets.

The resolver adds, at query time: the caller's `hidden` flag (404-equivalent: omit), every asset for a share-link principal or a principal without an account, and any asset failing the eligibility predicate. A summary is `title` (as above), icon `photos`, `mime` = `media_type`, `updated_at`, `deep_link` `/photos/asset/<uuid>`, no `subtitle` and no `web_url`. It adds the contribution only; `ClientSurface`, album and snapshot resolution remain photos 17.1.

## Submission and removal

A `search::submit(tx, asset_id)` and `search::remove(tx, asset_id, revision)` pair, shaped like Music's, runs in the same transaction as the change so an indexed document never describes a state that was rolled back. Points, each verified in its task before use: derivation reaching `ready` (this also covers content updates, which reset `state` to `pending`), a rename that changes `file_name`, trash (remove), restore (submit), Live Photo pairing (remove the clip) and unpairing (submit the freed clip). Folder moves change no indexed field and need no submission. Deletion is not a Photos hook: the shipped `dev.stube.photos.asset.deleted` event is matched by core's `core.search-object-deleted`; a test proves it. A lower revision never replaces a higher one (core rule), so retried work is idempotent. Every hook runs in a job or event delivery, so a failed submission fails that unit with the retryable error code `search-index-failed` (as Music's does) and rolls back the change, instead of leaving an asset silently unindexed; no request-path problem type is added.

Existing assets are not indexed until an admin runs `POST /api/v1/search/reindex` (type `photos/asset`), which pages the `DocumentSource` with the same builder; a fresh install needs no backfill (search-and-activity design D4). The proposal PR's guide names this step.

## Client

`PhotosSearchClient` in `stube_core` wraps one `AccountSession`, the `isCurrent` predicate and the refresh generation, exactly as `PhotosLibraryClient` does. It calls `CoreApi.search` with `type=photos/asset`, `mode=lexical`, a trimmed non-empty `query` (an empty query is core's browse mode and is never sent), a fixed page size and the sealed cursor. It converts a hit's global id to the module-local UUID at the boundary (`stube:photos:asset:<uuid>` to `<uuid>`) before any thumbnail or preview path, and rejects a malformed or foreign id. It reads `thumb` and, through the existing preview, `preview` with no `v`; the server then answers `private, no-cache`, and the client persists nothing. A non-account (guest or link) session makes no request. A terminal 401 surfaces a scoped reauthentication problem without signing the account out, as the Library does.

States use RFC 9457 problems:

| Condition | Result |
| --- | --- |
| first page `200` with no items | probe once with the Library bucket-list read (same session and generation); `404 urn:stube:problem:not-found` shows **disabled**, `403 urn:stube:problem:forbidden` shows **denied**, `200` shows **no matches**. Core search cannot tell a disabled module from no matches. |
| `403 urn:stube:problem:forbidden` (missing `core:read`) or `403 urn:stube:problem:household-required` | **denied**, results cleared, no retry |
| `401 urn:stube:problem:unauthenticated` | clear this session's results, show the existing reauthentication state, no sign-out |
| `429 urn:stube:problem:rate-limited`, `503 urn:stube:problem:unavailable`, transport failure | retry for the failed request only, honoring `Retry-After`; kept results stay |
| `400 urn:stube:problem:search:invalid-cursor` | drop the cursor, keep shown results, offer a fresh search; never loop |
| `400 urn:stube:problem:validation` | shown as a problem; the field is the query |

Core caps a ranked query at 200 results; after the last page the screen simply ends. A new submitted query, an account change, access loss, sign-out, a foreground return or a manual refresh increments the generation, cancels the in-flight search and thumbnails, and clears results before any new response is accepted. A response is accepted only while its session and generation still match. Search runs on submit (no per-keystroke requests) with at most one search request in flight and at most six thumbnail requests, the Library's loader limit.

## Open a result and return

The result tile opens the existing still preview (`PhotosLibraryStillPreview`, mobile-apps 38.1, reused by photos-online-library 3.1) for exactly one still, with no original, video, share or adjacent navigation. Back returns to the retained results: the query, loaded pages, cursor and scroll position stay without refetching, and the preview's bytes and decoded images are evicted. A `403`/`404 not-found` on the preview or a thumbnail removes only that asset from the retained results across Back, for example when the asset was hidden or trashed after the search. `404 urn:stube:problem:derivative-unavailable` keeps the tile and offers retry, never falling back to `thumb` or the original. The preview takes a nullable `thumb_v`; if the shipped widget requires a non-null version, the task adds the smallest optional-version path with the existing 38.1 and 3.1 tests unchanged and green, and stops and reports otherwise.

## Entry point and no inactive controls

Search is one action in the Photos Library surface that opens the search screen as a pushed route, so Back from the screen returns to the Library. `StubeScaffold`, its destinations and `stube_ui` are not changed. The shipped `photos_library_has_no_inactive_actions` test asserts the absence of a search action; that assertion is updated in the entry-point task to expect exactly one active, named Search action and no other new control (no filters, mode switch, people or place chips).

## Data portability, rollback

Nothing new is written to disk and nothing is exported: the index is derived and rebuilt by reindex; the app keeps nothing durable (no query history, no cached results, thumbnails or preview bytes). Rollback removes the source, resolver and hooks and the app screen; the next reindex or the removal subscriber drops `photos/asset` rows, and Photos data, authorization tuples and files are untouched. There is no schema change and so no migration.

## Risks and open questions

- `library` versus `view` for the source permission (above); approval required.
- Search-and-activity cannot report a disabled module; the empty-result probe adds one request only for empty first pages.
- Archived assets are searchable and appear in results although the Library timeline hides them; this follows photos D8 and is stated in the guide.
- A clip-only viewer cannot find the clip by search although the timeline shows it as an ordinary video; this is a conservative residual.
- The submission hooks touch `derive.rs` and `ingest.rs`, which the ingestion track owns. Group 3 therefore requires coordinator sequencing with the ingestion owner before it starts, and its edits are limited to one-line calls into `search::submit` and `search::remove` at the existing state transitions, with all logic in `search.rs`; the transitions themselves are not redesigned. If the group exceeds the size target it splits at task 3.1 and 3.2.

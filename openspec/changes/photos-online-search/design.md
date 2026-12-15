# Design

## Scope and what is verified

This change adds a search-only hit-summary contribution to `stube-sdk` and core search, then a Photos `SearchSource` using it, submission hooks in `server/crates/stube-photos`, an account-bound search client in `stube_core`, and a search screen in `clients/apps/photos`. It adds no route, MCP tool, OpenAPI change, table, migration or CloudEvent. It does **not** contribute a `photos/asset` `ObjectResolver` (see "Why not a resolver").

Facts read on `origin/main` (`d268eb8f`); each task re-verifies the ones it relies on:

- `GET /api/v1/search` (`stube/src/search.rs`), `core_search` and generated `CoreApi.search` are shipped. `stube-photos` declares no `Capability::Search`, `SearchSource`, `ObjectResolver` or `ctx.search()` call. Core search renders a hit only through a summary (`stube-search/src/index.rs` `resolve_summaries`, `render.rs`), and the REST route re-resolves hits through `objects::resolve` (`stube/src/search.rs` `render_response`).
- `photos/asset`: `library = source->view`, `view = library | in_album->view | viewer` (`stube-photos/src/authz.rs`). `hidden` is per-account table state (`m_photos.asset_account_state`), not a tuple; its setter (11.2c) is unshipped, so tests write the table. The thumbnail route checks `view`, excludes trashed assets and answers 404 to a hidden asset's hider; `v` is optional (`stube-photos/src/http.rs`, `select_authorized_derivative`).

## Why not a resolver

A `photos/asset` `ObjectResolver` is one type-wide contribution, and the resolver cannot tell its caller (`resolve(ctx, scope, ids)` sees only the principal). Registering one changes every consumer:

- `POST /api/v1/objects/resolve` (`stube/src/objects.rs` `resolve_summaries`) starts returning asset summaries.
- `POST /shares` and `POST /share-links` resolve the object first and answer `not-found` without a resolver (`stube-authz/src/shares.rs:209`, `links.rs:256`), so a resolver would make assets shareable and linkable before photos 13.3 defines link behavior. Their listings skip rows that do not resolve (`shares.rs:327`, `links.rs:364`), so a resolver omitting the hider's hidden assets would hide the hider's own links; revocation does not resolve (`links.rs:394`).
- Activity rendering reaches `resolve_activity_summaries` (`feed.rs:505` to `index.rs:327`), which calls the resolver-only `resolve_summaries` (`index.rs:1052`, `ObjectResolver` lookup at 1067-1071); search rendering calls the same function (`index.rs:861`, `:919`).

There is no resolver-only separation. The narrowest correct option is a core/SDK addition, an explicit dependency (group 1): `SearchSource` may carry a search-only summary provider, `SearchSummaries`, used only to render search hits, by `stube-search` and the REST and MCP renderers: group 1 moves the two search call sites to a new search-render function and leaves `resolve_summaries`, and so activity, `objects/resolve`, shares and links, resolver-only. It is additive to the `SearchSource` contract (module-contract minor, mapping to a `search-source` WIT export beside the existing documents export; `core-foundation` D18). It names the cross-cutting concern the thin-core rule allows: a module must be able to make an object searchable without also enabling generic resolution, sharing, link and activity rendering. Photos assets are the first and, today, only consumer; this is stated honestly and needs approval. If the core addition is not approved, the slice waits for photos 13.3 and 17.1 and nothing here is implemented.

## Dependency resolution

| Gate | Needed? | Resolution |
| --- | --- | --- |
| photos 1, 2, 5, 12 | Yes, whole groups, all ticked | Group 2 carries them as a checkable `Requires:` line. |
| photos 6.2 (Live Photo pairing, `pairing_apply.rs`) | Yes, narrow, group unticked | Reads the shipped `motion_of` and pairing state; group 4 hooks into pairing. Part of the requested exception; needs sequencing with the 6.2 owner. |
| photos 7.2 (`photos.derive`, the `ready` transition in `derive.rs`) | Yes, narrow | Documents exist only for `ready` assets; group 4 hooks the transition. Part of the exception; needs sequencing with the ingestion owner. |
| photos 7.3 (thumbnail route) | Yes, narrow | Thumbnails and the preview use the shipped route. Part of the exception; its behavior is unchanged here. |
| photos 16.1, 16.2 | Overlaps, not duplicated | Not ticked or edited. 16.1 later extends the source and summaries added here (place names, extras, embeddings, album source) and owns any widening of `library` to `view`; 16.2's facade is not needed because the summary provider filters hidden assets. Test names differ from 16.1's. |
| photos 17.1 (resolvers, surface, settings, snapshot) | No overlap now | Not ticked or edited. 17.1 alone enables `photos/asset` resolution, and with it asset shares, links, listings and activity; it must not land before 13.3's link rules. When it lands, `resolve::tests::invisible_asset_in_not_found` and its link-related behavior apply to its resolver, and Photos may keep or fold the search-only provider; search then prefers the provider. |
| photos 9, 10.1b, 10.2d, 11, 13, 14, 15, 20 | No | No place names, album data, hook extras, embeddings, person data or route changes; shipped clients are reused. |
| mobile-apps 19.1-19.3 | No, unchanged | 19.3 keeps its text, gates and unticked state; this change does not satisfy it. |
| mobile-apps 37/38.1, photos-online-library 1-3, search-and-activity 1, 9, 10 | Yes, shipped | Reused unmodified; group 1 carries search-and-activity as a checkable `Requires:` line. |

The sequencing exception covers the narrow task-level prerequisites the checker cannot express (6.2, 7.2, 7.3) and the core addition. It is proposed, **not approved**, and requires approval on the PR before any implementation starts.

## How core search enforces visibility

1. `authorized_source_permissions` (`stube-search/src/scopes.rs`) requires `core:read` (else 403 `urn:stube:problem:forbidden`), then keeps only sources of household-enabled modules for which the token holds `<module>:read`. A disabled module or a token without `photos:read` is silently filtered: `200` without `photos/asset` items.
2. Candidates are authorized with `list_objects` or `check_batch` on the source permission, reading tuples live, so a revoked Files share stops matching on the next query.
3. Each authorized hit is rendered through summaries; an omitted id drops the hit and pages continue past it.

Decisions:

- **Hidden per account.** A tuple check cannot honor `hidden`; the summary provider omits the calling account's hidden assets (photos D8), and other accounts are unaffected. No Photos facade is needed.
- **Permission `library`, not `view`**, so album-only sharees and link principals are excluded in step 2. A link on a source file can still reach `library` through `source->view`, so the summary provider also omits link principals. A real link token carries only its object's `<module>:read` scope (`stube-authz/src/links.rs:799-816`, asserted `:1727`), so core answers it `403 urn:stube:problem:forbidden`; no real token holds `photos:read`, since an asset cannot be linked (`links.rs:256`). The app makes no search request for a non-account session. Narrower than group 16's `view`, and open for approval.
- **Facets and counts.** Facet counts are computed over tuple-visible documents before rendering (`index.rs` `visible_pairs`, `facets.rs` `counts`), so they would count hidden, stale and ineligible photos. Documents therefore carry **no facets**; a `facets=` request for photos returns no values. `SearchResponse` has no total. The 200-candidate window is filled before rendering, so a hider's hidden photos can shorten their own results; they disclose nothing.

## Document and summary contract

One `IndexDocument` per eligible asset: `id` `stube:photos:asset:<uuid>`, `revision` = `assets.revision`, `created_at` = `taken_at`, `updated_at` = `assets.updated_at`, no language, no embeddings, **no facets**. `title` is the first non-empty line of the effective description (`assets.description`) else `file_name`, cut to 1024 bytes on a character boundary. `body` is the description, `file_name`, camera make, model and lens when present, the capture month and year as English words (`July 2026`), and `video` for videos. Excluded, each with a test: person or face data and ids; place names, coordinates; folder or file paths; `file_id`, `space_id`, `source`, hashes, `origin`; ratings and per-account flags.

Eligibility, one SQL predicate shared by the builder, the reindex `DocumentSource` and the summary provider: `trashed_at IS NULL AND state = 'ready' AND motion_of IS NULL`. The provider applies it **at query time**, so a document left stale after an asset became pending, failed, trashed or paired is never rendered. Any asset with `motion_of` set is withheld, conservatively regardless of `pair_holds!`, so a clip is never shown to a viewer who may not see it; an ordinary-again clip reappears when unpairing resubmits it. Archived assets stay searchable (photos D8). The provider also omits the caller's hidden assets and every asset for a principal without an account or a link principal.

A summary is `title`, icon `photos`, `mime` = `media_type`, `updated_at`, no subtitle or web URL, and `deep_link` `/photos`: the Photos web bundle has no `/photos/asset/{id}` route and Photos declares no routes yet (`stube-photos/src/surface.rs`; the shell opens `/app/<module>/<path>` in the module bundle), so a per-asset link would not open. Every rendered hit therefore opens Photos; denied, hidden or withheld assets are omitted. The app opens a hit by id and does not use the link.

## Submission, removal and existing libraries

`search::submit(tx, asset_id)` and `search::remove(tx, asset_id, revision)` run in the transaction that changes the asset. Single-asset points, verified in their task: derivation reaching `ready` (also content updates, which reset `state`) and a rename. Hooks are one-line calls into `search.rs`, sequenced with the owners of `derive.rs`, `ingest.rs`, `pairing_job.rs` and the coordinator. Deletion uses the shipped `dev.stube.photos.asset.deleted` event and `core.search-object-deleted`. A failed submission fails the job or delivery with the retryable code `search-index-failed`.

**Revisions.** In `stube-search/src/index.rs`, `apply_delete` tombstones the removed revision R, and `apply` drops any later upsert at revision `<= R`, a reindex refresh included; a queued delete yields only to a higher upsert (`queue`). File and folder trash and restore already bump `assets.revision` (`ingest.rs` 576, 606), so restore always beats the removal. `pairing_apply.rs` `apply` bumps nothing: it reports `Outcome.set` (pairs written, from `rows_affected`) and `Outcome.cleared` (`RETURNING id`). An unpaired clip would be resubmitted at R and dropped, as a bulk sync or reindex would drop it. So the pairing hook, in `search.rs` inside the pair job's transaction and touching no logic of 6.2, does: for each video in `set`, `remove(id, current revision)`; for each in `cleared`, `UPDATE m_photos.assets SET revision = revision + 1 ... RETURNING id, revision`, then submit at the new revision if eligible (a delete at an equal revision wins, an upsert needs a higher one). Every sync path reads current eligibility and revision, so single, job and reindex agree.

**Bulk sync.** File and folder trash and restore are set-based `UPDATE ... RETURNING` statements; a folder event can touch thousands of assets. Up to 500 returned ids sync inline. More enqueue `photos.search-sync` with dedup key `photos.search-sync:<household>:<event id>` and a payload of only `{since, cursor}`: `since` is the trigger transaction's time and `cursor` the last asset id, so it never grows. Each batch is one transaction: it keysets `id > cursor ORDER BY id` over assets with `updated_at >= since` (the statements set `updated_at = now()`, so a later folder move cannot change the set), re-reads current eligibility and revision, submits or removes at most 500, and enqueues the continuation with the new cursor, all committed together. Rapid trash then restore leaves last state winning, because each change raises the revision. A failed batch rolls back and the platform retry re-runs it from the same cursor, idempotently; past its attempts the job fails `search-index-failed` and a reindex repairs it. Until a batch runs, query-time eligibility hides trashed assets. Whether the scan needs an index is checked in 4.2; a migration would be a spec amendment. A folder move changes no indexed field.

Photos ingested before this change have no documents, and core never reindexes on its own. **Rollout order and owners:** (1) the release owner deploys the server with the source; (2) an operator with `instance:admin` runs `POST /api/v1/search/reindex` for `photos/asset` per household with existing photos, the run reaches `completed` (`GET /api/v1/search/reindex/{id}`) and a smoke search for a known file name returns that photo; (3) only then the release owner ships the app with the Search action. No member-visible signal exposes step 2, so the app gates only on what it can read: the discovered Photos module version (`ServerInfo.modules['photos'].version`) must be at or above the version that ships the source (task 5.1 fixes it), so a server without support never offers Search. Residual: a supported server before step 2 answers empty for old photos, so the no-matches state never claims the library is empty: "No matches. If photos were added before search was enabled, ask an administrator to rebuild the search index." A member-readable readiness signal would be a further core addition, not proposed. `photos_search::reindex_run_indexes_existing_assets_without_submission` proves the mechanism on a throwaway household; this change authorizes no live reindex or release.

## Client

`PhotosSearchClient` wraps one `AccountSession`, `isCurrent` and a search-owned refresh generation, like `PhotosLibraryClient`, and touches no Library state. It calls `CoreApi.search` with `type=photos/asset`, `mode=lexical`, a trimmed non-empty query (empty is core's browse mode and never sent) and the sealed cursor, converting each global id to the local UUID at the boundary. A non-account session makes no request.

**Session safety.** `OwnerAlbumContentsClient` defaults to `endSessionOnAuthenticationFailure: true` (`owner_album_contents_client.dart:154-176`), which would sign the account out on a thumbnail or preview 401. Search builds every instance it uses, for thumbnails and for the preview, with `endSessionOnAuthenticationFailure: false` and an `onReauthenticationRequired` callback bound to the search generation, as `PhotosLibraryClient` does; the search request and probe use the same handler. A 401 never ends the session.

**Disabled versus no matches.** Core cannot tell them apart (`scopes.rs`), and the Library bucket list is neither cheap (`503 library-too-large`) nor needed. On an empty first page the client calls `CoreApi.listHouseholdModules` (`GET /api/v1/household/modules`, `core:read`, constant size; `stube/src/household_modules.rs`): a member sees only enabled modules, so a missing `photos` item is **disabled**; a present item is **no matches**; a manager's `enabled: false` is **disabled**.

**Photos scope.** `oauth_client.dart` `_scope()` requests `photos:read` only when discovery advertised Photos at sign-in, and the stored account keeps no granted scopes, so a token without it would read as no matches. Search is therefore offered only after the Library destination read successfully in this session (its loaded or empty-library state; the gateway requires `photos:read` for Photos routes, verified in 7.1); a missing scope shows the Library's denied state and no Search action. A scope narrowed after that read is accepted as residual.

Failure matrix; every row is tested by name in tasks 6.1, 7.2, 7.3 and 8.1, and the spec scenarios use the same wording.

| Condition | Search request and probe | One asset's thumbnail or preview |
| --- | --- | --- |
| `401 urn:stube:problem:unauthenticated` | generation increments; results, decoded images and any preview cleared; scoped reauthentication state; no sign-out | same, through the shared callback; no retry |
| `403` `forbidden` or `household-required` | **denied**, results cleared, no retry (a probe `403` too) | typed `forbidden`: remove only that asset, no retry; untyped 403: retry that item |
| `404` | n/a | typed `not-found`: remove only that asset; `derivative-unavailable`: keep with retry, no fallback; untyped: retry that item |
| `429 urn:stube:problem:rate-limited` | only that request waits for `Retry-After`; shown results stay; never no matches | only that asset's retry waits; other tiles and the search request go on |
| `503 urn:stube:problem:unavailable`, transport | retry offered for that request; results stay; never no matches | retry offered for that item only |
| `400 urn:stube:problem:search:invalid-cursor` | drop the cursor, keep results, offer a new search | n/a |
| stale session or generation | response or error discarded unrendered | body discarded, uncached, unannounced |

Core caps a ranked query at 200 results. A new query, account change, access loss or 401 increments the generation, cancels in-flight work and clears results; a response is accepted only while session and generation match. Search runs on submit, with one request in flight and at most six thumbnail requests. Three return cases differ:

| Event | Behavior |
| --- | --- |
| Back from the preview, same generation | **retain** query, pages, cursor and scroll; no request; focus the opened tile |
| Foreground return, or any return after a session or generation change | **clear first**: results, decoded images, semantics and any open preview are removed before the new request and stay removed if it fails; paging and scroll reset; the retained query re-runs once from page 1; focus moves once to the results heading, unless a covering route (reauthentication, dialog) is on top and keeps it |
| Page failure, same generation | keep the loaded pages; retry only the failed page with the same cursor |

## Results, preview and entry point

The search summaries carry no `PhotosTimelineBucketItem` data (no `kind`, `takenLocal`, `thumbV`, `thumbhash`, size or `hasMotion`) and no Library ownership, and the app fabricates none. A result is `{assetId, title, mime, updatedAt}`. A tile with an `image/*` MIME is a still: it shows its thumbnail and opens the preview. A `video/*`, missing or other MIME is an **unsupported** tile: thumbnail only, non-interactive, no preview request, announced as "<title>, video, not available here". Tiles have accessible names from the title, states are live regions, and Back returns focus to the opened tile, or to the results heading if it was removed.

The preview is a new single-result widget, `PhotosSearchStillPreview`, with its own lifecycle: no month, pager, count, zoom or adjacent navigation, only Back. It reads `preview` through the shared account-bound `OwnerAlbumContentsClient.getAssetThumbnail` with no version: a hit has no `thumb_v`, so no `v` is sent and the server answers `private, no-cache` (`stube-photos/src/http.rs` `thumbnail_route`: immutable caching only when `v` matches). Its rules are tested under new names: memory-only bytes and decoded images evicted on Back, denial, asset or session change and disposal; `403` or `404 not-found` removes only that asset from the retained results; `404 derivative-unavailable` keeps it with retry and no fallback; late bodies are discarded. It does not edit `PhotosLibraryStillPreview`. #814 (`photos-library-still-navigation`, unapproved) owns that file and the account-wide viewer-preview 429 hold, requirement "A rate limit holds viewer preview requests", worded the same at `67c88653` and at its head `ebebeb10`; this change depends on none of it, so a search preview's 429 waits only for search preview retries (its own deadline per account and generation), a Library viewer hold never delays search and the reverse. Eviction, denial and 401 rules are the preview's own; it also does not rely on the 3.1 per-asset deadline #814 replaces. Neither change writes the other's files. It may import the public `PhotosLibraryPreviewPaintGate` read-only; if #814 lands first and moves it, group 8 adapts, and a shared extraction is a later change.

Search is one active Search action on the Library destination only, not on Albums, pushed as a route; `StubeScaffold` and `stube_ui` are unchanged, and the shipped no-inactive-actions assertion is updated to expect that one action and no filter, mode, people or place control.

## Portability, rollback, risks

Nothing new is written to disk or exported; the index is derived and rebuilt by reindex; the client keeps nothing durable. Rollback removes the provider, source, hooks and screen; reindex or the removal subscriber drops `photos/asset` rows; Photos data and tuples are untouched. No migration.

- Open for approval: `library` versus `view`; the core addition; the sequencing exception. Archived photos are searchable. Group 4 edits `derive.rs`, `ingest.rs` and the pair job's call site in `pairing_job.rs` (`pairing_apply.rs` is read, not edited), owned by the ingestion and 6.2 tracks; it needs coordinator sequencing with both owners, one-line calls only, and splits at 4.1/4.2 if over size.

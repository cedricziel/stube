# Design

## Scope and what is verified

This change adds a search-only hit-summary contribution to `stube-sdk` and core search, then a Photos `SearchSource` using it, submission hooks in `server/crates/stube-photos`, an account-bound search client in `stube_core`, and a search screen in `clients/apps/photos`. It adds no route, MCP tool, OpenAPI change, table, migration or CloudEvent. It does **not** contribute a `photos/asset` `ObjectResolver` (see "Why not a resolver").

Facts read on `origin/main` (`d268eb8f`); each task re-verifies the ones it relies on:

- `GET /api/v1/search` (`stube/src/search.rs`, scope `read` plus `core:read`), `core_search` and generated `CoreApi.search` are shipped.
- `stube-photos` declares no `Capability::Search`, `SearchSource`, `ObjectResolver` or `ctx.search()` call. Core search renders a hit only through a summary (`stube-search/src/index.rs` `resolve_summaries`, `render.rs`), and the REST route re-resolves hits through `objects::resolve` (`stube/src/search.rs` `render_response`).
- `photos/asset`: `library = source->view`, `view = library | in_album->view | viewer` (`stube-photos/src/authz.rs`). `hidden` is per-account table state (`m_photos.asset_account_state`), not a tuple; its setter (11.2c) is unshipped, so tests write the table.
- The thumbnail route checks `view`, excludes trashed assets and answers 404 to a hidden asset's hider; `v` is optional (`stube-photos/src/http.rs`, `select_authorized_derivative`).

## Why not a resolver

A `photos/asset` `ObjectResolver` is one type-wide contribution, and the resolver cannot tell its caller (`resolve(ctx, scope, ids)` sees only the principal). Registering one changes every consumer:

- `POST /api/v1/objects/resolve` (`stube/src/objects.rs` `resolve_summaries`) starts returning asset summaries.
- `POST /shares` and `POST /share-links` resolve the object first and answer `not-found` without a resolver (`stube-authz/src/shares.rs:209`, `links.rs:256`). A resolver would make assets shareable and linkable before photos 13.3 defines link behavior.
- Share and link listings skip rows whose object does not resolve (`shares.rs:327`, `links.rs:364`), so a resolver that omits the hider's hidden assets would hide the hider's own links from listing. Revocation does not resolve (`links.rs:394`) and is unaffected.
- Activity rendering resolves through the same resolvers (`stube-search/src/feed.rs:505`).

There is no resolver-only separation. The narrowest correct option is a core/SDK addition, an explicit dependency (group 1): `SearchSource` may carry a search-only summary provider, `SearchSummaries`, used only to render search hits, by `stube-search` and the REST and MCP renderers. It is additive to the `SearchSource` contract (module-contract minor, mapping to a `search-source` WIT export beside the existing documents export; `core-foundation` D18). It names the cross-cutting concern the thin-core rule allows: a module must be able to make an object searchable without also enabling generic resolution, sharing, link and activity rendering. Photos assets are the first and, today, only consumer; this is stated honestly and needs approval. If the core addition is not approved, the slice waits for photos 13.3 and 17.1 and nothing here is implemented.

## Dependency resolution

| Gate | Needed? | Resolution |
| --- | --- | --- |
| photos 1, 2, 5, 12 | Yes, whole groups, all ticked | Group 2 carries them as a checkable `Requires:` line. |
| photos 6.2 (Live Photo pairing, `pairing_apply.rs`) | Yes, narrow, group unticked | Reads the shipped `motion_of` and pairing state; group 4 hooks into pairing. Part of the requested exception; needs sequencing with the 6.2 owner. |
| photos 7.2 (`photos.derive`, the `ready` transition in `derive.rs`) | Yes, narrow | Documents exist only for `ready` assets; group 4 hooks the transition. Part of the exception; needs sequencing with the ingestion owner. |
| photos 7.3 (thumbnail route) | Yes, narrow | Thumbnails and the preview use the shipped route. Part of the exception; its behavior is unchanged here. |
| photos 9, 13, 14, 15 | No | No place names, album data, hook extras, embeddings or person data. |
| photos 16.1 | Overlaps, not duplicated | Not ticked or edited. 16.1 later extends the source and summaries added here (place names, extras, embeddings, album source) and owns any widening of `library` to `view`. Test names differ from 16.1's. |
| photos 16.2 (facade, status) | No | Hidden filtering is supplied by the summary provider. |
| photos 17.1 (resolvers, surface, settings, snapshot) | No overlap now | Not ticked or edited. 17.1 alone enables `photos/asset` resolution, and with it asset shares, links, listings and activity; it must not land before 13.3's link rules. When it lands, `resolve::tests::invisible_asset_in_not_found` and its link-related behavior apply to its resolver, and Photos may keep or fold the search-only provider; search then prefers the provider. |
| photos 20, 10.1b, 10.2d, 11 | No | No route changes; shipped generated clients are reused. |
| mobile-apps 19.1-19.3 | No, unchanged | 19.3 keeps its text, gates and unticked state; this change does not satisfy it. |
| mobile-apps 37/38.1, photos-online-library 1-3 | Yes, shipped | Reused unmodified. |
| search-and-activity 1, 9, 10 | Yes, whole groups, ticked | Group 1 carries them as a checkable `Requires:` line. |

The sequencing exception covers the narrow task-level prerequisites the checker cannot express (6.2, 7.2, 7.3) and the core addition. It is proposed, **not approved**, and requires approval on the PR before any implementation starts.

## How core search enforces visibility

1. `authorized_source_permissions` (`stube-search/src/scopes.rs`) requires `core:read` (else 403 `urn:stube:problem:forbidden`), then keeps only sources of household-enabled modules for which the token holds `<module>:read`. A disabled module or a token without `photos:read` is silently filtered: `200` without `photos/asset` items.
2. Candidates are authorized with `list_objects` or `check_batch` on the source permission, reading tuples live, so a revoked Files share stops matching on the next query.
3. Each authorized hit is rendered through summaries; an omitted id drops the hit and pages continue past it.

Decisions:

- **Hidden per account.** A tuple check cannot honor `hidden`; the summary provider omits the calling account's hidden assets (photos D8), and other accounts are unaffected. No Photos facade is needed.
- **Permission `library`, not `view`**, so album-only sharees and link principals are excluded in step 2. A real share-link token carries only `<module>:read` scopes (`stube-authz/src/links.rs:799-816`, asserted `:1727`), never `core:read`, so core answers it `403 urn:stube:problem:forbidden` before any source is considered; the app also never calls search for a non-account session. Fixtures that mint a link with `core:read` still get no `photos/asset` item because of `library`. Narrower than group 16's `view`, and open for approval.
- **Facets and counts.** Facet counts are computed over tuple-visible documents before rendering (`index.rs` `visible_pairs`, `facets.rs` `counts`), so they would count hidden, stale and ineligible photos. Documents therefore carry **no facets**; a `facets=` request for photos returns no values. `SearchResponse` has no total. The 200-candidate window is filled before rendering, so a hider's hidden photos can shorten their own results; they disclose nothing.
- **Households.** Documents and `m_photos` rows are under forced RLS in one household per request.

## Document and summary contract

One `IndexDocument` per eligible asset: `id` `stube:photos:asset:<uuid>`, `revision` = `assets.revision`, `created_at` = `taken_at`, `updated_at` = `assets.updated_at`, no language, no embeddings, **no facets**. `title` is the first non-empty line of the effective description (`assets.description`) else `file_name`, cut to 1024 bytes on a character boundary. `body` is the description, `file_name`, camera make, model and lens when present, the capture month and year as English words (`July 2026`), and `video` for videos. Excluded, each with a test: person or face data and ids; place names, coordinates; folder or file paths; `file_id`, `space_id`, `source`, hashes, `origin`; ratings and per-account flags.

Eligibility, one SQL predicate shared by the builder, the reindex `DocumentSource` and the summary provider: `trashed_at IS NULL AND state = 'ready' AND motion_of IS NULL`. The provider applies it **at query time**, so a document left stale after an asset became pending, failed, trashed or paired is never rendered. Any asset with `motion_of` set is withheld, conservatively regardless of `pair_holds!`, so a clip is never shown to a viewer who may not see it; an ordinary-again clip reappears when unpairing resubmits it. Archived assets stay searchable (photos D8). The provider also omits the caller's hidden assets and every asset for a principal without an account or a link principal.

A summary is `title`, icon `photos`, `mime` = `media_type`, `updated_at`, no subtitle or web URL, and `deep_link` `/photos`: the Photos web bundle has no `/photos/asset/{id}` route and Photos declares no routes yet (`stube-photos/src/surface.rs`; the shell opens `/app/<module>/<path>` in the module bundle), so a per-asset link would not open. Every rendered hit therefore opens Photos; denied, hidden or withheld assets are omitted. The app opens a hit by id and does not use the link.

## Submission and removal

`search::submit(tx, asset_id)` and `search::remove(tx, asset_id, revision)` run in the transaction that changes the asset. Points, verified in their task: derivation reaching `ready` (also covering content updates, which reset `state`), a rename, trash, restore, pairing and unpairing. A folder move changes no indexed field. Deletion uses the shipped `dev.stube.photos.asset.deleted` event and `core.search-object-deleted`. A failed submission fails the job or delivery with the retryable code `search-index-failed`. Existing assets need an admin `POST /api/v1/search/reindex`. Hooks in `derive.rs`, `ingest.rs` and the pairing code are one-line calls into `search.rs`, sequenced with both owners.

## Client

`PhotosSearchClient` wraps one `AccountSession`, `isCurrent` and a refresh generation like `PhotosLibraryClient`. It calls `CoreApi.search` with `type=photos/asset`, `mode=lexical`, a trimmed non-empty query (an empty query is core's browse mode and is never sent) and the sealed cursor; converts the global id to the local UUID at the boundary; and opens `thumb` and the existing `preview` with no `v` (`private, no-cache`; nothing persisted). A non-account session makes no request; a terminal 401 surfaces a scoped reauthentication problem without sign-out.

| Condition | Result |
| --- | --- |
| first page `200`, no items | probe the Library bucket list once, same session and generation: `404 urn:stube:problem:not-found` **disabled**; `403 urn:stube:problem:forbidden` (missing `photos:read` or access) **denied**; `200` **no matches** |
| `403 urn:stube:problem:forbidden` or `urn:stube:problem:household-required` | **denied**, results cleared, no retry |
| `401 urn:stube:problem:unauthenticated` | clear this session's results, existing reauthentication state, no sign-out |
| `429 urn:stube:problem:rate-limited`, `503 urn:stube:problem:unavailable`, transport | retry the failed request, honor `Retry-After`, keep shown results |
| `400 urn:stube:problem:search:invalid-cursor` | drop the cursor, keep results, offer a new search |

Core caps a ranked query at 200 results. A new query, account change, access loss, foreground return or refresh increments the generation, cancels in-flight work and clears results before a response is accepted (session and generation must match). Search runs on submit, with one request in flight and at most six thumbnail requests.

## Open a result and return; entry point

A tile opens the existing `PhotosLibraryStillPreview` (38.1, reused by photos-online-library 3.1) for one still: no original, video, share or adjacent navigation. Back restores the query, pages, cursor and scroll without refetching and evicts preview bytes and decoded images. A `403` or `404 not-found` on preview or thumbnail removes only that asset across Back; `404 derivative-unavailable` keeps it with retry and no fallback. If the preview requires a non-null `thumb_v`, the task adds the smallest optional-version path with the 38.1 and 3.1 tests unchanged, and otherwise stops and reports. Search is one active Search action in the Library, pushed as a route; `StubeScaffold` and `stube_ui` are unchanged, and the shipped no-inactive-actions assertion is updated to expect that one action and no filter, mode, people or place control.

## Portability, rollback, risks

Nothing new is written to disk or exported; the index is derived and rebuilt by reindex; the client keeps nothing durable. Rollback removes the provider, source, hooks and screen; reindex or the removal subscriber drops `photos/asset` rows; Photos data and tuples are untouched. No migration.

- Open for approval: `library` versus `view`; the core addition; the sequencing exception.
- Core search cannot report a disabled module; the empty-first-page probe adds one request only then.
- Archived photos are searchable; an ordinary video whose `motion_of` is stale stays withheld until re-planned.
- Group 4 edits `derive.rs`, `ingest.rs` and the pairing code owned by other tracks; it needs coordinator sequencing with the 6.2 and ingestion owners, one-line calls only, and splits at 4.1/4.2 if over size.

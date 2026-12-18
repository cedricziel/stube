# Proposal

## Why

A signed-in person cannot find a photo in the Photos app by typing. Core search is shipped (`GET /api/v1/search`, `core_search`, the generated Dart `CoreApi.search`), but Photos contributes no `SearchSource`, so core search returns no `photos/asset` result today. Core also renders a hit only through a summary, and the only summary path is a type-wide `ObjectResolver`, which would additionally enable generic resolution, asset shares and links, their listings and activity rendering.

The planned route to Photos search is photos group 16 ("Search source, facade and status"), whose resolver prerequisite is photos task 17.1, and mobile-apps task 19.3 ("Search screen through core search restricted to `photos/asset`"). Both are gated behind unfinished work this outcome does not need: place names (photos group 9), the intelligence hook (14), the person filter (15), the OpenAPI/Dart client group (20) and the timeline screen (19.1, 19.2). This change defines the smallest independently usable slice that lets a person search their own photos, open a result in a new single-result still preview (not the Library viewer) and return to the results with Back, online only. It needs one small additive core/SDK extension (search-only hit summaries) so that nothing but search is enabled, and it leaves group 16, task 17.1, task 19.3 and every other existing requirement and gate untouched.

## What Changes

- Add a Photos lexical `SearchSource` for `photos/asset` built only from metadata that has already shipped: the effective description, file name, camera make, model and lens, capture month and year words and `video`, with no facets. It carries no person or face data, embedding, place name, folder or file path, `source`, coordinate or Files identity. Its permission is `library`, so only a member who holds the asset through its source file can match it; album-only sharees and share-link principals never do.
- Add a search-only hit-summary provider to `SearchSource` in `stube-sdk` and core search (additive, group 1), and a Photos implementation. At query time it omits an asset the caller hid, trashed, not `ready`, any asset with `motion_of` set, and every asset for a link principal. This is how per-account `hidden` is honored, because hidden is account state, not an authorization tuple. Photos contributes no `ObjectResolver`.
- Submit and remove the asset's search document in the transaction that changes it (derivation reaches `ready`, rename, trash, restore, Live Photo pairing and unpairing). Deletion relies on the shipped `dev.stube.photos.asset.deleted` event and core's `core.search-object-deleted` subscriber.
- Add an account-bound `stube_core` search client over the `CoreApi.search` request restricted to `photos/asset` in `lexical` mode, with the Library facade's session and refresh-generation discipline, and an optional-version `thumb` read for results.
- Add a Photos app search screen reached from the Library: query entry, a result grid, distinct empty, denied, disabled, retryable and rate-limited states, stale-result discard on account change, access loss and revalidation, opening one result in a new single-result still preview, and Back returning to the results with the query and scroll position retained.
- Record unchecked, independently reviewable task groups, a documented dependency resolution for every existing gate, a capability-level sequencing exception, the two core additions (search-only summaries; discovery `search.source_types`) and the `library` permission, each requiring approval, and a guide with synthetic captures.

## Capabilities

### New Capabilities

- `photos-online-search`: authorized, online-only lexical search of a signed-in member's own Photos library, from query to still preview and back.

### Modified Capabilities

- None. Photos groups 16 and 17, photos `photo-search`, mobile-apps task 19.3 and `photos-online-library` keep their text, gates and ticks. Group 16.1 later extends the source this change adds, and task 17.1 alone later enables `photos/asset` resolution, sharing and links (place names, intelligence extras, embeddings, the album source, and a possible widening of the permission to `view`); group 16.2 later adds the Photos facade.

## Impact

- Owner: the `photos` module for the source, summaries and submission hooks; the Photos app and `stube_core` for the client. Core additions (each needs approval, plus the browse-tail decision C2, resolved: #825's production group 1 is on `main`, and the exhausted-budget residual (the cursor is kept and Next may open empty or partial) is accepted and recorded in design (Decision); the ranked-refill fix R1 is on `main` too (`search-ranked-refill`, #817, abacd347), prefilter path only (design R1)): the discovery `search.source_types` list (task 1.3), which lets clients detect supported search types for any module and extends `specs/search/spec.md:375-377` of search-and-activity without editing it; and search-only hit summaries in `stube-sdk`, `stube-search` and the REST/MCP renderers, serving the cross-cutting concern of making an object searchable without enabling resolution, sharing, links or activity; Photos assets are its first consumer. Module contract: additive minor. Open decision O6 is decided: option A, no Photos bulk job, table or migration (design, Set sync).
- REST: no endpoint is added or changed. The app calls `GET /api/v1/search?type=photos/asset&mode=lexical` and the existing `GET /api/photos/v1/assets/{id}/thumbnail/{variant}`. The one OpenAPI change is the optional discovery `search.source_types` member (task 1.3), regenerated with `make api-client`. MCP: no tool or resource is added or changed. `core_search` already returns the same hits through the same service; parity is shown by integration tests, with no new `ParityCase` and no `ParityExemption`.
- Data/schema: no CloudEvent, table or migration (Photos migration `0010` is #922's `trashed_by_folder` marker). The search index is derived data in core's `core.search_documents`, rebuilt by an admin `POST /api/v1/search/reindex`. The client keeps results, thumbnails and preview bytes in memory only.
- Non-goals: offline or cached search, backup, ingestion changes, Files changes, viewer changes, shared navigation or `StubeScaffold` changes, semantic or hybrid search, embeddings, the person filter, place or map search, album search, filters or facets, a web UI, the Photos `GET /search` facade and `GET /status`.

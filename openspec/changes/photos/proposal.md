# Proposal

## Why

Photos is an MVP must-have: family and friends want a timeline of everything their phones and cameras took, albums they can share with each other and with people outside the household, a map, and people (faces) and semantic search, which photo-intelligence fills in. Files is the source of truth for bytes (brief decision 2), so Photos must build its library from Files events, never store originals, and still keep everything a user adds (descriptions, dates, places, people, favourites, albums) readable without Stube, as XMP sidecars and plain folders.

## What Changes

A new feature **module** `photos` (crate `server/crates/stube-photos`, `kind = "module"`, commit scope `photos`), built only on the public SDK. It is not a core addition. Capabilities: `db, blobs, search, activity, jobs, events, mcp, authz, scratch`, plus `content_reads: ["files/file"]`.

- **Library from Files.** A `backfill: true` subscriber on `dev.stube.files.file.*` (and the folder events that move or remove subtrees) creates one `photos/asset` per image or video file, including files on external read-only mounts (their content is not read yet, #2824), and pairs Live Photo videos and XMP sidecar files with their image. Originals are read through Files' object-content service (`read` in jobs, `read_for` with the asset as `via` in requests), never copied.
- **Metadata.** EXIF (incl. HEIC/AVIF/RAW containers), embedded XMP, XMP sidecar files (`IMG_1.JPG.xmp` and `IMG_1.xmp`), and video container metadata (QuickTime/ISO BMFF, Matroska) give capture time with time zone, GPS, dimensions, orientation, camera and lens, duration and description. User edits are stored as overrides and written as a Stube XMP sidecar blob whose path hint sits next to the original (portability principle).
- **Derivatives.** `thumb` (WebP, 512 px box) and `preview` (JPEG, 1920 px box; optional AVIF/WebP variants) for photos and video poster frames, and a ThumbHash placeholder, all as derived blobs owned by Photos and purged with it. HEIC, AVIF, WebP, JPEG, PNG, TIFF, GIF and common camera RAW previews are input formats. Decoding runs in a sandboxed child process (libvips, ffmpeg) with time, memory and pixel limits.
- **Timeline.** Month buckets with counts and per-bucket ETags for the scrubber and for client sync, bucket contents with aspect ratios and ThumbHashes for fast scrolling, and a keyset-paginated asset listing with filters; views `timeline`, `favourites`, `archive` and `hidden` (assets whose file is in Files' trash disappear until restored).
- **Per-account state.** Favourite, archive and hide per account; the hidden view needs recent authentication.
- **Albums.** Manual albums with owner, editors and viewers, shared with members, groups, the whole household or share links (through authorization's share endpoints), with per-album link options (download originals, show location). Single photos are shared by link too (`viewer` with `core/link` on the asset, location stripped).
- **Map.** Server-side clusters over a bounding box and zoom, offline reverse geocoding from a GeoNames extract fetched by distribution's geo-data one-shot (decision: offline, in scope), and a basemap that works offline with an optional admin-configured tile source.
- **People surfaces.** The people UI on photo-intelligence's `/persons` API, the route `/photos/person/{id}`, the `person=` filter, MWG face regions in sidecars and export, and the household settings `face_recognition` and `semantic_search`. Persons and faces (data, type, API, tools, events, opt-out purge) are photo-intelligence's (reconciliation F2).
- **Intelligence hook.** A Rust extension point inside the photos crate (`PhotoIntelligence`) that photo-intelligence implements: `preview_ready()` in Photos' transaction, search-document extras, named regions, the person filter and the `intelligence` section of `GET /status`. It is the only coupling between the two changes. Photos defines no ML.
- **Search.** A `SearchSource` for `photos/asset` and `photos/album` (place names, camera, description, facets, no person data; embeddings when photo-intelligence supplies them) and a Photos search endpoint that is a thin facade over core search returning timeline-ready items.
- **Activity, events, export.** Album activities; CloudEvents for assets and albums (album shares are notified by the core); a `SnapshotSource` for assets; an `Exporter` writing albums as folders with XMP sidecars and a JSON Lines library file.
- **Web UI.** The module's web bundle (Svelte 5, client-architecture contract): timeline with month scrubber, viewer, albums, map, people, search, public shared-album view; mobile collapse.
- **Mobile API.** What the Flutter Photos app needs: content-hash lookup to mark backed-up items (backup itself goes through Files' resumable upload into `Photos/<device name>/`), bucket sync with ETags, derivatives with immutable caching, and the same album, people and map endpoints.

### REST endpoints (all under `/api/photos/v1`)

- Assets: `GET /assets`, `GET /assets/{id}`, `PATCH /assets/{id}`, `POST /assets/state`, `POST /assets/lookup` (BLAKE3), `GET /assets/by-file/{file_id}`, `POST /assets/{id}/reprocess`, `GET /assets/{id}/thumbnail/{variant}`, `GET /assets/{id}/original`, `GET /assets/{id}/motion`
- Timeline: `GET /timeline/buckets`, `GET /timeline/buckets/{key}`
- Map: `GET /map/clusters`, `GET /map/config`, `GET /map/basemap`
- Albums: `GET /albums`, `POST /albums`, `GET /albums/{id}`, `PATCH /albums/{id}`, `DELETE /albums/{id}`, `GET /albums/{id}/assets`, `POST /albums/{id}/assets`, `POST /albums/{id}/assets/remove`
- Search and status: `GET /search`, `GET /status`

### MCP tools and resources

Tools `photos_list_assets`, `photos_get_asset`, `photos_update_asset`, `photos_set_state`, `photos_lookup`, `photos_reprocess`, `photos_timeline`, `photos_timeline_bucket`, `photos_map_clusters`, `photos_list_albums`, `photos_get_album`, `photos_create_album`, `photos_update_album`, `photos_delete_album`, `photos_list_album_assets`, `photos_add_to_album`, `photos_remove_from_album`, `photos_search`, `photos_status`. Resources: `photos/asset` (preview image) and `photos/album` (JSON). REST-only with stated reasons: binary streams (`thumbnail`, `original`, `motion`, `basemap`; the asset resource carries the preview), `map/config`, `by-file` (a UI routing helper). Person and face tools are photo-intelligence's.

## Standards

- XMP (ISO 16684-1) for sidecars, with the Metadata Working Group 2.0 region schema for faces; EXIF 3.0 (CIPA DC-008) for embedded metadata; ISO/IEC 14496-12 (ISO BMFF/QuickTime) and Matroska for video metadata.
- RFC 9457 problem details, RFC 9110 conditional requests and range requests, draft-ietf-httpapi-idempotency-key-header, CloudEvents 1.0, W3C Activity Streams 2.0 (via the core activity service).
- Image formats: JPEG, WebP (RFC 9649), AVIF (AV1 Image File Format), HEIF (ISO/IEC 23008-12) as input.
- GeoJSON (RFC 7946) for the offline basemap; GeoNames data (CC BY 4.0) for reverse geocoding. No standard exists for timeline bucket APIs; it follows Stube's REST conventions.

## Non-Goals

- Storing or uploading originals in Photos; the phone backup protocol (Files' resumable upload; the app is `mobile-apps`).
- Writing sidecars into the user's Files tree or into external mounts (needs a cross-module write path; Stube sidecars live in Photos' blob space and in exports).
- Editing pixels (crop, rotate, filters), video transcoding or adaptive streaming; browsers that cannot play a video's codec download it instead.
- ML models, the ML worker, face detection and clustering algorithms, embeddings (photo-intelligence).
- Smart albums, memories, duplicate detection, burst stacking, tags/keywords editing, ratings beyond the favourite mapping.
- Compatibility layers for other photo servers' APIs (Immich, PhotoPrism, Google Photos import); none ships here.
- Online reverse geocoding and any map tile service operated by Stube.

## Capabilities

### New Capabilities

- `photo-library`: ingestion from Files events with backfill and external mounts, asset lifecycle, metadata extraction and precedence, XMP sidecars, asset reads and edits, per-account state, originals, content-hash lookup, events, object resolution, export.
- `photo-derivatives`: thumbnails, previews, poster frames, ThumbHash, formats and negotiation, sandboxed decoding, caching, failure states.
- `photo-timeline`: month buckets, bucket contents, ETag sync, keyset listing and filters, view semantics.
- `photo-map`: GPS clusters, offline reverse geocoding, map configuration and basemap.
- `photo-albums`: album CRUD, membership, sharing roles and share-link behaviour (albums and single assets), activity and events.
- `photo-people`: the person filter, MWG face export, face settings and the intelligence hook's person surfaces (data and API owned by photo-intelligence).
- `photo-search`: search source documents, the Photos search facade, and the semantic half of the intelligence hook.
- `photos-web-ui`: the Photos web module behaviour on the client-architecture contract.

### Modified Capabilities

None (no main specs exist yet). The design states amendments to core-foundation's Photos walkthrough.

## Dependencies

Requires the eight core changes and, from other MVP changes (checked `Requires:` lines in tasks.md): `files` (content service incl. `read_for`, events and snapshots, `files/file` type, the core amendment for job/event-scope writes, household purge), `music` groups 1–2 (`scratch`), `client-architecture` (module contract, drag and drop, public share page), `distribution` group 11 (runtime packages) for sandboxed decoding, and distribution group 12 (geo data fetch) for offline geocoding and the map. `photo-intelligence` implements the hook and owns persons and faces. `mobile-apps` consumes the API. Details in design.md "Cross-change needs", reconciled with `docs/mvp-reconciliation.md`.

## Impact

- New crate `server/crates/stube-photos` (Cargo feature `photos` in the `stube` binary), schema `m_photos`, web bundle `server/crates/stube-photos/web/`.
- OpenAPI grows by the endpoints above; the Dart client is regenerated for the Photos app.
- Container image needs `vips` (with libheif, libde265, libavif, libwebp) and `ffmpeg`/`ffprobe`.

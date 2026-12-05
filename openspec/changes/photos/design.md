# Design

## Context

Photos is the second feature module after Files. It relies on the core contract (core-foundation D1–D18), the gateway's `RouteSpec`, idempotency and sealed cursors (api-gateway), principals and link tokens (identity), `AuthzTypeDef`, sharing and share links (authorization), `JobKind`, `EventSubscriber { backfill: true }` and `SnapshotSource` delivery (jobs-and-events), `ToolSpec`/`ResourceSpec` and parity (mcp-host), `Blobs::put/reference/read/release` (blob-storage), and `Search`, `SearchSource`, `QueryEmbedder` and `Activity` (search-and-activity). Requirements live in `specs/`; motivation in proposal.md.

The MVP brief fixes: object types `photos/asset`, `photos/album`, `photos/person`; events `dev.stube.photos.<type>.<verb>`; Files owns bytes and the Photos app backs up into Files under `Photos/<device name>/`; derived data is owned by the deriving module; external mounts emit the same `files.file.*` events; faces are opt-in per household and deletable; embeddings are derived data. Other MVP changes are written in parallel; what this change needs from them is listed under "Cross-change needs" and nowhere assumed in more detail.

## Goals / Non-Goals

**Goals:**

- A household of 4 accounts with 100 000 assets on a small machine: timeline bucket list under 150 ms p95 warm, bucket contents under 100 ms p95, smooth scrubbing through 20 years without loading every asset.
- Nothing the user adds is locked into the database: every edit reaches an XMP sidecar and the export archive.
- One authorization model shared by REST, MCP, search, activity, share links and the web UI.
- The intelligence boundary is narrow enough that photo-intelligence can be written in parallel without touching Photos' tables except through the store API.

**Non-Goals:** see proposal.md.

## Decisions

### D1. Module shape

```rust
Manifest::new("photos", env!("CARGO_PKG_VERSION"))
    .contract("^1")
    .capabilities(&[Db, Blobs, Search, Activity, Jobs, Events, Mcp, Authz, Scratch])
    .default_enabled(true)
    .secret_keys(&[])
```

- No `requires`: Photos learns about files from events (walkthrough). Startup still fails closed when the `files` module's `SnapshotSource` for `dev.stube.files.file` is missing (core-foundation D3 validator), so the instance must compile Files in.
- Crate layout: `stube-photos/src/{lib.rs, config.rs, authz.rs, ingest/, meta/ (exif, xmp, video, time), derive/ (sandbox, variants, thumbhash), geo/, timeline.rs, albums.rs, people.rs, intelligence.rs, search.rs, http/, mcp.rs, export.rs, events.rs}`, `migrations/`, `web/` (Svelte 5 bundle, built by Vite and embedded with `include_bytes!` through the client-architecture build step).
- Pure helper crates (`kind = "helper"`): `stube-xmp` (XMP sidecar read/write, MWG regions; no I/O beyond `&[u8]`) so Files or a future importer can reuse it. EXIF and container parsing use `nom-exif` (pure Rust, header-only reads). Pixel work is never done in-process (D6).
- `scratch` (core-foundation R66, reserved) is needed for video poster frames and HEIC/RAW decoding, which need seekable files. Until a provider exists the module cannot start (fails closed, D2 of core-foundation); see Cross-change needs.

### D2. Reading originals

The walkthrough planned `Blobs::reference(…, Grant::Via(file))` so Photos could `Blobs::read` the file's blob. That does not work for this change:

1. `Grant::Via` needs a `Principal` with `view` on the file; event deliveries and jobs run as `Actor::Event`/`Actor::Job` without one.
2. A Photos reference would keep the original's bytes alive after the user deletes the file in Files (Files is the source of truth).
3. External-mount files have no blob at all (brief decision 3).

Photos therefore reads originals through an **object-content service** that Files provides (Cross-change need N1). The shape Photos codes against:

```rust
// stube-sdk (additive, minor contract bump); owned by whichever change lands it (requested from `files`)
pub trait Content: Send + Sync {
    /// Read the bytes of `object` (e.g. a files/file). Allowed when the calling module holds an
    /// EventSubscriber whose patterns match the object's event type with `reads_content: true`.
    /// The caller authorizes its own principal before serving bytes to a user.
    fn open<'a>(&'a self, scope: &'a TxScope, object: &'a GlobalId, range: ByteRange)
        -> BoxFuture<'a, Result<ContentRead, ContentError>>;
}
pub struct ContentRead { pub size: u64, pub media_type: Option<String>, pub version: String, pub range: Range<u64>, pub body: ByteStream }
pub enum ContentError { NotFound, Unavailable { retry_after: Duration } /* mount offline */, RangeNotSatisfiable { size: u64 }, Changed /* version moved under the read */ }
```

WIT: `interface content { open: func(scope: borrow<tx-scope>, object: string, range: byte-range) -> result<content-read, content-error>; }` with `body` as `wasi:io/streams.input-stream`, like blob-storage's mapping. The grant is declared data (the subscriber flag), so an instance admin can see which modules read which content, and a module cannot read objects it was never told about.

Photos keeps the file's `version` (Files' content version from event data) per asset; a `Changed` error or a newer version in an event triggers re-extraction.

### D3. Ingestion

Subscriber `photos.files` (household scope, `backfill: true`, `reads_content: true`), patterns `dev.stube.files.file.*` and `dev.stube.files.folder.*`. The handler runs in the delivery `HouseholdTx` and only writes rows and enqueues jobs; it never reads bytes.

Accepted files (by `data.media_type`, falling back to the extension when the type is `application/octet-stream`):

| kind     | media types                                                                                                                                      |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| photo    | `image/jpeg`, `image/png`, `image/webp`, `image/avif`, `image/heic`, `image/heif`, `image/gif`, `image/tiff`, `image/x-adobe-dng`, `image/x-canon-cr2`, `image/x-canon-cr3`, `image/x-nikon-nef`, `image/x-sony-arw`, `image/x-fuji-raf`, `image/x-olympus-orf`, `image/x-panasonic-rw2` |
| video    | `video/mp4`, `video/quicktime`, `video/x-matroska`, `video/webm`, `video/3gpp`, `video/x-msvideo`                                                 |
| sidecar  | `application/rdf+xml` or extension `.xmp`                                                                                                        |

Event handling (all idempotent by `(file_id, data.version)`; the subscriber is at-least-once):

| event                                   | effect                                                                                                                                                                                                                                                                   |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `file.created`, `file.snapshot`         | media file: upsert `assets` (`state = 'pending'`, new UUIDv7, `revision = 1`), write the `source` and `owner` authz tuples (D7), enqueue `photos.extract` (dedup `extract:<asset>`). Sidecar file: upsert `sidecar_files` and, when its image is known, enqueue `photos.extract` for that image. Snapshot of a known file with the same version: no-op. |
| `file.updated` (new version)            | set `state = 'pending'` keeping overrides and per-account state, enqueue `photos.extract`.                                                                                                                                                                              |
| `file.moved`                            | update `file_path`, `folder_path`; re-pair sidecars and Live Photo partners; re-submit the search document; no re-extraction.                                                                                                                                            |
| `file.trashed` / `file.restored`        | set or clear `trashed_at`; trashed assets are invisible everywhere except to the exporter of the owner (they are still the user's data until purged).                                                                                                                       |
| `file.deleted`                          | delete the asset in one transaction: `Authz::remove_object`, release its blobs (`Blobs::release(owner, None)`), delete rows (faces, album items, state cascade), publish `photos.asset.deleted`. Core search and activity drop it on that event.                         |
| `folder.moved`                          | rewrite `folder_path` prefix for assets and sidecar files under the old path (one statement), re-submit search documents in a job (`photos.reindex-folder`, dedup by folder).                                                                                             |
| `folder.trashed`/`restored`/`deleted`   | same as the file events for every asset under the folder path, batched in a job (`photos.folder-lifecycle`, 1 000 assets per transaction).                                                                                                                                |
| other media types                       | ignored (no row).                                                                                                                                                                                                                                                        |

Files may instead emit per-descendant file events for folder operations (N2); the folder handlers are then no-ops by idempotency.

External mounts: files on mounts arrive through the same events with `data.storage = "external"`. Photos treats them identically, except: reads may fail with `ContentError::Unavailable` (mount offline) → job `Retry` with backoff up to 6 h, asset keeps its last good derivatives; Stube XMP sidecars are written to Photos' blob space as for managed files (mounts are read-only).

**Live Photos.** A video whose folder and stem match a photo (`IMG_1.MOV` ↔ `IMG_1.HEIC`), duration ≤ 5 s and capture times within 2 s, or whose QuickTime `com.apple.quicktime.content.identifier` equals the photo's Apple MakerNote ContentIdentifier, becomes the photo's `motion` partner: `assets.motion_of` is set on the video, which is then excluded from timeline, albums and search, and served through `GET /assets/{id}/motion`. Unpairing happens when either file moves away or is deleted.

**Jobs** (all `JobKind`s on queue `photos`, priority 0 unless stated; household-fair by jobs-and-events D4):

| kind                      | does                                                                                           | lease / attempts |
| ------------------------- | ---------------------------------------------------------------------------------------------- | ---------------- |
| `photos.extract`          | read header bytes (≤ 4 MiB, more for MP4 `moov` at end via ranged reads), parse metadata (D4), pair, update asset, geocode, enqueue `photos.derive`, set `state` | 2 min / 8       |
| `photos.derive`           | full read, sandboxed decode (D6), store derivatives, ThumbHash, set `state = 'ready'`, call the intelligence hook (D13), submit search document | 10 min / 5     |
| `photos.sidecar`          | write the Stube XMP sidecar blob (D5); dedup `sidecar:<asset>`, `run_at` +30 s debounce          | 1 min / 8        |
| `photos.face-crop`        | regenerate a person's cover crop (D12)                                                          | 1 min / 5        |
| `photos.reindex-folder`, `photos.folder-lifecycle` | batch work from folder events                                         | 5 min / 8        |
| `photos.faces-purge`      | delete all faces, persons and crops of the household in 1 000-row batches (D12)                | 5 min / 8        |
| `photos.member-removed`   | per-account cleanup and album ownership transfer (D20)                                          | 5 min / 8        |

User-triggered `reprocess` enqueues `photos.extract` at priority 1. A permanent failure sets `state = 'failed'` with `error_code` (`unsupported-format`, `decode-failed`, `too-large`, `timeout`, `source-missing`); the asset still appears in the timeline (with its file-derived date) and the UI shows a generic tile.

### D4. Metadata and precedence

Extracted per asset (`meta/`):

- **Capture time.** Candidates in order: (1) user override; (2) XMP sidecar file `exif:DateTimeOriginal`, `photoshop:DateCreated`, `xmp:CreateDate`; (3) embedded XMP; (4) EXIF `DateTimeOriginal` + `OffsetTimeOriginal` (+ `SubSecTimeOriginal`); (5) EXIF `CreateDate`/`DateTimeDigitized`; (6) QuickTime `com.apple.quicktime.creationdate` (has an offset), Matroska `DATE_RECORDED`, then ISO BMFF `mvhd` creation time (UTC); (7) a filename pattern (`IMG_YYYYMMDD_HHMMSS`, `PXL_YYYYMMDD_HHMMSSmmm`, `YYYY-MM-DD HH.MM.SS`, `VID_…`, `Screenshot_…`); (8) the file's modification time from the event. The first candidate present wins; `taken_source` records which.
- **Time zone.** Offset from the winning candidate if it carries one; else derived from EXIF GPS date/time (UTC) minus local time, rounded to 15 minutes, when within ±14 h; else unknown. Photos stores `taken_local` (wall clock, `timestamp`) and `taken_at` (`timestamptz`; with unknown offset the wall clock is interpreted as UTC and `tz_known = false`). **Buckets and ordering use `taken_local`** so a holiday shows in the hours it was lived; `taken_at` is used for cross-device merges and exposed in the API.
- **Location.** User override > sidecar `exif:GPSLatitude/Longitude` > embedded XMP > EXIF GPS > QuickTime ISO 6709 `©xyz`/`com.apple.quicktime.location.ISO6709`. (0, 0) and out-of-range values are discarded.
- **Pixels.** Width, height and EXIF orientation (1–8); dimensions are stored as displayed (after orientation). Video: width, height, rotation matrix, duration, codec, frame rate.
- **Camera.** Make, model, lens, f-number, exposure, ISO, focal length (35 mm equivalent when present).
- **Description.** Override > sidecar `dc:description` > embedded XMP `dc:description` > EXIF `ImageDescription` (ignoring known camera junk strings such as `"OLYMPUS DIGITAL CAMERA"`).
- **Faces from sidecars.** MWG `mwg-rs:Regions` of type `Face` with a name are imported as faces with `assignment = 'manual'`, creating or reusing a person by exact name, but only when the household has face recognition on (D12).
- **Favourite.** Sidecar or embedded `xmp:Rating = 5` sets the favourite of the file's owner account once, at first ingestion; later rating changes are ignored to avoid fighting the user.

Limits: header parse ≤ 4 MiB (configurable), XMP packet ≤ 1 MiB, nested containers ≤ 8 levels; anything larger is truncated and logged, never an error. Strings are NFC-normalised, control characters stripped, capped at 2 KiB.

### D5. XMP sidecars (portability)

- **Read:** sidecar files from Files (D3), embedded XMP.
- **Write:** after any user edit that affects the sidecar (description, capture time, location, person assignment or name, owner favourite), `photos.sidecar` renders one XMP packet per asset with `stube-xmp`, stores it with `Blobs::put` and attaches it with `Blobs::reference(…, Grant::Receipt(&receipt), hint)`. The receipt proves the job just stored the bytes, so no `view` check is involved; the reference is made as a service principal (`account_id` NULL in blob-storage's `blob_refs`) and is charged to the household (Open Question 4). The previous sidecar blob is released in the same transaction.
- **Path hint:** `<file_path>.xmp` (e.g. `Photos/Pixel 8/PXL_20260704_101500.jpg.xmp`), so blob-storage's recovery manifest places it next to the original that Files' hint names. Darktable and digiKam read `<name>.<ext>.xmp`.
- **Content:** `dc:description`; `exif:DateTimeOriginal` with offset; `exif:GPSLatitude/Longitude/Altitude`; `xmp:Rating` = 5 when the file owner's favourite is set; `mwg-rs:Regions` (`Face`, normalised `stArea` centre-based box, `mwg-rs:Name`) for named, non-hidden persons; `dc:subject` = album titles the asset is in **only** in the exporter's copy for the requesting account (album membership is not written to the shared blob, because album titles can be private); `xmpMM:DocumentID` = asset global id; `stube:revision`.
- An external sidecar file present in Files is merged on read but never modified; the Stube sidecar includes the merged result, so after export both exist and the Stube one is authoritative (`<name>.<ext>.xmp` vs the user's `<name>.xmp`).

### D6. Derivatives

| variant   | source                                  | box (fit, no upscale) | stored formats (default)                              | notes                                    |
| --------- | --------------------------------------- | --------------------- | ----------------------------------------------------- | ---------------------------------------- |
| `thumb`   | photo, or video poster                  | 512 × 512             | `webp` q75                                            | grid tiles; 2× of a 256 px row           |
| `preview` | photo, or video poster                  | 1920 × 1920           | `jpeg` q85 (progressive, sRGB)                        | viewer, ML input, MCP resource           |
| `poster`  | video only: frame at min(1 s, 10 %)     | source size, ≤ 3840   | `jpeg` q90 (intermediate, not served)                 | input for thumb/preview, then released   |
| `face`    | preview + face box, 30 % margin, square | 256 × 256             | `webp` q80                                            | person cover (D12)                       |

- **Formats.** `[modules.photos.derivatives] extra_formats = ["avif"]` (allowed: `avif`, `webp`, `jpeg`) adds variants of `thumb` and `preview` in those formats. `GET …/thumbnail/{variant}` negotiates on `Accept` among stored formats (q-values honoured; default the variant's primary format). No on-the-fly transcoding. `Vary: Accept`.
- **ThumbHash** (≤ 25 bytes) from the 32 px reduction of `thumb`, stored in `assets.thumbhash`, delivered inline in bucket and list payloads as base64.
- **Colour and orientation.** Output is auto-oriented, converted to sRGB, stripped of all metadata (no EXIF or GPS in any derivative), HDR gain maps ignored.
- **Sandbox.** `derive/sandbox.rs` spawns `vips` (`vipsthumbnail`/`vips copy`) for images and `ffprobe`/`ffmpeg` for videos as child processes with: input as a scratch file (`scratch` capability) written from the content stream; `RLIMIT_AS` = `decode_memory` (default 1 GiB), `RLIMIT_CPU` and a wall-clock `decode_timeout` (default 120 s, killed with the process group); no network namespace when `unshare` is available (Linux), otherwise environment-scrubbed with `VIPS_BLOCK_UNTRUSTED=1` and ffmpeg's `-protocol_whitelist file`; `max_pixels` (default 200 MP) checked from the header before decode. libvips with libheif decodes HEIC/AVIF; RAW uses the embedded JPEG preview (`exif` `PreviewImage`/`JpgFromRaw`), falling back to libvips' libraw loader when present. Concurrency is bounded by the `photos` queue's `concurrency` (jobs-and-events D11, default 2).
- **Storage and lifecycle.** Each derivative is `Blobs::put` → `Blobs::reference(Grant::Receipt)` with hint `photos/derived/<asset uuid>/<variant>.<ext>`, owner = the asset's global id, recorded in `derivatives`. Regeneration releases old blobs in the same transaction. Deleting the asset releases all (`release(owner, None)`); the module purge releases everything through blob-storage's `module.purged` subscriber.
- **HTTP caching.** URLs carry the content hash prefix: `…/thumbnail/thumb?v=<blake3[0..12]>`. With a matching `v` the response has `Cache-Control: private, max-age=31536000, immutable` and `ETag: "<blake3>"`; without `v` it is `private, no-cache` with the ETag. Link principals get the same headers with `private`.

### D7. Authorization model

```rust
c.add(AuthzTypeDef::new("asset")
    .relation("source", [S::type_("files/file")])          // exactly one, written at ingestion
    .relation("in_album", [S::type_("photos/album")])       // one tuple per album membership
    .permission("library", ["source->view"])                // timeline membership
    .permission("view", ["library", "in_album->view"])
    .permission("edit", ["source->edit"])                   // description, date, place, faces on this asset
    .visibility("view"));                                   // no share roles: share via albums or Files
c.add(AuthzTypeDef::new("album")
    .relation("owner", [S::ACCOUNT])
    .relation("editor", S::SHAREES)
    .relation("viewer", S::SHAREES_AND_LINK)
    .permission("edit", ["owner", "editor"])
    .permission("view", ["viewer", "edit"])
    .permission("delete", ["owner"])
    .permission("share", ["owner"])
    .visibility("view")
    .share_role("viewer", "view")
    .share_role("editor", "edit"));
c.add(AuthzTypeDef::new("person")
    .permission("view", ["household:view"])
    .permission("edit", ["household:edit"])
    .visibility("view"));
```

- **Cross-module arrows.** `source->view` and `source->edit` read `files/file#view` and `#edit` (N3). Authorization is core, so evaluating another module's type needs no module call; a Files share or unshare changes Photos visibility immediately with no Photos event. Files' type revision feeds `photos/asset` listings through authorization D7's type-revision cache.
- **Albums are private by default** (no `household:manage` term): an admin cannot read a member's private album. Sharing goes through authorization's `/api/v1/shares` and `/api/v1/share-links` with the roles above; Photos adds no share endpoints.
- **Adding to an album** needs `edit` on the album and `view` on each asset; anyone with album `view` then sees those assets (`in_album->view`) — that is what sharing an album means. Removing the asset from the album deletes the tuple.
- **Persons** are household objects (family use: "Grandma" is one person for everyone). Authz `view` alone is not enough: Photos additionally shows a person to a principal only when at least one of the person's faces is on an asset the principal can `view` (computed with `check_batch(view)` over the assets of the person's 50 newest faces). A person with no visible face is `not-found`. Guests (`household:view` only) can view but not rename, merge or assign.
- **Link principals** (scope `photos:read`) see an album through `viewer`, its assets through `in_album->view`, derivatives, and originals only when the album has `link_allow_download`. Location fields (coordinates, place names) and person names are removed from every response to a link principal unless `link_show_location` / never for names (faces are not shown to links at all).
- **Agents** (`Agent` principals) act as their account; destructive tools are confirmed by mcp-host.
- `remove_object` is called for assets, albums and persons in their deleting transactions (authorization D11).

### D8. Per-account state

`asset_account_state (favourite, archived, hidden)` per (asset, account). Effects for that account only:

| state      | timeline | favourites view | archive view | hidden view | albums (own view) | search, map, people |
| ---------- | -------- | --------------- | ------------ | ----------- | ----------------- | ------------------- |
| favourite  | yes      | yes             | –            | –           | yes               | yes                 |
| archived   | no       | yes             | yes          | –           | yes               | yes                 |
| hidden     | no       | no              | no           | yes         | no                | no                  |

`hidden` wins over the others. Hidden is a view filter, not access control: the UI says so, and other viewers are unaffected. Listing the hidden view (and `GET /assets/{id}` of a hidden asset with `?include_hidden=true`) needs `auth_time` within `hidden_reauth` (default 10 min), else 401 `urn:stube:problem:step-up-required`. Without the flag, a hidden asset answers 404 to its own hider, so a shoulder-surfer browsing the timeline cannot open it.

### D9. Timeline

- **Visible set.** For a principal, `L` = asset ids from `Authz::list_objects(p, "library", "photos/asset")` (cached by authorization D7, re-verified per page), minus trashed assets, Live Photo partners, and assets in a state view that excludes them (D8). With account setting `timeline_include_shared = false`, `L` is further restricted to `owner_account_id = me`. When `list_objects` returns more than `[modules.photos] max_library_set` (default 200 000) ids, the request fails with 503 `urn:stube:problem:photos:library-too-large` (documented limit; see Risks).
- **Buckets.** Key = `YYYY-MM` of `taken_local` (assets with no date at all use the file time, so every asset has a key). `GET /timeline/buckets?view=timeline|favourites|archive|hidden&kind=photo|video` returns all buckets, newest first: `{key, count, etag}` with `etag = hex(blake3(sorted (asset id, revision, account state version)))[0..16]`, computed in one aggregate over `L` joined with `assets` using `unnest($ids)` and an index on `(household_id, taken_local DESC, id DESC)`. The list itself has a strong `ETag` (hash of bucket etags) and answers `304` to `If-None-Match`.
- **Bucket contents.** `GET /timeline/buckets/{key}` returns every visible asset in the month, ordered `taken_local DESC, id DESC`, as compact items `{id, taken_local, w, h, kind, duration_ms?, favourite, thumbhash, thumb_v}` (≈ 120 B each; a busy month of 3 000 assets ≈ 360 KB before compression). Strong `ETag` = bucket etag; `304` on match. The scrubber and fast scrolling come from the bucket list alone: the client lays out each month's height from `count` and an average aspect ratio, and loads a bucket when it is within one viewport.
- **Listing.** `GET /assets` is keyset-paginated by `(taken_local, id)` with sealed cursors (api-gateway D10, op `photos.assets`), `limit` default 100, max 500, filters `view`, `kind`, `favourite`, `person`, `album`, `from`, `to` (local dates), `country`, `city`, `bbox`, `order=desc|asc`. Album and person filters intersect `L` with their own visible sets (album: `view` on the album then its items; person: D12).
- **Sync.** The timeline does not use api-gateway's `/changes` collections: their log returns every id of a collection to anyone with `view` on the collection, and assets in one household are visible to different subsets of members, so a household-wide log would leak ids of private assets. Per-viewer bucket etags give the same "fetch only what changed" with no leak; the mobile app revalidates the bucket list on resume and on SSE `photos.asset.*` events (jobs-and-events client events, `read_permission = view`).

### D10. Map and geocoding

- **Clusters.** `GET /map/clusters?bbox=w,s,e,n&zoom=0..20[&from&to&view]`: visible geotagged assets (D9 set, hidden excluded) within the bbox, grouped by a grid of `2^(zoom+2)` cells per axis in Web Mercator, one row per non-empty cell `{lat, lon (mean), count, cover: asset id (newest), cover_thumb_v}`; at zoom ≥ 17 or for cells with count 1 the cluster is a single asset. ≤ 2 000 cells per response (coarser grid otherwise). Antimeridian-crossing boxes are split.
- **Reverse geocoding: offline, in scope.** A GeoNames extract (`cities1000`, `admin1CodesASCII`, `countryInfo`; CC BY 4.0) is downloaded at install time by distribution with a pinned SHA-256 (N6) to `[modules.photos.geocoding] dataset` (default `<data_dir>/photos/geonames/`). At start Photos loads it into an in-memory k-d tree (~150 000 places, ~25 MB). `photos.extract` stores `place_city` (nearest place within 50 km), `place_region`, `place_country` (ISO 3166-1 alpha-2) and English names; nothing leaves the server. Without the dataset geocoding is off (`GET /status` says so), assets keep coordinates, and a later `POST /assets/{id}/reprocess` or the recurring `photos.geocode-backfill` (daily, only when the dataset is newly present) fills names.
- **Basemap.** Default offline: `GET /map/basemap` serves a bundled Natural Earth 1:50m land, country-boundary and populated-places GeoJSON (public domain, ~3 MB, gzip ~900 KB, `immutable`), rendered by the web UI with MapLibre GL as vector layers. Optional `[modules.photos.map] tile_url` (an XYZ raster or style URL) and `attribution`: when set, `GET /map/config` advertises it and the UI fetches tiles directly from that host; the admin docs warn that this reveals viewed areas to the tile host. Link principals always get the offline basemap.

### D11. Albums

- Fields: `title` (1–200 chars), `description` (≤ 2 000), `cover_asset_id` (default: newest item), `sort` (`taken_desc` default, `taken_asc`, `added_desc`), `link_allow_download` (default false), `link_show_location` (default false), `revision`, owner.
- Limits: ≤ 50 000 items per album (409 `urn:stube:problem:photos:album-limit`), ≤ 500 ids per add/remove request.
- `POST /albums/{id}/assets` `{assets: [...]}` → `{added: [...], skipped: [{id, reason: "not-found" | "already-present"}]}`; invisible and missing ids are both `not-found`. One `Add` activity per request (core aggregates bursts) with target the album; tuples `in_album` written; album `revision` bumped; event `dev.stube.photos.album.updated` with `data.change = "assets-added"`.
- `GET /albums?filter=owned|shared|all` lists albums with `view` (`list_objects(view, photos/album)`), each with `{id, title, count, cover, role: owner|editor|viewer, shared: bool, updated_at}`; `count` counts only items the caller can view.
- Deleting an album (owner only) deletes rows and tuples (`remove_object` revokes its links) but never assets or files.
- Concurrency: `PATCH` takes `If-Match` with the album revision (412 `precondition-failed` on mismatch).

### D12. People and faces

- **Opt-in.** Household setting `face_recognition` (default `false`, `SettingsSchema`, changed by `core/household#manage` through core settings). Off: the intelligence hook is not asked for faces, `GET /people` returns `{enabled: false, items: []}`, mutations answer 409 `urn:stube:problem:photos:faces-disabled`. Existing data stays until `DELETE /faces` (household `manage`, REST-only, `Idempotency-Key`) enqueues `photos.faces-purge`, which deletes faces, persons, person state and face crops (blob release) in batches and then publishes `dev.stube.photos.person.deleted` per person. Turning the setting on later starts fresh (photo-intelligence backfills).
- **Data.** `faces` (asset, box normalised to the displayed preview, detector score, embedding `real[]`, model id, `person_id`, `assignment` `auto|manual|rejected`), `persons` (name, cover face, revision), `person_account_state` (hidden per account).
- **Operations** (each needs person `edit`, i.e. household member or above, plus the face/asset rules):
  - rename: `PATCH /people/{id}` `{name}` (≤ 100 chars, empty = unnamed); hidden per account: `{hidden: true}` (any viewer); cover: `{cover_face: id}` (face must be the person's and on a viewable asset).
  - merge: `POST /people/{id}/merge {from: [ids ≤ 50]}` moves all faces, keeps the target's name unless empty, deletes the sources (`remove_object`, `person.merged` events with `data.into`), clears source state. Only persons the caller can see may be named; invisible ids → `not-found`.
  - assign: `PUT /faces/{id}/person {person: id | null | {"new": {"name": "…"}}}` needs `edit` on the face's asset (people who only see the asset through a shared album cannot tag faces on it). `assignment` becomes `manual`; `null` → `rejected` (clustering never re-assigns it).
  - Persons with zero faces after any operation are deleted.
- **Clustering is photo-intelligence's**: it writes `auto` assignments through the store API (D13) and must never overwrite `manual` or `rejected`.
- **Face crops.** `photos.face-crop` regenerates a person's cover crop when the cover changes; `GET /people/{id}/thumbnail` serves it with the D6 caching rules.

### D13. Intelligence hook (implemented by photo-intelligence)

photo-intelligence compiles into the `stube-photos` crate behind Cargo feature `intelligence` (module id stays `photos`, so its jobs, tables and contributions are Photos', and no module calls another module). This change defines the boundary in `stube_photos::intelligence`:

```rust
/// Implemented by photo-intelligence; registered with PhotosModule::builder().intelligence(Arc<dyn PhotoIntelligence>).
pub trait PhotoIntelligence: Send + Sync {
    /// What the implementation offers right now (the ML worker may be down: return the configured shape anyway).
    fn info(&self) -> IntelligenceInfo;
    /// Its own contributions: JobKinds (prefix `photos.ml-`), RecurringJobs, a QueryEmbedder for `info().semantic`.
    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError>;
    /// Called by `photos.derive` inside its final transaction after the preview is stored. Enqueue work here.
    fn preview_ready<'a>(&'a self, tx: &'a mut HouseholdTx, jobs: &'a dyn Jobs, asset: AssetRef, wants: Wants)
        -> BoxFuture<'a, Result<(), Problem>>;
}
#[non_exhaustive] pub struct IntelligenceInfo { pub semantic: Option<EmbeddingSpace>, pub faces: Option<FaceModel> }
#[non_exhaustive] pub struct FaceModel { pub id: String, pub dimension: u32 }
#[non_exhaustive] pub struct AssetRef { pub id: Id<Asset>, pub revision: i64, pub kind: AssetKind }
#[non_exhaustive] pub struct Wants { pub embedding: bool /* household semantic_search on */, pub faces: bool /* face_recognition on */ }

/// Given to photo-intelligence jobs; the only way they touch Photos data.
pub struct PhotosStore { /* ctx */ }
impl PhotosStore {
    pub fn preview(&self, scope: &TxScope, asset: Id<Asset>) -> BoxFuture<'_, Result<Bytes, Problem>>;          // JPEG preview bytes (D6)
    pub fn put_embedding(&self, tx: &mut HouseholdTx, asset: Id<Asset>, space: &str, model: &str, v: Vec<f32>) -> BoxFuture<'_, Result<(), Problem>>; // re-submits the search doc
    pub fn replace_faces(&self, tx: &mut HouseholdTx, asset: Id<Asset>, model: &str, faces: Vec<NewFace>) -> BoxFuture<'_, Result<Vec<Id<Face>>, Problem>>; // keeps manual/rejected faces that overlap (IoU ≥ 0.5)
    pub fn assign_auto(&self, tx: &mut HouseholdTx, assignments: &[(Id<Face>, Option<Id<Person>>)]) -> BoxFuture<'_, Result<u64, Problem>>; // skips manual/rejected
    pub fn create_person(&self, tx: &mut HouseholdTx) -> BoxFuture<'_, Result<Id<Person>, Problem>>;
    pub fn faces_page(&self, tx: &mut HouseholdTx, model: &str, after: Option<Id<Face>>, limit: u32) -> BoxFuture<'_, Result<Vec<FaceRow>, Problem>>; // for clustering
    pub fn assets_needing(&self, tx: &mut HouseholdTx, what: Need, after: Option<Id<Asset>>, limit: u32) -> BoxFuture<'_, Result<Vec<AssetRef>, Problem>>; // backfill: missing embedding for space / faces for model
    pub fn settings(&self, scope: &TxScope) -> BoxFuture<'_, Result<Wants, Problem>>;
}
```

- Without an implementation (`intelligence` feature off), `GET /status` reports `semantic: null, faces: null`, people endpoints behave as "disabled" (`faces-disabled`), and semantic search mode returns core search's `semantic-unavailable`.
- `put_embedding` validates the space against `info().semantic` (name, dimension, finite) and stores into `asset_embeddings`; the asset's `IndexDocument` then carries it (D14). Photos' `SearchSource` declares the space from `info()` at startup, so search-and-activity creates its HNSW index.
- Household setting `semantic_search` (default `true`) controls `Wants.embedding`. Turning it off does not delete embeddings (they are rebuildable derived data and purged with the module); a reindex drops them from the search index because the document builder skips them when off.
- WIT: the hook is crate-internal and never crosses the module boundary, so it is not part of the module contract. If Photos later runs as a WASM component, the hook becomes an internal Rust trait inside that component; nothing changes in `stube:core`.

### D14. Search

- `SearchSource { type_name: "photos/asset", permission: "view", spaces: [info().semantic?], documents }` and `SearchSource { "photos/album", "view" }`. Person names are searchable through asset bodies; persons are not a search source (their visibility is not an authz permission, D7).
- Asset document: `title` = description first line, else file name; `body` = description, file name, folder path, place city/region/country names, camera make/model, lens, person names (only named, non-rejected faces), month and year words in English (`"July 2026"`), `video` for videos; `language` unset; facets `kind`, `year`, `country`, `camera` (make + model), `person` (person ids); `created_at` = `taken_at`; `updated_at` = asset `updated_at`; `revision` = asset revision; embedding when present and `semantic_search` on. Hidden assets stay indexed (others may see them); the Photos search facade filters the caller's hidden assets.
- Album document: title, description; facet `kind=album`.
- **Facade** `GET /search?q=&mode=auto|lexical|semantic&kind&from&to&person&country&cursor&limit`: calls `ctx.search().query(principal, SearchQuery { types: ["photos/asset"], … })` (mode `auto` = core hybrid), drops the caller's hidden assets and Live Photo partners, and returns timeline items (D9 shape) plus the core cursor. Ordering is core's ranking. The core endpoint `GET /api/v1/search` still returns Photos results for unified search.

### D15. REST surface

All routes are `RouteSpec`s at major 1 under `/api/photos/v1`; reads `ScopeLevel::Read` (`photos:read`), writes `Write` (`photos:write`); writes use `IdempotencyMode::Replay`; streaming routes have `streaming: true`, `idempotency: None` (GET).

| route                                   | permission (checked before data)                                        | notes                                                                   |
| --------------------------------------- | ----------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `GET /assets`                           | `library` set (D9), album `view` / person rules for those filters       | cursor                                                                  |
| `GET /assets/{id}`                      | asset `view`; hidden rule (D8)                                          | full metadata, faces summary, albums the caller can see, `source.file` |
| `PATCH /assets/{id}`                    | asset `edit`; `If-Match` revision                                       | `description`, `taken_local` + `tz_offset_min`, `location` (or `null` to clear override) |
| `POST /assets/state`                    | asset `view` per id                                                     | `{assets ≤ 500, favourite?, archived?, hidden?}`; per-id results        |
| `POST /assets/lookup`                   | `library` per match                                                     | `{sha256: [≤ 1000 hex]}` → `{found: {hash: asset id}}`; invisible = absent |
| `GET /assets/by-file/{file_id}`         | asset `view`                                                            | maps a Files file global id to its asset (open-with)                    |
| `POST /assets/{id}/reprocess`           | asset `edit`                                                            | 202 `{job}`                                                             |
| `GET /assets/{id}/thumbnail/{variant}`  | asset `view`                                                            | `thumb`, `preview`; D6 caching; 404 `derivative-unavailable`            |
| `GET /assets/{id}/original`             | asset `view`; links need `link_allow_download` on an album granting it  | Range, `Content-Disposition: attachment`; 503 `source-unavailable`      |
| `GET /assets/{id}/motion`               | asset `view` (same link rule)                                           | Live Photo video, Range                                                 |
| `GET /assets/{id}/faces`                | asset `view`; faces on                                                  | boxes and person ids visible per D7                                     |
| `GET /timeline/buckets`, `/{key}`       | `library` set                                                           | ETag/304                                                                |
| `GET /map/clusters`                     | `library` set                                                           | links: refused (403 `forbidden`)                                        |
| `GET /map/config`, `GET /map/basemap`   | any household principal with `photos:read`                              | static                                                                  |
| `GET /albums`, `POST /albums`           | list: `view`; create: household `edit` (members)                        | creator becomes `owner`                                                 |
| `GET/PATCH/DELETE /albums/{id}`         | `view` / `edit` (+ `If-Match`) / `delete`                               |                                                                         |
| `GET /albums/{id}/assets`               | album `view`                                                            | cursor; album sort                                                      |
| `POST /albums/{id}/assets[/remove]`     | album `edit` + asset `view` (add)                                       | per-id results                                                          |
| `GET /people`, `GET /people/{id}`       | person `view` + face visibility (D7)                                    | cursor                                                                  |
| `PATCH /people/{id}`, `POST …/merge`    | person `edit` (hidden: `view`)                                          | `If-Match` on PATCH                                                     |
| `GET /people/{id}/thumbnail`            | as `GET /people/{id}`                                                   |                                                                         |
| `PUT /faces/{id}/person`                | asset `edit` on the face's asset; person `edit`                         |                                                                         |
| `DELETE /faces`                         | `core/household#manage`                                                 | 202 `{job}`; REST-only                                                  |
| `GET /search`                           | core search authorization                                               |                                                                         |
| `GET /status`                           | `photos:read`                                                           | intelligence info, settings in effect, geocoding, formats, pending/failed counts for the caller's library |

Denied reads of an object answer 404 `not-found` when the visibility permission (`view`) is false and 403 `forbidden` when the object is visible but the required permission is not (authorization D10, `Authz::access`). Unknown ids are 404 (`IdPath`).

### D16. MCP

`ToolSpec`s mirror the REST routes one-to-one, call the same service functions, and each has a `ParityCase` (mcp-host D10): `photos_list_assets`, `photos_get_asset`, `photos_update_asset`, `photos_set_state`, `photos_lookup`, `photos_reprocess`, `photos_timeline` (bucket list), `photos_timeline_bucket`, `photos_map_clusters`, `photos_list_albums`, `photos_get_album`, `photos_create_album`, `photos_update_album`, `photos_delete_album` (destructive, `Exposure::DeletesData`), `photos_list_album_assets`, `photos_add_to_album`, `photos_remove_from_album` (destructive, `Internal`), `photos_list_people`, `photos_get_person`, `photos_update_person`, `photos_merge_people` (destructive, `DeletesData`), `photos_list_faces`, `photos_assign_face`, `photos_search`, `photos_status`.

- Read-only tools set `read_only: true`. Outputs are `UserControlled` (titles, descriptions, names, place names, paths).
- `ResourceSpec { type_name: "photos/asset", mime_type: "image/jpeg", listable: false }` returns the `preview` bytes (so a multimodal agent can look at a photo); `photos/album` returns the album JSON. Both check `view`.
- `ParityExemption`s: thumbnail, original, motion, basemap and person thumbnail are binary streams (the asset resource covers looking at a photo); `map/config` and `by-file` are UI helpers; `DELETE /faces` deletes a household's biometric data and stays REST-only (R43, same reasoning as core module purge).

### D17. Events and activity

Emitted (all through the outbox in the changing transaction, `EventType` declared, `client_visible: true`, `read_permission: "view"`):

| type                                      | subject             | data                                                                                   |
| ----------------------------------------- | ------------------- | -------------------------------------------------------------------------------------- |
| `dev.stube.photos.asset.created`          | asset               | `{file, kind, taken_local, revision}`                                                   |
| `dev.stube.photos.asset.updated`          | asset               | `{revision, change: "metadata" \| "derivatives" \| "faces" \| "moved" \| "trashed" \| "restored"}` |
| `dev.stube.photos.asset.deleted`          | asset               | `{file}`                                                                               |
| `dev.stube.photos.album.created|updated|deleted` | album         | `{revision, change?, assets? (≤ 500 ids)}`                                              |
| `dev.stube.photos.person.created|updated|merged|deleted` | person | `{revision, into?}`                                                                     |

Per-account state changes (favourite, archive, hide) emit no CloudEvent: an event visible to every viewer of the asset would tell them someone else favourited or hid it. The account's other devices see the change through the bucket etags (D9), which include the account state version.

`SnapshotSource` for `dev.stube.photos.asset` (pages assets ordered by id; records carry the `created` data) so future modules (memories, a sharing bridge) can backfill.

Consumed: `dev.stube.files.file.*` (incl. `.snapshot`), `dev.stube.files.folder.*` (D3); `dev.stube.core.membership.removed` (D20). `dev.stube.core.module.enabled/purged` are handled by core (backfill restarts, purges).

Activities (`ctx.activity().record`, AS2): `Create`/`Update`/`Delete` of albums; `Add`/`Remove` of assets with `target`/`origin` = album. Asset ingestion records nothing (Files already records the file's `Create`; thousands of backup activities would be noise). Person renames and merges are not activities (biometric data stays out of the household feed).

### D18. Schema (`m_photos`, migration `0001_photos.sql`, forward-only, schema-only)

```sql
CREATE TABLE assets (
  household_id uuid NOT NULL, id uuid NOT NULL,
  file_id uuid NOT NULL, file_version text NOT NULL, owner_account_id uuid,
  storage text NOT NULL CHECK (storage IN ('managed','external')),
  kind text NOT NULL CHECK (kind IN ('photo','video')),
  media_type text NOT NULL, size bigint NOT NULL CHECK (size >= 0),
  file_name text NOT NULL, folder_path text NOT NULL,
  content_sha256 bytea CHECK (octet_length(content_sha256) = 32),
  state text NOT NULL CHECK (state IN ('pending','ready','failed')), error_code text,
  trashed_at timestamptz,
  width integer, height integer, orientation smallint, duration_ms integer, video_codec text,
  taken_local timestamp NOT NULL, taken_at timestamptz NOT NULL, tz_offset_min smallint, tz_known boolean NOT NULL DEFAULT false,
  taken_source text NOT NULL,
  latitude double precision CHECK (latitude BETWEEN -90 AND 90), longitude double precision CHECK (longitude BETWEEN -180 AND 180),
  altitude real, place_city text, place_region text, place_country text,
  camera_make text, camera_model text, lens text, f_number real, exposure_s real, iso integer, focal_mm real,
  description text, motion_of uuid, thumbhash bytea,
  revision bigint NOT NULL DEFAULT 1,
  created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id), UNIQUE (household_id, file_id));
CREATE INDEX assets_timeline ON assets (household_id, taken_local DESC, id DESC) WHERE trashed_at IS NULL AND motion_of IS NULL;
CREATE INDEX assets_sha256 ON assets (household_id, content_sha256);
CREATE INDEX assets_folder ON assets (household_id, folder_path text_pattern_ops);
CREATE INDEX assets_geo ON assets (household_id, latitude, longitude) WHERE latitude IS NOT NULL;
SELECT core.enable_tenant_isolation('assets');

CREATE TABLE asset_overrides (household_id uuid NOT NULL, asset_id uuid NOT NULL,
  description text, taken_local timestamp, tz_offset_min smallint, latitude double precision, longitude double precision,
  location_cleared boolean NOT NULL DEFAULT false, updated_by uuid NOT NULL, updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, asset_id), FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE);
CREATE TABLE asset_account_state (household_id uuid NOT NULL, asset_id uuid NOT NULL, account_id uuid NOT NULL,
  favourite boolean NOT NULL DEFAULT false, archived boolean NOT NULL DEFAULT false, hidden boolean NOT NULL DEFAULT false,
  version bigint NOT NULL DEFAULT 1, updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, asset_id, account_id), FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE);
CREATE INDEX asset_account_state_account ON asset_account_state (household_id, account_id) WHERE favourite OR archived OR hidden;
CREATE TABLE derivatives (household_id uuid NOT NULL, asset_id uuid NOT NULL,
  variant text NOT NULL CHECK (variant IN ('thumb','preview')), format text NOT NULL CHECK (format IN ('webp','jpeg','avif')),
  blob_hash text NOT NULL, width integer NOT NULL, height integer NOT NULL, bytes bigint NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, asset_id, variant, format), FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE);
CREATE TABLE sidecar_files (household_id uuid NOT NULL, file_id uuid NOT NULL, file_version text NOT NULL,
  folder_path text NOT NULL, stem text NOT NULL, full_name text NOT NULL, asset_id uuid,
  PRIMARY KEY (household_id, file_id));
CREATE INDEX sidecar_files_pair ON sidecar_files (household_id, folder_path, stem);
CREATE TABLE stube_sidecars (household_id uuid NOT NULL, asset_id uuid NOT NULL, blob_hash text NOT NULL, revision bigint NOT NULL,
  PRIMARY KEY (household_id, asset_id), FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE);
CREATE TABLE albums (household_id uuid NOT NULL, id uuid NOT NULL, owner_account_id uuid NOT NULL,
  title text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 200), description text CHECK (length(description) <= 2000),
  cover_asset_id uuid, sort text NOT NULL DEFAULT 'taken_desc' CHECK (sort IN ('taken_desc','taken_asc','added_desc')),
  link_allow_download boolean NOT NULL DEFAULT false, link_show_location boolean NOT NULL DEFAULT false,
  item_count integer NOT NULL DEFAULT 0, revision bigint NOT NULL DEFAULT 1,
  created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id));
CREATE TABLE album_items (household_id uuid NOT NULL, album_id uuid NOT NULL, asset_id uuid NOT NULL,
  added_by uuid NOT NULL, added_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, album_id, asset_id),
  FOREIGN KEY (household_id, album_id) REFERENCES albums ON DELETE CASCADE,
  FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE);
CREATE INDEX album_items_asset ON album_items (household_id, asset_id);
CREATE TABLE persons (household_id uuid NOT NULL, id uuid NOT NULL, name text CHECK (length(name) <= 100),
  cover_face_id uuid, revision bigint NOT NULL DEFAULT 1,
  created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id));
CREATE TABLE faces (household_id uuid NOT NULL, id uuid NOT NULL, asset_id uuid NOT NULL, model text NOT NULL,
  box_x real NOT NULL, box_y real NOT NULL, box_w real NOT NULL, box_h real NOT NULL, score real NOT NULL,
  embedding real[], person_id uuid,
  assignment text NOT NULL DEFAULT 'auto' CHECK (assignment IN ('auto','manual','rejected')),
  created_at timestamptz NOT NULL DEFAULT now(), PRIMARY KEY (household_id, id),
  FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE,
  FOREIGN KEY (household_id, person_id) REFERENCES persons ON DELETE SET NULL (person_id));
CREATE INDEX faces_person ON faces (household_id, person_id);
CREATE INDEX faces_asset ON faces (household_id, asset_id);
CREATE TABLE person_account_state (household_id uuid NOT NULL, person_id uuid NOT NULL, account_id uuid NOT NULL,
  hidden boolean NOT NULL DEFAULT false, PRIMARY KEY (household_id, person_id, account_id),
  FOREIGN KEY (household_id, person_id) REFERENCES persons ON DELETE CASCADE);
CREATE TABLE person_crops (household_id uuid NOT NULL, person_id uuid NOT NULL, face_id uuid NOT NULL, blob_hash text NOT NULL,
  PRIMARY KEY (household_id, person_id), FOREIGN KEY (household_id, person_id) REFERENCES persons ON DELETE CASCADE);
CREATE TABLE asset_embeddings (household_id uuid NOT NULL, asset_id uuid NOT NULL, space text NOT NULL, model text NOT NULL,
  vector real[] NOT NULL, created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, asset_id, space), FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE);
-- every table above: SELECT core.enable_tenant_isolation('<table>');
```

Each table gets `core.enable_tenant_isolation`; there are no instance-scope policies (Photos runs no instance work). `ON DELETE SET NULL (person_id)` (PostgreSQL 15+) keeps the composite FK's `household_id` intact. Embeddings are `real[]` here (the source for reindex); the vector index lives in core search. The SQL above is the union of this change's migrations, split per task group: 0001 assets, overrides, account state, derivatives, sidecars; 0002 albums and items; 0003 persons, faces, person state, crops; 0004 asset embeddings; photo-intelligence appends from 0005 and must land after this change's group 14.

Blob references per asset: derivatives (D6) and the Stube sidecar (D5), owner = asset global id; per person: the crop, owner = person global id.

### D19. Object resolution, client surface, settings

- `ObjectResolver`s: `photos/asset` → title = description first line or file name, subtitle = `taken_local` date and place, icon `photo`/`video`, mime = media type, deep link `/photos/asset/{id}`; `photos/album` → title, subtitle "N items", icon `album`; `photos/person` → name or "Unnamed person", icon `person`, filtered by the D7 face rule.
- `ClientSurface`: nav `{name: "Photos", icon: "photos"}`; routes `/photos`, `/photos/asset/{id}`, `/photos/albums`, `/photos/album/{id}`, `/photos/people`, `/photos/person/{id}`, `/photos/map`, `/photos/favourites`, `/photos/archive`, `/photos/hidden`, `/photos/search`, `/photos/file/{id}`; `open_with` `image/*` and `video/*` → `/photos/file/{id}`; `share_targets` `image/*`, `video/*` → `/photos/add-to-album`.
- `SettingsSchema`: household `{face_recognition: boolean = false, semantic_search: boolean = true}`; account `{timeline_include_shared: boolean = true, default_view: "timeline" | "albums" = "timeline"}`.
- Config `[modules.photos]`: `header_bytes` (4 MiB), `max_library_set` (200 000), `hidden_reauth` ("10m"), `[derivatives] extra_formats` ([]), `decode_timeout` ("120s"), `decode_memory` ("1GiB"), `max_pixels` (200 000 000), `vips_path`/`ffmpeg_path`/`ffprobe_path` (PATH lookup), `[geocoding] dataset`, `[map] tile_url`, `attribution`. Validated in `validate_config` (tools executable, sizes in range); a missing tool fails startup naming the key.

### D20. Lifecycle: membership, module purge, household deletion

- `dev.stube.core.membership.removed` → `photos.member-removed`: deletes the account's `asset_account_state`, `person_account_state`; albums owned by the account get a new `owner` tuple for the household owner (the earliest `owner` from `list_subjects(core/household, own)`), and `owner_account_id` updated, so shared family albums survive. Assets follow their files (Files decides what happens to the member's files; Photos reacts to its events).
- Module data purge: core-foundation's default purge (reverse FK order over `m_photos`) is enough; blob-storage releases Photos' blob references, authorization and search purge their rows. No `PurgeHook`.
- Household deletion: Photos has no instance-scope work and relies on the core household purge for `m_photos` rows (Open Question 1).

### D21. Web UI (on the client-architecture contract)

The bundle exports `mount(el, ctx) -> { unmount() }` and uses only `ModuleContext` (N4): `ctx.api` (cookie session, CSRF handled by the shell), `ctx.navigate`, `ctx.onRouteChange`, `ctx.theme` (token roles only), window members (`setTitle`, `setBadge`, `windowId`), `ctx.open(globalId)`, drag-and-drop with `application/x-stube-object`.

- **Timeline:** virtualised justified rows (target row height from tokens, 180–240 px); month section headers; layout per bucket estimated from `count` × average aspect until loaded; buckets fetched within ±1 viewport, at most 3 in flight, cached with ETag; ThumbHash placeholders then `thumb`; the **month scrubber** on the right lists years and months from the bucket list, shows the hovered month label, jumps on click or drag (debounced 100 ms, loads only the target bucket and neighbours), keyboard `PageUp/PageDown`, `Home/End`. Selection: click toggles in selection mode, `Shift`-click range, `Ctrl/Cmd+A` within a month; bulk actions favourite, archive, hide, add to album, download, delete (calls Files' delete for the source files, then the tiles disappear on `asset.deleted`/`asset.updated(trashed)` events).
- **Viewer:** full-window overlay in the module window; `preview` first, original when zoomed past 100 % and the format is browser-displayable; video plays the original with Range (poster first); `←/→`, `Esc`, swipe on touch; info panel (date with time zone, camera, place with a mini map, people chips, albums, file path with "Show in Files" via `ctx.open(file)`); edit description, date and place for `edit` holders.
- **Albums:** grid of albums with cover, create, rename, reorder sort, delete; album page with add (picker or drop of `photos/asset` objects from another window), remove, share dialog driving authorization's share and share-link endpoints (role, audience, expiry, password) plus Photos' link options.
- **Map:** MapLibre GL with the offline basemap or configured tiles, clusters from `/map/clusters` on move end (debounced 250 ms), clicking a cluster zooms or opens a grid of its assets (`GET /assets?bbox=`).
- **People:** grid of named then unnamed persons (face crops), rename inline, hide, merge by multi-select or by dragging one person onto another (confirm dialog), person page = timeline filtered by person; "Not this person" on a face.
- **Shared album (public):** rendered by the same bundle in the shell's public share surface for link principals (N5): album grid and viewer only, no navigation, no people, location per album option, download button only when allowed.
- **Phone width:** the shell collapses to one full-screen app; the module switches to 3–4 columns, bottom tab bar (Timeline, Albums, People, Map, Search), and the scrubber becomes a draggable thumb.
- **Errors:** problem `title`/`detail` keyed by `type` (`derivative-unavailable` shows a neutral tile, `source-unavailable` shows "Storage offline", `step-up-required` triggers the shell's re-authentication).
- Accessibility: every tile has an accessible name (date, kind, place), grid arrow-key navigation, focus return after closing the viewer.

### D22. Mobile Photos app API

The app (mobile-apps) backs up through Files' resumable upload into `Photos/<device name>/`, which Photos indexes like any file. From Photos it needs, and this change provides:

- `POST /assets/lookup` with SHA-256 of local originals (the app hashes while uploading; the hash is also how it marks already-backed-up camera-roll items, including ones uploaded from another device). Photos fills `content_sha256` from Files' event data when present, else computes it during `photos.derive`'s full read.
- `GET /timeline/buckets` and `/{key}` with ETags for an offline-capable cached timeline that merges server buckets with not-yet-uploaded local items by `taken_local`.
- Derivative URLs with `v=` for immutable on-device caching; `GET /assets/{id}/original` for full downloads and video playback with Range.
- Albums, people, map, search and state endpoints as in D15; SSE `photos.*` events through `stube_core`.
- `GET /status` for the server's analyzer and processing state ("12 photos still processing").

## Problem types

| type                                               | status | when                                                                                  |
| -------------------------------------------------- | ------ | ------------------------------------------------------------------------------------- |
| `urn:stube:problem:photos:derivative-unavailable`  | 404    | derivative not generated yet or failed; extension `state: "pending" \| "failed"`       |
| `urn:stube:problem:photos:source-unavailable`      | 503    | original cannot be read now (external mount offline); `Retry-After: 30`               |
| `urn:stube:problem:photos:faces-disabled`          | 409    | face mutation while `face_recognition` is off or no intelligence implementation       |
| `urn:stube:problem:photos:album-limit`             | 409    | adding would exceed 50 000 items                                                      |
| `urn:stube:problem:photos:library-too-large`       | 503    | the caller's visible library exceeds `max_library_set`                                |

Core types used: `validation` 400 (bad bucket key, bbox, cursor, field values, merge into itself), `unauthenticated` 401, `step-up-required` 401 (hidden view), `forbidden` 403, `household-required` 403, `not-found` 404, `precondition-failed` 412, `idempotency-key-reused` 422, `conflict` 409 (in-flight idempotent retry), `insufficient-storage` 507 (derivative `put` over household quota: the job retries later, never surfaces to a request). Core search problems pass through the facade (`urn:stube:problem:search:semantic-unavailable`, `…:invalid-cursor`).

## Data portability

- **On disk (blob store):** derivatives under hint `photos/derived/<asset>/<variant>.<ext>` and Stube XMP sidecars under `<original path>.xmp` (D5), listed in blob-storage's `manifest.jsonl`; the recovery recipe therefore puts each sidecar next to its original.
- **Export** (`Exporter`, formats `{name: "xmp", standard: "XMP (ISO 16684-1)", ext: "xmp"}` and `{name: "photos-json", standard: "JSON Lines (Stube photos library v1)", ext: "jsonl"}`), under `photos/`:
  - `library.jsonl`: one line per asset the export target owns (account export: assets whose file the account owns or that are in albums it owns; household export: all): `{asset, file_path, storage, taken_local, tz_offset_min, location, place, description, people: [names], favourite_by: [accounts], archived_by, hidden_by, albums: [album ids]}`. Account exports list only the account's own state.
  - `albums/<sanitised title> (<short id>)/album.json` (`{id, title, description, created_at, owner, items: [{asset, path: "../../../files/<file_path>" | null, file_path, included: bool}]}`) and one `<file name>.xmp` per item, with `dc:subject` including the album title. Originals are not duplicated: `path` points into the `files/` folder that Files' exporter writes in the same archive; items whose original is not in the archive (external mounts, files owned by others in an account export) have `included: false`.
  - `people.json`: named persons and their asset ids (household export only, and only when faces are on).
  - Face embeddings, asset embeddings and derivatives are derived data and never exported.

## Cross-change needs

| # | what                                                                                                                                                                                         | from                         |
| - | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- |
| N1 | Object-content read service (D2 shape) for `files/file`, covering managed blobs and external-mount entries, with range reads, a content `version`, `Unavailable` for offline mounts, and the subscriber-declared `reads_content` grant. Additive SDK change (contract minor bump); also needed by `music`. | `files` (+ core-foundation/jobs-and-events amendment for the `EventSubscriber` flag) |
| N2 | `dev.stube.files.file.{created,updated,moved,trashed,restored,deleted}` and `.snapshot` (SnapshotSource) with data `{media_type, size, name, path, folder, version, owner (account global id or null), storage: managed|external, sha256?}`; folder `moved`/`trashed`/`restored`/`deleted` with `{old_path, path}`, or per-descendant file events. | `files` |
| N3 | `files/file` authz type with permissions `view` and `edit` (arrow targets of `photos/asset#source`).                                                                                       | `files` |
| N4 | Web `ModuleContext` with `api`, `navigate`, `onRouteChange`, `theme`, window id/title/badge, `open(globalId)`, drag-and-drop of `application/x-stube-object`, a step-up re-authentication hook, and the embedding of module bundles from the crate. | `client-architecture` |
| N5 | A public share surface: the shell route for `/s/#<token>` redeems the link and mounts the owning module's bundle with a link-principal `ModuleContext` (no shell chrome).                    | `client-architecture` |
| N6 | Container image with `vips` (libheif + libde265, libavif, libwebp, libjpeg-turbo, optional libraw) and `ffmpeg`/`ffprobe`; the GeoNames extract and Natural Earth basemap downloaded at install with pinned SHA-256 into the data volume; a provider for the reserved `scratch` capability (per-module temp dir under the data dir). | `distribution` (scratch provider: core-foundation amendment, unowned in the brief) |
| N7 | Implementation of `PhotoIntelligence` (D13), clustering, the `QueryEmbedder` for the declared space, backfill when settings turn on, and migrations from `m_photos` 0005.                     | `photo-intelligence` |
| N8 | Photos app: SHA-256 of each uploaded original, `Photos/<device name>/` target folder, use of `POST /assets/lookup` and bucket ETags.                                                       | `mobile-apps` |
| N9 | A way for a job to attach a blob it just `put` (`Grant::Receipt`) without a user principal (Open Question 4).                                                                                 | `blob-storage` (amendment) |

## Amendments to core-foundation's Photos walkthrough

1. Capabilities are `db, blobs, search, activity, jobs, events, mcp, authz, scratch` (adds `activity` for album activities and `scratch` for decoding).
2. Originals are read through the object-content service (N1), not by referencing the file's blob with `Grant::Via` (D2). Photos references only its own derived blobs, with `Grant::Receipt`.
3. The subscriber also covers video MIME types and XMP sidecar files, and folder events.
4. `AuthzTypeDef`s are `photos/asset`, `photos/album` and `photos/person` (walkthrough named only `photos/album`).
5. Embedding and face jobs belong to photo-intelligence through the D13 hook, in the same crate and module id.
6. Settings: household `face_recognition` (as in the walkthrough) plus `semantic_search`; account settings in D19.

No `Module` trait or `ModuleCtx` change is made by this change. N1 is an additive SDK change owned elsewhere (WIT sketch in D2).

## Risks / Trade-offs

- **Large libraries and `list_objects`.** Timeline queries intersect with an authz-computed id set; above 100 000 ids authorization does not cache the set, and above `max_library_set` Photos refuses. → Typical family libraries are below; the limit is configurable and documented; a later change can add a denormalised per-account visibility table fed by authz type revisions.
- **Decoding untrusted media** (libheif, ffmpeg CVEs). → Child processes with rlimits, no network, timeouts, pixel caps, metadata parsed by pure-Rust header readers; the image is rebuilt by distribution on security releases.
- **HEVC patents and LGPL libraries** in the image. → Decoding only (no encoding), dynamic linking, documented in distribution; admins can disable HEIC by removing libheif (assets then fail with `unsupported-format`).
- **Per-viewer bucket etags cost a full aggregate** per request. → Index-only scan on `assets_timeline` joined with `unnest`; cached per (principal set hash, view, authz revision, photos revision) for 30 s in process.
- **Person visibility by face** makes person reads cost `check_batch` calls. → At most 50 faces probed per person, newest first; the list endpoint batches across persons (≤ 1 000 objects per `check_batch`).
- **Live Photo heuristics** may pair unrelated clips. → Strict rules (same folder and stem, ≤ 5 s, ≤ 2 s apart, or identical Apple content identifier); a wrong pair is undone by moving either file.
- **Tile URL privacy.** → Off by default; admin docs warn; link principals never get it.
- **Hidden is not access control.** → UI copy and docs say so explicitly; it only filters the hider's views and needs recent authentication.
- **Depends on N1.** Without the content service no asset gets metadata or derivatives. → Groups 1–5 (scaffold, schema, authz, parsers, ingestion rows) land without it; groups 6–8 wait for it.

## Migration Plan

- New module: the binary gains Cargo feature `photos` (default on). First start creates `m_photos` and applies 0001–0004; enabling the module for a household triggers the Files snapshot backfill (jobs-and-events D12), so existing files are indexed without user action.
- Forward-only, schema-only migrations (core-foundation D6). Rollback: stop the server, restore the pre-upgrade database backup, start the previous binary; for the first release, disabling the module and `DELETE /api/v1/household/modules/photos/data` per household removes all Photos data and blob references, and `DROP SCHEMA m_photos CASCADE` after removing the feature removes the schema.
- Derived data is rebuildable: `POST /assets/{id}/reprocess`, or purge and re-enable, regenerates everything from Files.

## Open Questions

1. Household deletion: core-foundation's purge covers module tables only on `module purge`; it is unclear which change deletes `m_*` rows of a deleted household. Photos assumes the core runs every module's purge on household deletion (as identity's hard delete implies) and adds no instance work.
2. Whether Files emits per-descendant events for folder operations or folder events with paths (N2); Photos handles both.
3. Whether the `scratch` provider lands before Photos group 6; otherwise derivation falls back to Unix pipes for images (videos and HEIC stay pending).
4. `Blobs::reference` takes a `&Principal`; blob-storage records service-principal references with `account_id` NULL but no change says how a job obtains such a principal. Photos needs a host-minted service principal for its job scope (or a `reference` variant taking a `TxScope` for `Grant::Receipt`); this is listed for blob-storage as an amendment.

# Design

## Context

Photos is the second feature module after Files. It relies on the core contract (core-foundation D1–D18), the gateway's `RouteSpec`, idempotency and sealed cursors (api-gateway), principals and link tokens (identity), `AuthzTypeDef`, sharing and share links (authorization), `JobKind`, `EventSubscriber { backfill: true }` and `SnapshotSource` delivery (jobs-and-events), `ToolSpec`/`ResourceSpec` and parity (mcp-host), `Blobs::put/reference/read/release` (blob-storage), and `Search`, `SearchSource`, `QueryEmbedder` and `Activity` (search-and-activity). Requirements live in `specs/`; motivation in proposal.md.

The MVP brief fixes: object types `photos/asset`, `photos/album`, `photos/person` (the last owned by photo-intelligence, reconciliation F2); events `dev.stube.photos.<type>.<verb>`; Files owns bytes and the Photos app backs up into Files under `Photos/<device name>/`; derived data is owned by the deriving module; external mounts emit the same `files.file.*` events; faces are opt-in per household and deletable; embeddings are derived data. Other MVP changes are written in parallel; what this change needs from them is listed under "Cross-change needs" and nowhere assumed in more detail.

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
    .content_reads(&["files/file"])          // explicit, shown in the household Apps admin (reconciliation F21)
    .default_enabled(true)
    .secret_keys(&[])
```

- No `requires`: Photos learns about files from events (walkthrough). Startup still fails closed when the `files` module's `SnapshotSource` for `dev.stube.files.file` is missing (core-foundation D3 validator), so the instance must compile Files in.
- Crate layout: `stube-photos/src/{lib.rs, config.rs, authz.rs, ingest/, meta/ (exif, xmp, video, time), derive/ (sandbox, variants, thumbhash), geo/, timeline.rs, albums.rs, people.rs, intelligence.rs, search.rs, http/, mcp.rs, export.rs, events.rs}`, `migrations/`, `web/` (Svelte 5 bundle, built by Vite and embedded with `include_bytes!` through the client-architecture build step).
- Pure helper crates (`kind = "helper"`): `stube-xmp` (XMP sidecar read/write, MWG regions; no I/O beyond `&[u8]`) so Files or a future importer can reuse it. EXIF and container parsing use `nom-exif` (pure Rust, header-only reads). Pixel work is never done in-process (D6).
- `scratch` (core-foundation R66) is needed for video poster frames and HEIC/RAW decoding, which need seekable files. Its contract and provider are music groups 1–2 (reconciliation F16).
- Photos requires the next module-contract minor that contains `Content::read_for`, `content_reads` and job/event-scope writes (reconciliation F25).
- Capabilities are declared as their providers land, as in files: this server provides `db`, `blobs`, `events`, `mcp`, `authz` and `scratch` today, so `search`, `activity` and `jobs` join the manifest in the groups that first use them (startup refuses a declared capability no compiled-in component provides).

### D2. Reading originals

The walkthrough planned `Blobs::reference(…, Grant::Via(file))` so Photos could `Blobs::read` the file's blob. That does not work: `Grant::Via` needs a principal with `view` on the file (event deliveries and jobs have none), a Photos reference would keep deleted originals alive, and external-mount files have no blob. Photos therefore reads every original, managed or external, through Files' object-content service (files groups 1–2; reconciliation F10, F13, F21):

- **Jobs** (`photos.extract`, `photos.derive`) call `ctx.content().read(job_scope, file_gid, range)`. The service allows the `Job` actor because Photos declares `content_reads: ["files/file"]` and a subscriber for `dev.stube.files.file.*`.
- **Requests** (`GET /assets/{id}/original`, `/motion`) call `ctx.content().read_for(request_scope, file_gid, via = asset_gid, range)`; `/motion` revalidates the pairing and uses the clip's own asset and file, because no relation links the photo to the clip's file and adding one would widen grants. Today (#508) every link principal gets 404 from `/motion`, whatever tuples it holds. Once scoped content-read support (motion-only, not `view`) exists from authorization and the content service, which it does not yet, a principal may get motion with a valid companion for the specific entry (an album item, task 13.2, or a single-asset link, task 13.3) or with independent rights on the clip; every other check still applies (see "Live Photo clips in shares"). `read_for` takes no version, so the route compares the returned etag with the `file_etag` extraction stored and answers 404 on a mismatch or a missing tag; `If-Range` keeps a range only for that strong tag. A version parameter on `read_for` is a content-service dependency. The service checks the principal's `view` on the asset (`via`, a Photos object) and that the asset's `source` relation points at the file, so album viewers and link principals who cannot see the file in Files still get originals Photos authorized; the service audits the read. Photos applies the link download rule (D7) before calling it.
- `ContentRead.meta.etag` is stored as `file_etag`; a different etag restarts extraction. `files:mount-unavailable` maps to `urn:stube:problem:photos:source-unavailable` (503) for requests and to a job `Retry` for jobs; `range-not-satisfiable` passes through.

Photos never references or reads Files' blobs directly.

### D3. Ingestion

`photos.files` matches only `dev.stube.files.file.snapshot` and has `backfill: true`; `photos.files.live` matches live Files lifecycle events without backfill. Both use the ingestion handler. `photos.extract.recovery` is a second snapshot backfill subscriber introduced with group 6 (`photos.sidecar.pairing.recovery.v1` is a third, described under "Sidecar ownership"): it has its own lane, so an upgrade still sees existing Photos rows after the original `photos.files` lane has completed. The `photos.extract.recovery.v2` lane repeats the snapshot on upgrade. It requeues pending assets and returns a live, version-matched QuickTime-family video to pending when its container capture time is exactly the zero header epoch and it has no member date override. Extraction uses the modification time from the validated Files content read as its last candidate. Content access comes from the manifest's `content_reads` (D1). Ingestion runs in the delivery `HouseholdTx` and only writes rows and enqueues jobs; it never reads bytes.

Accepted files (by `data.media_type`, falling back to the extension when the type is `application/octet-stream`):

| kind     | media types                                                                                                                                      |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| photo    | `image/jpeg`, `image/png`, `image/webp`, `image/avif`, `image/heic`, `image/heif`, `image/gif`, `image/tiff`, `image/x-adobe-dng`, `image/x-canon-cr2`, `image/x-canon-cr3`, `image/x-nikon-nef`, `image/x-sony-arw`, `image/x-fuji-raf`, `image/x-olympus-orf`, `image/x-panasonic-rw2` |
| video    | `video/mp4`, `video/quicktime`, `video/x-matroska`, `video/webm`, `video/3gpp`, `video/x-msvideo`                                                 |
| sidecar  | `application/rdf+xml` or extension `.xmp`                                                                                                        |

Event data is Files' (`id, space, parent, name, path, media_type, size, modified_at, origin, blake3, mount, content_version, live, changed, written_by`; folder events `id, space, parent, name, path, old_path, old_parent`). Handling is idempotent by `(file_id, content_version)`; the subscriber is at-least-once:

| event                                   | effect                                                                                                                                                                                                                                                                   |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `file.created`, `file.snapshot`         | media file: upsert `assets` (`state = 'pending'`, new UUIDv7, `revision = 1`, `content_blake3` from `data.blake3` for managed files), write the `source` tuple (D7) in the delivery's event scope (reconciliation F3), and publish `photos.asset.created` for a new asset. Sidecar file: upsert `sidecar_files` (stamping `pairing_revision = 1`), recompute its owner by the order under "Sidecar ownership" and extract again every asset that gained or lost it; a known sidecar arriving with a new version also re-extracts its owner. A snapshot of a known file with the same version is a no-op, and so is the same sidecar at the same version. New assets enqueue `photos.extract`. The extraction recovery lane handles existing assets as described above. |
| `file.updated` with `changed` containing `content` (new version) | set `state = 'pending'` keeping overrides and per-account state, enqueue `photos.extract`.                                                                                                                                                                              |
| `file.moved`, and `file.updated` with `changed` containing `name` (rename) | update `file_name`, `file_path`, `folder_path`; re-pair sidecars and Live Photo partners; re-submit the search document; no re-extraction.                                                                                                                                            |
| `file.trashed` / `file.restored`        | set or clear `trashed_at`; trashed assets are invisible everywhere except to the exporter of the owner (they are still the user's data until purged). A `restored` file may have another name, folder or space; then its place is updated as after `file.moved`. |
| `file.deleted`                          | delete the asset in one transaction: `Authz::remove_object`, release its blobs (`Blobs::release(owner, None)`), call the hook's `asset_deleted`, delete rows (album items, state cascade), publish `photos.asset.deleted`. Core search and activity drop it on that event.                         |
| `folder.moved`, and `folder.updated` with `changed` containing `name` or `path` (rename) | rewrite the `folder_path` prefix `data.old_path` → `data.path` for assets and sidecar files (one statement per table), re-submit search documents in a job (`photos.reindex-folder`, dedup by folder).                                                                                             |
| `folder.trashed`/`restored`             | same as the file events for every asset under the folder path, batched in a job (`photos.folder-lifecycle`, 1 000 assets per transaction). `folder.deleted` is not consumed: Files publishes `file.deleted` for every file first, and a stored path may belong to another folder by then. |
| other media types                       | ignored (no row).                                                                                                                                                                                                                                                        |

Every folder event acts only on rows of `data.space`: folder paths are relative to a space, so two spaces of one household can hold the same path. An event without a valid `space` fails as `invalid-event` and changes nothing; rows with no space are never matched, so a destructive event cannot widen to them. A rename or move without `old_path`, which Files published before files 38.1, changes nothing and is not an error. Files later repeats the place of such files (files D10): a `file.moved` with an empty `changed` and an unchanged content version. Photos updates the path from it if the path differs, and does nothing otherwise.

A `file.moved` of a live file also shows a photo that only a folder's trash hid (`trashed_by_folder` is set): that folder had the path Photos still stored. A photo whose own file is in the trash stays hidden, because a trashed file is never moved.

**Sidecar ownership.** A sidecar belongs to at most one asset, and the owner is a pure function of the photos and sidecars the folder holds now, so every arrival order (sidecar first, photo first, interleaved) ends in the same pairing:

0. Sidecar and asset must share the same Files space (`space_id`). A sidecar with `space_id = NULL` (unknown legacy scope) never pairs with anything; pairing and sidecar loading fail closed until a Files snapshot hydrates the value. A sidecar from one private home never pairs with an asset from a different private home even when their relative folder paths collide.
1. Only photos own sidecars; a video never does, even when its name matches (`clip.mp4.xmp` stays unpaired).
2. A photo whose file name plus `.xmp` equals the sidecar's name, ignoring case, beats every photo that only shares the sidecar's stem (`IMG_1.JPG.xmp` belongs to `IMG_1.JPG`, never to `IMG_1.JPG.PNG` while `IMG_1.JPG` exists).
3. Within a tier the lowest lower-cased file name wins, then the lowest file name in byte order, then the lowest asset id. So with `IMG_1.HEIC`, `IMG_1.JPG` and `IMG_1.MOV`, `IMG_1.xmp` belongs to `IMG_1.HEIC`; the asset id only matters for names that cannot coexist in one Files folder.

An asset that has several sidecars imports the one named `<file name>.xmp` first, then the lowest file id. Whenever a photo or sidecar arrival changes an owner, Photos extracts the losing and the gaining asset again in the same transaction (extraction reads the pairing as it is then, so the loser drops everything it imported from the sidecar). It does not extract anything again when the owner and the sidecar's version are unchanged, which makes redelivery and snapshot replays free. Rename and move events do not re-evaluate pairing yet; that gap is tracked separately.

Every transaction that pairs or deletes (a photo arrival, a sidecar arrival or upsert, new content, a file deletion, the pairing recovery) takes a household-scoped transaction advisory lock (`stube/photos/sidecar-pairing/<household>`) before its first write to assets or sidecar rows. Owner computation therefore sees the committed rows of every other arrival, so concurrent lanes end in the pairing a sequential run would, and no transaction waits for the lock while holding a row its holder needs, so no lock cycle forms. The lock is per household because a sidecar's upsert can change its folder, which a folder-scoped key would not cover.

**Pairing recovery.** Releases before this one paired sidecars by arrival order and let videos hold them, so existing rows can name the wrong asset, and an asset can still carry fields it imported from a sidecar it has since lost. The snapshot backfill subscriber `photos.sidecar.pairing.recovery.v1` repairs that without a re-upload: for each sidecar snapshot it settles the sidecar's row at most once (`pairing_revision` goes from 0 to 1 in the same transaction, so a replay finds nothing to do), recomputes the owner, and extracts again the owner even when it does not change (it may have chosen its metadata before the full file name took priority), the previous owner when it did change, and every other asset in the folder that matches the sidecar by full name or stem, whatever its kind, because it may have imported the sidecar while it held it. The work is bounded: one sidecar and one household transaction per event, at most 64 look-alike assets per sidecar, and nothing outside the event's household. When a folder holds more than 64 assets matching one legacy sidecar, the assets beyond the first 64 by id are not extracted again by the recovery and keep any fields imported from that sidecar until their next extraction (a content change or a reprocess); a bounded continuation would need its own job kind with a persisted keyset cursor and is left as a follow-up. Extraction clears or replaces what a lost sidecar had provided. Recovery uses a two-phase approach: Phase 1 sets `space_id` on the sidecar from the event; Phase 2 checks whether a scoped candidate asset exists before settling (`pairing_revision` 0→1). A sidecar whose `space_id` is not yet known is not settled, preventing premature settlement when the sidecar snapshot arrives before the asset snapshot hydrates `assets.space_id`. Migration 3 adds `sidecar_files.pairing_revision smallint NOT NULL DEFAULT 0`; it rewrites no row and is rolled back with `ALTER TABLE sidecar_files DROP COLUMN pairing_revision`. Migration 4 adds `space_id uuid` to both `assets` and `sidecar_files`; rows from before the migration keep `space_id = NULL` (unknown scope) and pair with nothing until a Files snapshot hydrates them; rolled back with `ALTER TABLE m_photos.assets DROP COLUMN space_id; ALTER TABLE m_photos.sidecar_files DROP COLUMN space_id`.

External mounts: files on mounts arrive through the same events with `data.origin = "external"` and `blake3: null`; Photos computes BLAKE3 during `photos.derive`'s full read. Photos treats them identically, except: no asset has a job of its own; `photos.mounted`, one job per household in its own queue, works through the rows (`files` design D29), and a `files:mount-unavailable` puts the folder behind the others without using up an attempt; the asset keeps its last good derivatives; the hook is told that the photo is `mounted`, so it waits behind fresh uploads and faces can leave it out; Stube XMP sidecars are written to Photos' blob space as for managed files (mounts are read-only).

**Live Photos.** A video whose folder and stem match a photo (`IMG_1.MOV` ↔ `IMG_1.HEIC`; stems compare case-insensitively without the last extension), duration ≤ 5 s and capture times within 2 s, or whose QuickTime `com.apple.quicktime.content.identifier` equals the photo's Apple MakerNote ContentIdentifier and that sits in the same folder, becomes the photo's `motion` partner: `assets.motion_of` is set on the video, which is then excluded from timeline, albums and search, and served through `GET /assets/{id}/motion`. The timeline items, month counts, asset detail, original and lookup withhold the clip only from a viewer who can view its untrashed still while the pair still holds the clip's place: both rows `ready`, the clip a video with a stored etag, and both in one known space and folder (the structural conditions of `/motion` and `pairing::eligible`; one SQL condition, `pair_holds!`, serves every surface), so a clip that moved away is an ordinary video again and a pair that passes `eligible` never shows a badge and the same clip as a separate video. Residual: a rename inside one folder that breaks a stem pair keeps the clip withheld until a trigger re-plans it, because the identifier and stem rules stay out of SQL; a viewer who cannot sees it as an ordinary video, without `motion_of`, the still's id or any other hint of the pair, and its thumbnail, detail and original follow the clip's own grants. Timeline items and the asset detail carry `has_motion`, true only when `GET /assets/{id}/motion` would serve the caller the clip: the caller is not a link, the asset is a ready photo, its paired clip is ready, untrashed, in the same known space and has a stored etag, the pairing is `pairing::eligible`, the caller can view the clip (a member of the request's visible ids for items, one `view` check for the detail) and has not hidden it. It never names the clip, so the field stays false for a clip-only viewer's clip and for every caller who could not open the motion. A page loads its candidate clips in one query and the detail in one, and eligibility is checked in Rust, not SQL. Pairing writes no revision: the statement trigger on `assets` (migration 0002) already bumps the household's timeline revision on every UPDATE, which invalidates the server cache, and a bumped clip revision would show a viewer who sees only the clip, or only the still, that the pair changed. The bucket fingerprint (hashed into the ETag, so no raw value leaves the server) carries, for each still, only the paired clips in the caller's visible set: a clip outside it contributes nothing, so a viewer of the still alone sees no trace of the clip. For a visible clip it carries the clip's id and revision, its state, whether it is trashed and has an etag, its content identifier, the still's identifier and the caller's hidden flag on the clip, because identify writes the identifier and backfills the etag without a revision bump; folder, name and time changes already bump the revision through the Files update. Pairing, clearing and gaining or losing view of a visible clip therefore change the ETag for viewers of both. The asset detail has no ETag or conditional caching, so its `has_motion` is computed per request and is not tied to `revision`. Albums, search and viewer playback follow in a later layer. Unpairing happens when either file moves away or is deleted. Both rules apply only within one Files space and one folder, so a pairing never reaches a file outside the folder whose editor caused it (an identifier copied from a clip in a folder the member can only view pairs nothing); an asset with an unknown (`NULL`) space never pairs. An identifier match wins over a stem match; among competing pairings the closer capture time wins, then the photo's lower-cased file name, byte-order file name and id, then the video's. Pairing is greedy in that order and one-to-one, not a maximum matching, and does not depend on arrival order (`pairing::match_motion`). A group of assets sharing an identifier, or a stem in one folder, with more than 16 photos or more than 16 videos yields no pairs; only that group is skipped, so its members may still pair through their other group, and whoever can write to the folder can keep look-alikes from pairing this way but never hide or leak one.

**Live Photo lifecycle.** `pairing_plan::plan` is a read-only planner for the assets a trigger names: it writes nothing and its caller must hold the pairing lock. A candidate is a live row of the household that is `ready`, untrashed and in a known space; a video also needs a stored `file_etag`, because the motion read refuses a clip without one. The plan weighs the seeds, their stored partners and everything reachable through a shared folder and identifier or a shared folder and stem. `clear` lists every video whose stored `motion_of` is non-null and changes: stale pairs, the non-candidate clips (pending, trashed or without an etag) of any still in the group, and videos that `set` moves to another still; `set` lists only pairs not yet stored. Applying all of `clear` and then all of `set` never meets the unique index (migration 0008), in any order. Connected-group overflow: a group of more than 128 candidates plans no new pairs, because a partial group could pair a clip that a member outside it fits better, and no step reads more than 129 rows; stale pairs still clear, since clearing never needs the rest of the group. Stored partners are followed only within one space and folder, and a stored clip in another space or folder than its still is cleared, even on overflow, because such a pair can never be eligible. A pair is planned, or kept when a seed touches it, only while the set of accounts and links holding `edit` on the photo's Files file equals the set on the video's file (`Authz::list_subjects`, folder grants included, read once per file per plan). Files lets a member with `edit` on one file rename it, replace its content or change its identifier without editing the folder, so without this rule such a member could make a still pair with, or take over, a clip they cannot edit; with it, a refused pair is excluded from the matching and the group is matched again, so a refused better match releases neither its still nor its clip, and each keeps the pair it had unless that pair also fails the rule. An authorization engine failure retries the job; an invalid request fails it. Accepted residual: a grant added later without any file change leaves a legitimate pair standing until a trigger re-plans it. `pairing_apply::reconcile` takes the pairing lock, plans and writes inside the caller's transaction: one UPDATE clears every video in `clear`, then each pair in `set` is written by an UPDATE that re-checks the clip (still unpaired, `ready`, untrashed, in the planned space, with the planned `file_etag`) after a `FOR SHARE` lock on the still (still `ready`, untrashed, in that space). A Files update can change a row between planning and writing without taking the lock, so a pair that fails the check is reported as skipped and written nowhere; the trigger for whatever changed the row repairs it. Clearing is never re-checked. The `photos.pair` job (payload: at most 64 sorted, distinct seed ids; a longer list is split over several jobs by the enqueue helper) runs `reconcile` in its own transaction and commits. While `[modules.photos] live_photos_pairing` is off, which is the default, the job returns success without opening a transaction and `enqueue_pair` enqueues nothing. A deadlock (40P01), serialization failure (40001), lock timeout (55P03) or a race on the one-clip-per-still index retries; other database errors fail the job and connection errors retry. A skipped pair is not enqueued again: the concurrent change that caused the skip enqueues its own job, so the pair waits for that trigger. Two triggers enqueue `photos.pair` for `[asset]` in the same transaction, only while the gate is on: derive when an asset becomes `ready`, and identify when it updates a `ready` asset (a stored identifier or a backfilled etag). Photos disabled for the household makes the enqueue a no-op, and any other enqueue failure retries the parent job. The file events enqueue it too (3c), for the changed asset: updated with new content or name, moved, trashed and restored, and deleted, where the surviving partner of a stored pair is the seed. Folder events enqueue it as well (3d): a folder trash seeds only the assets that hold a stored pair, so its cost follows the number of pairs; a folder restore seeds every restored `ready` asset, in jobs of at most 64 seeds, so its cost follows the folder's size (a pending asset is seeded by derive once it is ready); a folder delete inherits the file delete. A folder update or move needs no trigger: it only rewrites the path prefix of the whole subtree in one space, and both partners of every pair, whether by identifier or by stem, share one folder, so a move within one space carries both of them together and a moved subtree cannot gain stem partners at its new path. Folder moves, trash and restore act only on the event's space (#531), and the seeds of a trash or restore come from the rows of that one scoped `UPDATE ... RETURNING`; a folder delete seeds through the scoped file lookup and `delete_file`. Derive is the only production code that sets an asset `ready`; the other transitions in the source are test fixtures. The recovery lane arrives in a later layer.

Before activation:

- Overflow recovery: done. A `photos.pair` job whose seeds overflow together is split in half until only the crowded group is left out, and the hourly `photos.pair-sweep` (below) seeds that group again, so it pairs once it shrinks below the cap.
- Scan cost of the key lookups: measured, no index added. On 100 000 assets in one folder (PostgreSQL 16, synthetic rows without the metadata columns, no RLS) one expansion took 0.1 to 0.2 s, a first sweep 1.2 s and a sweep that finds nothing 14 ms, all in background jobs. Indexes on the identifier and the stem do not change the plan, because the planner cannot use them for the `OR` of both keys.
- Expansion across spaces through stale pairs: fixed in code. Stored partners are followed only within one space and folder, so a stale cross-space pair no longer pulls both groups into one plan.
- Stem parity for non-ASCII names: Rust's `to_lowercase` and Postgres `lower()` can differ on Unicode, so the planner's key and the matcher's stem rule can disagree when two names differ only in the case of such a letter. Accepted: such a pair may stay two items unless it shares an identifier; camera names are ASCII.
- Turning the gate off lets every pair go: the hourly `photos.pair-sweep` clears `motion_of` of each paired clip through `pairing_apply::apply` (SA-7). Nothing else changes, so no file, flag or album row is lost, and turning the gate on again pairs the clips again.
- Stale pairs after a concurrent rename or content change are covered by the file triggers above (a content change NULLs `file_etag` and sets the row pending, so the clip stops being a candidate, and `/motion` already returns 404 for a clip without an etag).
- Real Live Photo pair verification end to end, in the browser through `/motion`.
- The legacy MP4 etag backfill: covered in code by `photos.etag.recovery.v1`, which stores the etag of ready non-QuickTime videos and then enqueues `photos.pair` for the asset, but not deployed or checked against real data, so it stays a prerequisite until it has run and the etag-less videos are gone; a video that is still etag-less (offline source, deleted file) is not a candidate.
- Companion revocation hooks into `cleared` once the sharing layer exists.
- First activation pairs the existing library: done by `photos.pair-sweep`, a recurring job per household (every hour, at minute 23). While `live_photos_pairing` is on it reads the ready, untrashed clips with an etag and no still, by id in pages of 1024, that share a space and folder and either the identifier, or the stem with a length of at most 5 s and a capture time within 2 s, with a photo that has no clip, and enqueues `photos.pair` for them. It writes nothing itself; `photos.pair` still decides, so editors, etags and the one-clip rule hold. A recurring job and not a snapshot lane, because a lane that completes while the gate is off never runs again.
- Withheld-clip rule across shares: the library rule withholds a clip from a viewer who can see its still through `source->view`; when album or link shares arrive, align it with the view access that shares grant (`in_album`, `viewer`), so a clip is withheld, listed and flagged by one rule on both paths (review note on #535).

**Jobs** (all `JobKind`s on queue `photos`, priority 0 unless stated; household-fair by jobs-and-events D4):

| kind                      | does                                                                                           | lease / attempts |
| ------------------------- | ---------------------------------------------------------------------------------------------- | ---------------- |
| `photos.extract`          | read header bytes (≤ 4 MiB, more for MP4 `moov` at end via ranged reads), parse metadata (D4), pair, update asset, geocode, enqueue `photos.derive`, set `state` | 2 min / 8       |
| `photos.identify`         | header-only: read the file head (and the tail of a QuickTime video), parse only the Live Photo content identifier, write it with `identifier_version = content_version` under a guard on the version, trash state and marker; no derive, no revision bump, no state change, no pairing; dedup `identify:<asset>:<content_version>`; skips assets that are missing, trashed, not `ready`, at another version or already read, and households without Photos; eligible media is JPEG, HEIC or HEIF photos and QuickTime videos, and Files' `application/octet-stream` counts by extension (`jpg`, `jpeg`, `heic`, `heif`, `mov`). `photos.identify.recovery.v1`, a snapshot backfill lane of its own, enqueues one such job per live, `ready`, eligible asset whose `identifier_version` is NULL, or whose video has no stored `file_etag`, and writes nothing itself; the job also stores the etag it read where none is stored, never replacing one, because the motion read refuses a clip without one. `photos.etag.recovery.v1`, a second snapshot backfill lane, recovers the etag only, for legacy non-QuickTime videos (an MP4, say): it enqueues the same job for each live, `ready` video without a `file_etag` that the identify lane skips as ineligible, and the job reads one byte of the file, stores the etag without an identifier and leaves the revision and state alone; the Content API exposes no content version, so besides the guard on the asset's `content_version` the job records nothing, and completes, when the size the read reports differs from the asset's stored `size` (the file was replaced and its `file.updated` is still on its way); a replacement of the same size is not caught, and the same size check guards the identifier read | 2 min / 8        |
| `photos.derive`           | full read, sandboxed decode (D6), store derivatives, ThumbHash, set `state = 'ready'`, call the intelligence hook (D13), submit search document | 10 min / 5     |
| `photos.derive.again`     | the work of `photos.derive` for a photo that failed before, enqueued only by the `photos.heic.decode.recovery.v2` snapshot lane: it sets each HEIC or HEIF photo (by its type, or by its name when the type is `application/octet-stream`, which `v1` left out) with `decode-failed`, not trashed and at the snapshot's content version, back to `pending`. No new extraction, because `decode-failed` comes only after one. The lane stores its place in the transaction that enqueues the job, so a photo that fails again is not tried by this lane a second time; priority -1, so new uploads need not wait for the backlog | 10 min / 5     |
| `photos.sidecar`          | write the Stube XMP sidecar blob (D5); dedup `sidecar:<asset>`, `run_at` +30 s debounce          | 1 min / 8        |
| `photos.pair-sweep`       | recurring, every hour per household: with `live_photos_pairing` on, finds clips without a still that have a possible photo and enqueues `photos.pair` for them and writes nothing itself (D3); with it off, clears `motion_of` of the paired clips in pages of 1024 (SA-7); priority -1 | 1 min / 3        |
| `photos.reread`           | recurring, every hour per household: reads the EXIF, as `photos.extract` does, of each HEIC, HEIF and AVIF photo whose capture time came from the file name or the file's time and whose `exif_version` is 0, once, 20 a run with 2 s between runs, and fills in capture time, place, description and camera data under a guard on `content_version`, `revision` and the trash state; an edit by a member stays; stamps `exif_version` (as `photos.extract` does), or nothing when the file cannot be read, which the next hourly run tries again, and after a day (`exif_failed_at`) one run a day; no derivation | 5 min / 3, priority -1 |
| `photos.waiting-check`    | recurring, every hour per household: queues photos again that stayed `pending` for over an hour and whose file can be read, at most three times each (SA-13). It only queues a second job of this kind, which looks once the jobs that waited then have started; 50 photos per job | 2 min / 3        |
| `photos.catch-up`         | recurring, every five minutes per household, and after Photos was turned on: asks Files whether the file of each asset still exists and takes over deletions and the trash state (SA-12); reads one row when no run is due; default queue, priority 1 | 5 min / 5        |
| `photos.reindex-folder`, `photos.folder-lifecycle` | batch work from folder events                                         | 5 min / 8        |
| `photos.member-removed`   | per-account cleanup and album ownership transfer (D20)                                          | 5 min / 8        |

User-triggered `reprocess` enqueues `photos.extract` at priority 1. A permanent failure sets `state = 'failed'` with `error_code` (`unsupported-format`, `decode-failed`, `too-large`, `timeout`, `source-missing`); the asset still appears in the timeline (with its file-derived date) and the UI shows a generic tile.

`photos.extract` writes an asset's metadata only if the asset's effective sidecar, meaning the file and content version of the sidecar it imports, is still the one the attempt read; an asset with no sidecar must still have none. Otherwise the attempt completes without a write and without a `photos.derive` job. Most changes of the pairing or of the sidecar's version enqueue a newer extraction in their own transaction (the dedup key only collapses jobs that are still queued, so that job runs next to the old attempt), but not all do: deleting a sidecar that has no owner, or renaming or moving a sidecar or its asset, changes the effective sidecar without one. So an attempt that drops its write while the asset is still pending, untrashed and at the same content version enqueues a fresh `photos.extract` of that version itself, under the same dedup key, so it collapses with a newer extraction that is already queued. Each attempt reads the sidecar as it is then, so extractions repeat only while the pairing keeps changing, and the asset never stays `pending`. An older attempt that commits last can therefore no longer leave an asset with metadata from a sidecar it has lost or from an older version. An attempt whose asset has a newer content version, is trashed or is no longer pending enqueues nothing.

### D4. Metadata and precedence

Extracted per asset (`meta/`):

- **Capture time.** Candidates in order: (1) user override; (2) XMP sidecar file `exif:DateTimeOriginal`, `photoshop:DateCreated`, `xmp:CreateDate`; (3) embedded XMP; (4) EXIF `DateTimeOriginal` + `OffsetTimeOriginal` (+ `SubSecTimeOriginal`); (5) EXIF `CreateDate`/`DateTimeDigitized`; (6) QuickTime `com.apple.quicktime.creationdate` (has an offset), Matroska `DATE_RECORDED`, then ISO BMFF `mvhd` creation time (UTC); (7) a filename pattern (`IMG_YYYYMMDD_HHMMSS`, `PXL_YYYYMMDD_HHMMSSmmm`, `YYYY-MM-DD HH.MM.SS`, `VID_…`, `Screenshot_…`); (8) the file's modification time from the event. The first candidate present wins; `taken_source` records which.
- **Time zone.** Offset from the winning candidate if it carries one; else derived from EXIF GPS date/time (UTC) minus local time, rounded to 15 minutes, when within ±14 h; else unknown. Photos stores `taken_local` (wall clock, `timestamp`) and `taken_at` (`timestamptz`; with unknown offset the wall clock is interpreted as UTC and `tz_known = false`). **Buckets and ordering use `taken_local`** so a holiday shows in the hours it was lived; `taken_at` is used for cross-device merges and exposed in the API.
- **Location.** User override > sidecar `exif:GPSLatitude/Longitude` > embedded XMP > EXIF GPS > QuickTime ISO 6709 `©xyz`/`com.apple.quicktime.location.ISO6709`. (0, 0) and out-of-range values are discarded.
- **Pixels.** Width, height and EXIF orientation (1–8); dimensions are stored as displayed (after orientation). Video: width, height, rotation matrix, duration, codec, frame rate.
- **Camera.** Make, model, lens, f-number, exposure, ISO, focal length (35 mm equivalent when present).
- **Description.** Override > sidecar `dc:description` > embedded XMP `dc:description` > EXIF `ImageDescription` (ignoring known camera junk strings such as `"OLYMPUS DIGITAL CAMERA"`).
- **Faces from sidecars.** Only named MWG `mwg-rs:Regions` of type `Face` are kept, taken from the sidecar file when it has any and otherwise from the embedded XMP, and handed to the hook (`imported_regions`, D13); photo-intelligence decides how to store them. Regions without a name, regions of other types and regions whose area is not finite, outside 0–1 for the centre or outside (0, 1] for the size are dropped, each source before the choice between them. Photos stores no faces.
- **Rating.** `xmp:Rating` is kept as `rating` (0–5) for display and export; it sets no one's favourite (Files event data names no owner, reconciliation F30).

Limits: header parse ≤ 4 MiB (configurable), XMP packet ≤ 1 MiB, nested containers ≤ 8 levels; anything larger is truncated and logged, never an error. Strings are NFC-normalised, control characters stripped, capped at 2 KiB.

### D5. XMP sidecars (portability)

- **Read:** sidecar files from Files (D3), embedded XMP.
- **Write:** After any user edit that affects the sidecar (description, capture time, location) or a change of named faces reported by the hook (`PhotosStore::sidecars_changed`), `photos.sidecar` renders one XMP packet per asset with `stube-xmp`, stores it with `Blobs::put` and attaches it with `Blobs::reference(…, Grant::Receipt(&receipt), hint)`. This runs in the job's scope, which files' core amendment allows for `Grant::Receipt` (reconciliation F3); the reference has `account_id` NULL and is charged to the household. The previous sidecar blob is released in the same transaction.
- **Path hint:** `<file_path>.xmp` (e.g. `Photos/Pixel 8/PXL_20260704_101500.jpg.xmp`), so blob-storage's recovery manifest places it next to the original that Files' hint names. Darktable and digiKam read `<name>.<ext>.xmp`.
- **Content:** `dc:description`; `exif:DateTimeOriginal` with offset; `exif:GPSLatitude/Longitude/Altitude`; `xmp:Rating` as read (never derived from per-account favourites); `mwg-rs:Regions` (`Face`, normalised `stArea` centre-based box, `mwg-rs:Name`) for the named faces the hook returns (`named_regions`, D13); `dc:subject` = album titles the asset is in **only** in the exporter's copy for the requesting account (album membership is not written to the shared blob, because album titles can be private); `xmpMM:DocumentID` = asset global id; `stube:revision`.
- An external sidecar file present in Files is merged on read but never modified; the Stube sidecar includes the merged result, so after export both exist and the Stube one is authoritative (`<name>.<ext>.xmp` vs the user's `<name>.xmp`).

### D6. Derivatives

| variant   | source                                  | box (fit, no upscale) | stored formats (default)                              | notes                                    |
| --------- | --------------------------------------- | --------------------- | ----------------------------------------------------- | ---------------------------------------- |
| `thumb`   | photo, or video poster                  | 512 × 512             | `webp` q75                                            | grid tiles; 2× of a 256 px row           |
| `preview` | photo, or video poster                  | 1920 × 1920           | `jpeg` q85 (progressive, sRGB)                        | viewer, ML input, MCP resource           |
| `poster`  | video only: frame at min(1 s, 10 %)     | source size, ≤ 3840   | `jpeg` q90 (intermediate, not served)                 | input for thumb/preview, then released   |

- **Formats.** `[modules.photos.derivatives] extra_formats = ["avif"]` (allowed: `avif`, `webp`, `jpeg`) adds variants of `thumb` and `preview` in those formats. The server image includes Debian's `libheif-plugin-aomenc` so libheif has an AV1 encoder for AVIF output; Photos fails startup when the configured decoder/helper executables are missing. `GET …/thumbnail/{variant}` negotiates on `Accept` among stored formats (q-values honoured; default the variant's primary format). No on-the-fly transcoding. `Vary: Accept`.
- **ThumbHash** (≤ 25 bytes) from the 32 px reduction of `thumb`, stored in `assets.thumbhash`, delivered inline in bucket and list payloads as base64.
- **Colour and orientation.** Output is auto-oriented, converted to sRGB, stripped of all metadata (no EXIF or GPS in any derivative), HDR gain maps ignored.
- **Sandbox.** `derive/sandbox.rs` starts the packaged `stube-photos-sandbox` helper for `vips` (`vips thumbnail`/`vips copy`), `ffprobe` and `ffmpeg`. The helper applies `RLIMIT_AS` = `decode_memory` (default 1 GiB), `RLIMIT_CPU`, `RLIMIT_FSIZE` and a wall-clock `decode_timeout` (default 120 s); timeout or job cancellation kills and reaps the whole decoder process group, and seccomp prevents a decoder from signaling processes or escaping that cancellable group. Its environment is reduced to an allow-list (`PATH`, `LANG`, `TMPDIR`, `VIPS_BLOCK_UNTRUSTED=1`, `MALLOC_ARENA_MAX=2`, and `OMP_THREAD_LIMIT=1` for `page-text`); the server's environment, database URL and `_FILE` paths are not inherited. Decoder arguments use canonical absolute input/output paths and do not depend on the caller's working directory. It closes inherited descriptors, sets `PR_SET_NO_NEW_PRIVS`, and installs seccomp rules denying non-`AF_UNIX` sockets, process-directed signal syscalls, `ptrace` and `process_vm_*`. On Linux it requires fully enforced Landlock ABI V3 unless `[modules.photos] allow_weak_sandbox = true`: toolchain/library directories are read-only, only the exact decoder and its ELF interpreter may execute, the one input file is read-only, and a private mode-0700 output directory permits bounded file creation/read/write/removal/truncation only. It grants no symlink creation or `REFER`. The kernel documentation defines `REFER` in ABI V2; ABI V1 always denies cross-directory reparenting, and same-directory replacement does not require `REFER`. This helper requires V3 and grants no `REFER`, so cross-directory rename/link remains denied while decoders may replace files within their output directory. `TRUNCATE` is handled by ABI V3 and is granted only below that output directory. Output files use a 0077 umask; the parent and helper retain trusted output-directory descriptors and read expected single-name outputs with `openat(O_NOFOLLOW)`, require regular files, and enforce per-file byte limits. Decoder stdout and stderr are separately bounded. ffmpeg and ffprobe use `-protocol_whitelist file` on the canonical scratch input path only (`-i file:<scratch>`), and libvips uses `VIPS_BLOCK_UNTRUSTED=1`. The weak-sandbox setting is reported by `GET /status` and the startup log. `MALLOC_ARENA_MAX=2` keeps the address space that threads reserve but do not use small, so that a HEIC of 33 megapixels fits the limit. A progressive JPEG of 162 megapixels does not fit it and has no preview: a known limit. `max_pixels` (default 200 MP) is checked from metadata/header dimensions before decode. libvips with libheif decodes HEIC/AVIF; RAW uses the embedded JPEG preview (`exif` `PreviewImage`/`JpgFromRaw`), falling back to libvips' libraw loader when present. Concurrency is bounded by the `photos` queue's `concurrency` (jobs-and-events D11, default 2).
- Face crops are photo-intelligence's; it reads the preview through `PhotosStore::preview`.
- **Storage and lifecycle.** Each derivative is `Blobs::put` → `Blobs::reference(Grant::Receipt)` with hint `photos/derived/<asset uuid>/<variant>.<ext>`, owner = the asset's global id, recorded in `derivatives`. Regeneration releases old blobs in the same transaction. Deleting the asset releases all (`release(owner, None)`); the module purge releases everything through blob-storage's `module.purged` subscriber.
- **HTTP caching.** URLs carry the content hash prefix: `…/thumbnail/thumb?v=<blake3[0..12]>`. With a matching `v` the response has `Cache-Control: private, max-age=31536000, immutable` and `ETag: "<blake3>"`; without `v` it is `private, no-cache` with the ETag. Link principals get the same headers with `private`.

### D7. Authorization model

```rust
c.add(AuthzTypeDef::new("asset")
    .relation("source", [S::type_("files/file")])          // exactly one, written at ingestion
    .relation("in_album", [S::type_("photos/album")])       // one tuple per album membership
    .relation("viewer", [S::LINK])                          // single-asset share links only
    .permission("library", ["source->view"])                // timeline membership
    .permission("view", ["library", "in_album->view", "viewer"])
    .permission("edit", ["source->edit"])                   // description, date, place
    .permission("share", ["source->share"])                 // create a single-asset link
    .permission("curate", ["source->edit"]) // place on an album for others (amended by photos-family-albums)
    .visibility("view")
    .share_role("viewer", "view"));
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
```

`photos/person` is photo-intelligence's type (reconciliation F2); Photos declares no person type, resolver, events or endpoints.

`photos/asset#viewer` accepts links only, through a link-only share role (authorization sharing): a person or group sees a photo through its file or an album, never by being given the one photo.

- **Cross-module arrows.** `source->view`, `source->edit` and `source->share` read `files/file`'s permissions. Authorization is core, so evaluating another module's type needs no module call; a Files share or unshare changes Photos visibility immediately with no Photos event. The `source` tuple is written in the delivery's event scope, which files' core amendment allows for the calling module's own types (reconciliation F3). No `owner` tuple is written (F30).
- **Albums are private by default** (no `household:manage` term): an admin cannot read a member's private album. Sharing goes through authorization's `/api/v1/shares` and `/api/v1/share-links` with the roles above; Photos adds no share endpoints.
- **Single-asset links.** A principal with asset `share` (`share` on the source file) creates a link with role `viewer` on the asset through `/api/v1/share-links`. The link principal sees the server-made preview and thumbnail of that asset, and of the asset itself only its id, kind, preview state and size (an allow-list of its own, so a field added to the member's answer never reaches a link). It gets no original, file name, capture date, place, people or album. Motion is not carried yet (see "Live Photo clips in shares"), and videos take no link.
- **Adding to an album** needs `edit` on the album and `curate` on each asset, where `curate = source->edit` (amended by `photos-family-albums` design 3: `share` alone does not count, since household managers hold it on every file): view, including view that exists only through another album or a Files view share, never places an asset in front of a new audience. Anyone with album `view` then sees those assets (`in_album->view`). Removing the asset from the album deletes the tuple. `album_items.added_by` records who placed it; subscriber `photos.curation` on `dev.stube.core.share.deleted`/`updated` and `dev.stube.core.membership.removed` enqueues `photos.curation-check` (dedup per household, 30 s debounce), which removes every `in_album` tuple whose `added_by` no longer holds `curate` on the asset (a daily recurring run catches grant changes made through folder moves), so revoking the original Files share also withdraws the asset from albums that member added it to. Album owners who also hold `curate` on the asset are unaffected. The check of an album takes the household's pairing lock before the album's row lock, the order of every pairing job, so it never grants a clip from a pair that a running job is clearing; a deleted folder takes it before it hands album places on, for the same reason.
- **Live Photo clips in shares.** *Albums* (implemented, SA-8): the clip of a still in a shared album is granted to the album's viewers together with the still, by the same `in_album` grant and the same `photos.curation-check`, when the album's owner holds `curate` on the clip as well as on the still. The clip is reachable only as the still's `/motion` (`view` on both, a pair that holds, hidden step-up, 503 for an offline source); everywhere else it stays withheld behind its still, so it is not listed, counted, sorted or searched and its own detail, original and thumbnails are 404. A pair that goes ends the clip's grants at once, in the pairing job's own transaction (`curation::after_pairing`, which also queues the check); a pair that is set reaches the viewers when that check has run. No one adds the photo again. A still shared only through Files keeps its clip private: the clip is its own file and its sharing is explicit. *Single-asset links and album links* (task 13.3, nothing below is implemented): a new link of a still with a paired clip carries the clip only when the sharer holds `share` on both assets (`source->share` on each file); otherwise the still is shared alone, if that is permitted. Existing links never change, and pairing never adds a clip to one.
  - *Provenance.* A carried clip is a companion of one link (link, still, creator). It is not an entry of its own: not listed, not counted, not sorted, no activity.
  - *Removal.* Companion access ends when its link ends (revoked or expired), when the pair breaks (unpairing, or a stale or ineligible pair), or when the recheck finds the creator no longer holds `share` on the still or the clip. Independent grants on the clip have a different provenance and survive.
  - *No automatic grants.* For links, unpairing revokes the companion permanently: re-pairing never restores it, and only a new link creates a new companion. Retried link creation never duplicates the companion.
  - *Scope.* Companion access is motion-only: through the link the clip is reachable only as the still's `/motion`, never in lists, `GET /assets/{clip}`, `/original`, thumbnails, map or search, and it grants no Files access. `Content::read_for` checks `view` on `via` today, so motion-only scope needs scoped content-read support from authorization and the content service that does not exist; this is a dependency, not decided here.
  - *Refusals.* A principal who sees the still without a clip grant gets 404 from `/motion`. In every case all applicable checks apply: `view` on the still, a current eligible pairing (same known space, ready, matching etag), the hidden step-up (401 for an authorized caller), and for album links `link_allow_download` (missing: 404); otherwise 404 `urn:stube:problem:not-found`. Link principals never see location, places or faces.
  - *Prerequisites for links, not done:* authorization's share-links group, the motion-only content-read capability, and 13.3 itself.
- **Files metadata.** `source.file`, `file_path` and the folder are Files identity and directory data: responses include them only when the caller holds `library` (`source->view`) on the asset. Album-only viewers and link principals get neither (the file name stays, as the shared object's name); the asset search document carries no folder path, and the UI hides "Show in Files" without `source.file`.
- **Album link principals** (scope `photos:read`) see the album through `viewer`, its assets through `in_album->view`, derivatives, and originals only when the album has `link_allow_download`. Location is removed for link principals unless the album has `link_show_location`. Faces and persons are never shown to links.
- **Agents** (`Agent` principals) act as their account; destructive tools are confirmed by mcp-host.
- `remove_object` is called for assets and albums in their deleting transactions (authorization D11), in event and job scopes through files' core amendment.

### D8. Per-account state

`asset_account_state (favourite, archived, hidden)` per (asset, account). Effects for that account only:

| state      | timeline | favourites view | archive view | hidden view | albums (own view) | search, map, people |
| ---------- | -------- | --------------- | ------------ | ----------- | ----------------- | ------------------- |
| favourite  | yes      | yes             | –            | –           | yes               | yes                 |
| archived   | no       | yes             | yes          | –           | yes               | yes                 |
| hidden     | no       | no              | no           | yes         | no                | no                  |

`hidden` wins over the others. Hidden is a view filter, not access control: the UI says so, and other viewers are unaffected. Listing the hidden view (and `GET /assets/{id}` of a hidden asset with `?include_hidden=true`) needs `auth_time` within `hidden_reauth` (default 10 min), else 401 `urn:stube:problem:step-up-required`. Without the flag, a hidden asset answers 404 to its own hider, so a shoulder-surfer browsing the timeline cannot open it. The same gate applies to **every** Photos read of that asset by its hider: `thumbnail`, `original`, `motion`, `by-file`, album item listings, the `photos/asset` MCP resource and the object resolver. Each returns the same 404 `not-found` unless the request carries `include_hidden=true` and `auth_time` is within `hidden_reauth`. Because core search and activity render through the resolver, which omits the caller's hidden assets, unified search (`GET /api/v1/search`, `core_search`) drops them too. Other principals are unaffected.

### D9. Timeline

- **Visible set.** For a principal, `L` = asset ids from `Authz::list_objects(p, "library", "photos/asset")` (cached by authorization D7, re-verified per page), minus trashed assets, Live Photo partners, and assets in a state view that excludes them (D8). When `list_objects` returns more than `[modules.photos] max_library_set` (default 200 000) ids, the request fails with 503 `urn:stube:problem:photos:library-too-large` (documented limit; see Risks).
- **Buckets.** Key = `YYYY-MM` of `taken_local` (assets with no date at all use the file time, so every asset has a key). `GET /timeline/buckets?view=timeline|favourites|archive|hidden&kind=photo|video` returns all buckets, newest first: `{key, count, etag}` with `etag = hex(blake3(sorted (asset id, revision, account state version)))[0..16]`, computed in one aggregate over `L` joined with `assets` using `unnest($ids)` and an index on `(household_id, taken_local DESC, id DESC)`. Missing per-account state has version `0`, distinct from the persisted row default `1`. Before aggregation, the cache key hashes `L`, view, kind, the authorization ACL epoch, the household Photos revision and the requesting account's state revision. Triggers update both revision tables in the same transaction as asset or state writes. A transaction with an assigned PostgreSQL transaction ID bypasses the shared cache, so results based on uncommitted writes are neither read from nor published to it. A hit skips the aggregate; entries expire after 30 seconds. The list itself has a strong `ETag` (hash of bucket etags) and answers `304` to `If-None-Match`.
- **Bucket contents.** `GET /timeline/buckets/{key}` returns every visible asset in the month, ordered `taken_local DESC, id DESC`, as compact items `{id, taken_local, no_capture_date?, w, h, kind, duration_ms?, favourite, archived, thumbhash, thumb_v}` (`favourite` and `archived` are the caller's own flags, read from the same per-account state as the view filter, so one account's archive never shows on another's items; `no_capture_date` is `true` when `taken_local` is only the file's time, and otherwise absent, so clients show that day without a time) (≈ 120 B each; a busy month of 3 000 assets ≈ 360 KB before compression). Strong `ETag` = bucket etag; `304` on match. The scrubber and fast scrolling come from the bucket list alone: the client lays out each month's height from `count` and an average aspect ratio, and loads a bucket when it is within one viewport.
- **Listing.** `GET /assets` is keyset-paginated by `(taken_local, id)` with sealed cursors (api-gateway D10, op `photos.assets`), `limit` default 100, max 500, filters `view`, `kind`, `favourite`, `person`, `album`, `from`, `to` (local dates), `country`, `city`, `bbox`, `order=desc|asc`. An album filter intersects `L` with its own visible set (`view` on the album then its items); a person filter lists what D12 says.
- **Sync.** The timeline does not use api-gateway's `/changes` collections: their log returns every id of a collection to anyone with `view` on the collection, and assets in one household are visible to different subsets of members, so a household-wide log would leak ids of private assets. Per-viewer bucket etags give the same "fetch only what changed" with no leak; the mobile app revalidates the bucket list on resume and on SSE `photos.asset.*` events (jobs-and-events client events, `read_permission = view`).

### D10. Map and geocoding

- **Clusters.** `GET /map/clusters?bbox=w,s,e,n&zoom=0..20`: the located photos of the caller's library (D9 set, archive included, hidden excluded) within the box, grouped by a Web Mercator grid of `2^(zoom+2)` cells per axis, one row per cell with a photo: `{latitude, longitude (mean), count, area, cover: {id, thumb_v} (newest), place?}`. `area` is the tight box around the photos in the form `bbox` takes, so a client zooms to it or lists its photos with `GET /timeline/buckets?bbox=`, and both answer the same photos. `place` holds what all the photos share: a city, or only a region or a country. The grid is coarser when the box would touch more than 2 000 cells. Boxes crossing the antimeridian (west greater than east) work. See SA-14.
- **Reverse geocoding: offline, shipped with the server.** The GeoNames places of at least 1 000 inhabitants (`cities1000`, with `admin1CodesASCII`, `countryInfo` and `alternateNamesV2`; CC BY 4.0) are compiled into the server as one compressed file by the crate `stube-geo`, built by the checked-in `scripts/geodata/generate.py` that we run, never at build or run time; the lock file beside it records the sources and their SHA-256. No download, setting or operator step exists, and `[modules.photos.geocoding] dataset` is gone (a configuration that still has it starts and ignores it). A coordinate gets the place it lies most inside the cover of (a cover grows with a place's inhabitants), else the nearest place within 15 km (city only when two countries lie within 15 km), else from 15 to 50 km region and country when they agree; see `photos-search-places`. `photos.extract` stores `place_city` and `place_region` (English names), `place_country` (ISO 3166-1 alpha-2), `place_geoname` and `place_version` (the version of the data and rules); nothing leaves the server. The recurring `photos.geocode-backfill` fills the photos with coordinates and an older `place_version` from the stored coordinates, 200 a run, never reading a file.
- **Basemap.** `GET /map/basemap` serves one GeoJSON file that ships inside the server, in `stube-geo`: land, lakes and borders of Natural Earth 1:50m (public domain) and the GeoNames towns of at least 50 000 inhabitants with their English and German names (about 600 KB compressed). `scripts/geodata/basemap.py` builds it; we run it, never a build or a server. There is no download, no setting and no tile server, so nobody outside learns which area a person looks at. See SA-14.

### D11. Albums

- Fields: `title` (1–200 chars), `description` (≤ 2 000), `cover_asset_id` (default: newest item), `sort` (`taken_desc` default, `taken_asc`, `added_desc`), `link_allow_download` (default false), `link_show_location` (default false), `revision`, owner.
- **Owner-only phase.** Until sharing lands, an album is private to its owner and gives no one new access: membership lives in the `album_items` table only (no `in_album` tuples are written, so the tuple, and the `view` it would add to `photos/asset`, are not used yet), and the album's only tuple is `photos/album#owner@core/account`. Every read intersects the items with the caller's live `library` set (`photos/asset#library`), which covers counts, covers and revocation: a file the owner loses access to leaves the album at once. Album reads, `get` and the list, need a non-guest household role, album `view` and the owner row; the list takes its ids from `list_objects(view, photos/album)` and keeps the owned rows, and `filter=shared` is empty and `all` equals `owned`. The caller's own hidden assets (`asset_account_state.hidden` for their account, design D8; another account's flag has no effect) are left out of counts, covers, adds and item listings: they are not counted or listed, an explicit cover that is hidden gives way to the next visible held item, and adding one answers `not-found` whether or not the album already holds it, decided before presence like a trashed or revoked photo; album item listings with `include_hidden=true` and step-up stay open (13.2b). A Live Photo counts once, by the timeline's rule: a clip whose still is live, in the caller's `library` and whose pair holds is not an asset of its own in an album, so it is not counted, not a cover (explicit or fallback) and not listed, adding it answers `not-found` before presence, and a hidden still withholds its clip too; a clip whose pair does not hold, or whose still is trashed or not in the caller's library, is an ordinary asset. `get` makes the extra check on the still inside its 64-check probe and never chooses a clip from a partial check. An explicit `cover_asset_id` counts only while it is a held, live item of the album; otherwise the cover is the newest held item. `get` finds the cover with live per-item `library` checks, the explicit cover first and then up to 64 items, newest first, and lists the library only past that; after 64 unheld items, if the caller's library exceeds `max_library_set`, `get` returns `cover: null` even when a later item is accessible, which is an exception to this newest-item default, and it never fails on library size. The list intersects counts and covers with the whole library, so it answers 503 `library-too-large` over `max_library_set`, the limit the timeline has. Adding (13.2) answers an asset the caller cannot see with `not-found`, and one the caller can view but does not hold in their library with `forbidden`. Each id of an add is classified by what the caller may learn about it, in this order, so a reason never says more than the caller may know: not a live photo of the household (missing, in the trash, another household's) or not viewable by the caller is `not-found`; viewable but not in the caller's `library` is `forbidden`; only a held photo can be `already-present`, else it is added. A photo the album already holds but the caller has lost, or that was trashed, therefore reports its visibility reason and never that the album holds it. An add takes the album row `FOR UPDATE` right after the gate, counts every row of the album (hidden items included) against the 50 000 limit, and inserts with `ON CONFLICT DO NOTHING`, so concurrent adds to one album run one after another and cannot pass the limit; only an add that inserts something bumps the revision and records its one `Add` activity (object and target are the album, whose `view` gates the feed entry), event and change. The reason for the table is that the core has no share or membership events yet to drive the curation recheck that tuples would need; sharing brings back the `in_album` tuples and that recheck. Delivery: 13.1a is the schema, 13.1b the service core (create, get), 13.1c create and get over REST and MCP with the feed and change-log denials proved beside it, and 13.1d listing the caller's own albums (A2) and 13.1e the open work (patch, delete, sharing).
- Limits: ≤ 50 000 items per album (409 `urn:stube:problem:photos:album-limit`), ≤ 500 ids per add/remove request.
- `POST /albums/{id}/assets` `{assets: [...]}` → `{added: [...], skipped: [{id, reason}]}`, 1 to 500 ids, repeats in a request counted once. Owner-only phase: the caller is the album's owner (the gate of `get`, else `404`) and `reason` is `not-found` (missing, in the trash, invisible to the caller or another household's), `forbidden` (viewable but not in the caller's `library`) or `already-present`, with visibility decided before presence. **No `in_album` tuples are written in this phase**; sharing brings them back with the curation recheck. Only an add that inserted at least one row bumps the album `revision`, records the one `Add` activity (core aggregates bursts) with target the album, publishes `dev.stube.photos.album.updated` with `data.change = "assets-added"`, and records the change-log entry, all in the transaction that stores the idempotent replay. The album row is locked for the add, so the 50 000 limit holds under concurrency.
- `GET /albums?filter=owned|shared|all` lists albums with `view` (`list_objects(view, photos/album)`), each with `{id, title, count, cover, role: owner|editor|viewer, shared: bool, updated_at}`; `count` counts only items the caller can view.
- `GET /albums/{id}/assets?cursor&limit` lists the photos of the caller's own album (scope read, no idempotency; 200 `{items, next_cursor}` with the timeline item shape, 400 `validation`, 403, 404 and 503 `library-too-large`). Owner-only phase: the gate is `get`'s (else `404`; a link principal gets `403`), and the items are those the caller holds, not in the trash, not hidden by the caller (D8) and not a clip withheld by its still, in the album's `sort` (the greater id first on a tie in the descending orders), with sealed keyset cursors bound to the caller, the album and its sort (a cursor from another caller, album or sort is `400`). `limit` is 1 to 200, default 50, and a smaller or larger value is clamped. `include_hidden` is not a parameter of this route: it is ignored, so no query reaches a hidden photo here; the step-up listing is 13.2b.
- Deleting an album (owner only) deletes rows and tuples (`remove_object` revokes its links) but never assets or files.
- Concurrency: `PATCH` takes `If-Match` with the album revision (412 `precondition-failed` on mismatch) and requires it (428 `photos:precondition-required` without it), both after the caller is authorized. Owner-only phase: `PATCH {title?, description?, sort?}` is the owner's alone (the gate of an add, the row locked `FOR UPDATE`); a value change records one revision, `updated_at`, an `Update` activity, `dev.stube.photos.album.updated` with `{revision, change: "details-updated"}` (never the title) and the change; a request that changes nothing records nothing and answers `200`. A new `sort` ends the cursors of the album's photos, whose fingerprint holds it. `GET`, the create `201` and the `PATCH` `200` carry the strong `ETag` `"<revision>"`.

### D12. People surfaces (data owned by photo-intelligence)

Persons, faces, face embeddings, clustering, the `photos/person` type and resolver, person events (`dev.stube.photos.person.created|updated|merged|deleted`), the `/api/photos/v1/persons…` and `/faces…` endpoints, their MCP tools, the person search source and the opt-out `DELETE /faces` are photo-intelligence's (reconciliation F2). Photos keeps:

- **The people UI** (D21) on photo-intelligence's `/api/photos/v1/persons` API, and the client route `/photos/person/{id}`. Guests do not see persons (`view = household:edit`), so the UI hides People for guests.
- **The `person=` filter** on the timeline (`GET /timeline/buckets` and `/timeline/buckets/{key}`), and later on `GET /assets` and `GET /search`: Photos asks the hook for the person's asset ids (`person_assets`, D13), which applies photo-intelligence's visibility rules for the caller. The timeline of a person lists all of them, also photos that the caller sees only in an album shared with them, and those in the caller's archive, because it answers "where is this person" and not "what is in my library". It replaces `view`; both together are a 400. An invisible or unknown person yields 404 `not-found`.
- **The MWG export** of named faces in sidecars and the export archive (D5, Data portability), from the hook's `named_regions`.
- **The household settings** `face_recognition` (default `false`) and `semantic_search` (default `true`) in Photos' `SettingsSchema`; the hook reads them through `PhotosStore::settings`.

### D13. Intelligence hook (implemented by photo-intelligence)

photo-intelligence compiles into the `stube-photos` crate (module id stays `photos`); whether a worker is configured decides whether it reads photos (photo-intelligence D1). The hook is the only coupling between the two changes: photo-intelligence implements `preview_ready()` instead of reading event data (reconciliation F2).

```rust
/// Implemented by photo-intelligence; registered with Photos::with_intelligence(|store| ...).
pub trait PhotoIntelligence: Debug + Send + Sync {
    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError>; // its routes, jobs, events, person type, resolver
    /// In `photos.derive`'s final transaction, after the preview is stored. Mark work as due here.
    fn preview_ready<'a>(&'a self, tx: &'a mut HouseholdTx, asset: AssetRef, wants: Wants) -> BoxFuture<'a, Result<(), Problem>>;
    /// In the transaction that deletes an asset.
    fn asset_deleted<'a>(&'a self, tx: &'a mut HouseholdTx, asset: Uuid) -> BoxFuture<'a, Result<(), Problem>>;
}
pub struct AssetRef { pub id: Uuid, pub revision: i64, pub kind: AssetKind }
pub struct Wants { pub embedding: bool /* semantic_search */, pub faces: bool /* face_recognition */ }

/// Given to photo-intelligence; the only way it touches Photos data.
pub struct PhotosStore { /* ctx */ }
impl PhotosStore {
    pub async fn preview(&self, scope: &TxScope, asset: Uuid) -> Result<Bytes, Problem>; // JPEG preview (D6); checks no person's access
    pub async fn settings(&self, scope: &TxScope) -> Result<Wants, Problem>;
}
```

The other members join the trait and the store with the task that first uses them (SA-11):

| member | added by |
| --- | --- |
| `imported_regions`, `named_regions`, `PhotosStore::sidecars_changed` | photo-intelligence 13.3 and 13.4 |
| `PhotosStore::seen` (visible-face rule) | photo-intelligence 15.2 |
| `person_assets` (visible to the caller, `not-found` otherwise) | photos 15.1a |
| `call_tool`, for the tools it contributes | photo-intelligence 20.2 |
| `status` (the `intelligence` section of `GET /status`) | photo-intelligence 20.1a |

- The tables of photo-intelligence are ordinary migrations of `m_photos` with the next free numbers. They exist without an implementation and stay empty.
- An error from the hook undoes the change it was told about: the derive job is tried again, and a deletion is delivered again.
- Without an implementation (`intelligence` feature off), `GET /status` reports `intelligence: null`, the people UI is hidden, `person=` answers 404 `not-found`, and semantic mode returns core search's `semantic-unavailable`.
- Photos' `SearchSource` for `photos/asset` declares the space of each model that photos can be read with, so search-and-activity creates its index. The document builder reads the vectors from photo-intelligence's tables (photo-intelligence D10).
- WIT: the hook is crate-internal and never crosses the module boundary, so it is not part of the module contract; a WASM Photos would keep it as a Rust trait inside the component.

### D14. Search

- `SearchSource { type_name: "photos/asset", permission: "view", spaces: [one for each readable model], documents }` and `SearchSource { "photos/album", "view" }`. Asset documents carry no person names or ids, so guests and link visitors cannot find or identify people through asset search; people are found only through photo-intelligence's `photos/person` search source, and `person=` filters go through `person_assets`, which enforces person visibility.
- Asset document: `title` = description first line, else file name; `body` = description, file name, place city/region/country names, camera make/model, lens, month and year words in English (`"July 2026"`), `video` for videos; `language` unset; facets `kind`, `year`, `country`, `camera` (make + model); `created_at` = `taken_at`; `updated_at` = asset `updated_at`; `revision` = asset revision; embedding from `document_extras` when present and `semantic_search` on. Hidden assets stay indexed (others may see them); the Photos search facade filters the caller's hidden assets.
- Album document: title, description; facet `kind=album`.
- **Facade** `GET /search?q=&mode=auto|lexical|semantic&kind&from&to&person&country&cursor&limit`: calls `ctx.search().query(principal, SearchQuery { types: ["photos/asset"], … })` (mode `auto` = core hybrid), drops the caller's hidden assets and Live Photo partners, and returns timeline items (D9 shape) plus the core cursor. Ordering is core's ranking. The core endpoint `GET /api/v1/search` still returns Photos results for unified search.

### D15. REST surface

All routes are `RouteSpec`s at major 1 under `/api/photos/v1`; reads `ScopeLevel::Read` (`photos:read`), writes `Write` (`photos:write`); writes use `IdempotencyMode::Replay`; streaming routes have `streaming: true`, `idempotency: None` (GET).

| route                                   | permission (checked before data)                                        | notes                                                                   |
| --------------------------------------- | ----------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `GET /assets`                           | `library` set (D9), album `view` / hook `person_assets` for those filters       | cursor                                                                  |
| `GET /assets/{id}`                      | asset `view`; hidden rule (D8)                                          | full metadata, albums the caller can see; `source.file`, `file_path` and folder only with `library` (D7), `source.file` |
| `PATCH /assets/{id}`                    | asset `edit`; `If-Match` revision                                       | `description`, `taken_local` + `tz_offset_min`, `location` (or `null` to clear override) |
| `POST /assets/state`                    | asset `view` per id; live, not a withheld clip, not hidden for the caller; members only | `{assets ≤ 500 global ids, favourite?, archived?}` (`hidden?` with 11.2c); `{results: [{id, status: updated\|not-found}]}` |
| `POST /assets/lookup`                   | `library` per match; not hidden for the caller                          | `{blake3: [≤ 1000 hex, any case]}` → `{found: {lowercase hash: global asset id}, own: {…}}`; oldest visible wins; invisible = absent; `own` holds the caller's copies in their home space (`photos-library-import` D6); links 403 |
| `GET /assets/by-file/{file_id}`         | asset `view`                                                            | maps a Files file global id to its asset (open-with)                    |
| `POST /assets/{id}/reprocess`           | asset `edit`                                                            | 202 `{job}`                                                             |
| `GET /assets/{id}/thumbnail/{variant}`  | asset `view`                                                            | `thumb`, `preview`; D6 caching; 404 `derivative-unavailable`            |
| `GET /assets/{id}/original`             | asset `view`; album links need `link_allow_download`                    | `Content::read_for(via = asset)`; Range; 503 `source-unavailable`       |
| `GET /assets/{id}/motion`               | photo `view`, then motion video asset `view` via `read_for`; refusals 404; 401 step-up for hidden | `read_for(via = motion video asset)`; Range; 503 `source-unavailable` |
| `GET /timeline/buckets`, `/{key}`       | `library` set                                                           | ETag/304                                                                |
| `GET /map/clusters`                     | `library` set                                                           | links: refused (403 `forbidden`)                                        |
| `GET /map/basemap`                      | any household principal with `photos:read`                              | static; ETag/304                                                        |
| `GET /albums`, `POST /albums`           | list: `view`; create: household `edit` (members)                        | creator becomes `owner`                                                 |
| `GET/PATCH/DELETE /albums/{id}`         | `view` / `edit` (+ `If-Match`) / `delete`                               |                                                                         |
| `GET /albums/{id}/assets`               | album `view`                                                            | cursor; album sort                                                      |
| `POST /albums/{id}/assets[/remove]`     | album `edit` + asset `curate` (add); owner-only phase: the album owner (`view` and the owner row) and asset `library` (no `curate`, no tuple written) | per-id results                                                          |
| `GET /search`                           | core search authorization                                               |                                                                         |
| `GET /status`                           | `photos:read`                                                           | settings in effect, geocoding, formats, pending/failed counts of the caller's library, and `intelligence` (filled by the hook, `null` without it) |

Denied reads of an object answer 404 `not-found` when the visibility permission (`view`) is false and 403 `forbidden` when the object is visible but the required permission is not (authorization D10, `Authz::access`). Unknown ids are 404 (`IdPath`).

### D16. MCP

`ToolSpec`s mirror the REST routes one-to-one, call the same service functions, and each has a `ParityCase` (mcp-host D10): `photos_list_assets`, `photos_get_asset`, `photos_update_asset`, `photos_set_state`, `photos_lookup`, `photos_reprocess`, `photos_timeline` (bucket list), `photos_timeline_bucket`, `photos_map_clusters`, `photos_list_albums`, `photos_get_album`, `photos_create_album`, `photos_update_album`, `photos_delete_album` (destructive, `Exposure::DeletesData`), `photos_list_album_assets`, `photos_add_to_album`, `photos_remove_from_album` (destructive, `Internal`), `photos_search`, `photos_status`. Person and face tools are photo-intelligence's.

- Read-only tools set `read_only: true`. Outputs are `UserControlled` (titles, descriptions, names, place names, paths).
- `ResourceSpec { type_name: "photos/asset", mime_type: "image/jpeg", listable: false }` returns the `preview` bytes (so a multimodal agent can look at a photo); `photos/album` returns the album JSON. Both check `view`.
- `ParityExemption`s: thumbnail, original, motion and basemap are binary streams (the asset resource covers looking at a photo); `by-file` is a UI helper. An exemption names an MCP tool, so the thumbnail, original, motion and basemap entries apply once Photos contributes tools (task 18.2); until then a binary REST route needs none.

### D17. Events and activity

Emitted (all through the outbox in the changing transaction, `EventType` declared, `client_visible: true`, `read_permission: "view"`):

| type                                      | subject             | data                                                                                   |
| ----------------------------------------- | ------------------- | -------------------------------------------------------------------------------------- |
| `dev.stube.photos.asset.created`          | asset               | `{file, kind, taken_local, revision}`                                                   |
| `dev.stube.photos.asset.updated`          | asset               | `{revision, change: "metadata" \| "derivatives" \| "moved" \| "trashed" \| "restored"}` |
| `dev.stube.photos.asset.deleted`          | asset               | `{file}`                                                                               |
| `dev.stube.photos.album.created|updated|deleted` | album         | `{revision, change?, assets? (≤ 500 ids)}`                                              |

Per-account state changes (favourite, archive, hide) emit no CloudEvent: an event visible to every viewer of the asset would tell them someone else favourited or hid it. The account's other devices see the change through the bucket etags (D9), which include the account state version.

`SnapshotSource` for `dev.stube.photos.asset` (pages assets ordered by id; records carry the `created` data) so future modules (memories, a sharing bridge) can backfill.

Person events are photo-intelligence's.

Consumed: `dev.stube.files.file.*` (incl. `.snapshot`), `dev.stube.files.folder.*` (D3); `dev.stube.core.membership.removed` (D20).


Activities (`ctx.activity().record`, AS2): `Create`/`Update`/`Delete` of albums; `Add`/`Remove` of assets with `target`/`origin` = album. Asset ingestion records nothing (Files already records the file's `Create`; thousands of backup activities would be noise).

### D18. Schema (`m_photos`, migration `0001_photos.sql`, forward-only, schema-only)

```sql
CREATE TABLE assets (
  household_id uuid NOT NULL, id uuid NOT NULL,
  file_id uuid NOT NULL, content_version bigint NOT NULL, file_etag text,
  origin text NOT NULL CHECK (origin IN ('managed','external')),
  kind text NOT NULL CHECK (kind IN ('photo','video')),
  media_type text NOT NULL, size bigint NOT NULL CHECK (size >= 0),
  file_name text NOT NULL, folder_path text NOT NULL,
  space_id uuid,                                 -- added by migration 4; NULL = unknown legacy scope
  content_blake3 bytea CHECK (octet_length(content_blake3) = 32),
  state text NOT NULL CHECK (state IN ('pending','ready','failed')), error_code text,
  trashed_at timestamptz,
  width integer, height integer, orientation smallint, duration_ms integer, video_codec text,
  taken_local timestamp NOT NULL, taken_at timestamptz NOT NULL, tz_offset_min smallint, tz_known boolean NOT NULL DEFAULT false,
  taken_source text NOT NULL,
  latitude double precision CHECK (latitude BETWEEN -90 AND 90), longitude double precision CHECK (longitude BETWEEN -180 AND 180),
  altitude real, place_city text, place_region text, place_country text,
  camera_make text, camera_model text, lens text, f_number real, exposure_s real, iso integer, focal_mm real,
  description text, rating smallint CHECK (rating BETWEEN 0 AND 5), motion_of uuid, thumbhash bytea,
  content_identifier text CHECK (char_length(content_identifier) BETWEEN 1 AND 64), -- added by migration 5; Live Photo pairing key, never exposed
  identifier_version bigint, -- added by migration 7; content_version at which the identifier was last read, NULL = never read
  revision bigint NOT NULL DEFAULT 1,
  created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id), UNIQUE (household_id, file_id));
CREATE INDEX assets_timeline ON assets (household_id, taken_local DESC, id DESC) WHERE trashed_at IS NULL AND motion_of IS NULL;
CREATE INDEX assets_blake3 ON assets (household_id, content_blake3);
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
CREATE TABLE sidecar_files (household_id uuid NOT NULL, file_id uuid NOT NULL, content_version bigint NOT NULL,
  folder_path text NOT NULL, stem text NOT NULL, full_name text NOT NULL, asset_id uuid,
  pairing_revision smallint NOT NULL DEFAULT 0, -- 0: paired by an older rule, 1: paired by the ownership order
  space_id uuid,                                 -- added by migration 4; NULL = unknown legacy scope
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
-- every table above: SELECT core.enable_tenant_isolation('<table>');
```

Each table gets `core.enable_tenant_isolation`; there are no instance-scope policies (Photos runs no instance work). The SQL above is the union of this change's migrations, split per task group: 0001 assets, overrides, account state, derivatives, sidecars; 0002 timeline cache revisions; 0003 `sidecar_files.pairing_revision`; 0004 `space_id` on assets and sidecar_files (see D3 pairing recovery, Spec amendments). 0005 `content_identifier` on assets (task 6.2). 0006 the partial `assets_motion_of` index for the motion partner lookup, replaced in 0008 by a unique index plus a household-scoped foreign key that clears `motion_of` when the still is deleted; 0007 `identifier_version` on assets (task 6.2): assets extracted before 0005 cannot tell "no identifier" from "never read". Photo-intelligence's `ml_*` tables (persons, faces, embeddings) are further migrations of `m_photos` with the next free numbers (SA-11).

Blob references per asset: derivatives (D6) and the Stube sidecar (D5), owner = asset global id.

### D19. Object resolution, client surface, settings

- `ObjectResolver`s: `photos/asset` → title = description first line or file name, subtitle = `taken_local` date and place (place omitted for link principals); the caller's hidden assets are omitted (D8), icon `photo`/`video`, mime = media type, deep link `/photos/asset/{id}` (module-qualified route, F6); `photos/album` → title, subtitle "N items", icon `album`. The `photos/person` resolver is photo-intelligence's.
- `ClientSurface`: nav `{name: "Photos", icon: "photos"}`; routes `/photos`, `/photos/asset/{id}`, `/photos/albums`, `/photos/album/{id}`, `/photos/people`, `/photos/person/{id}`, `/photos/map`, `/photos/favourites`, `/photos/archive`, `/photos/hidden`, `/photos/search`, `/photos/file/{id}`; `open_with` `image/*` and `video/*` → `/photos/file/{id}`; `share_targets` `image/*`, `video/*` → `/photos/add-to-album`.
- `SettingsSchema`: household `{face_recognition: boolean = false, semantic_search: boolean = true}`; unknown keys are refused; account `{default_view: "timeline" | "albums" = "timeline"}` with the screen that uses it, none until then.
- Config `[modules.photos]`: `header_bytes` (4 MiB), `max_library_set` (200 000), `hidden_reauth` ("10m"), `[derivatives] extra_formats` ([]), `decode_timeout` ("120s"), `decode_memory` ("1GiB"), `allow_weak_sandbox` (false), `max_pixels` (200 000 000), `live_photos_pairing` (true, SA-10; `false` lets every pair go, SA-7), `vips_path`/`ffmpeg_path`/`ffprobe_path` (PATH lookup), `[map] tile_url`, `attribution`. Validated in `validate_config` (tools executable, sizes in range); a missing tool fails startup naming the key. Until the decode jobs land (group 7), `validate_config` refuses only a tool path that is set and unusable, and a tool that is neither set nor on `PATH` warns from `start`; group 7 turns that warning into the startup failure.

### D20. Lifecycle: membership, module purge, household deletion

- `dev.stube.core.membership.removed` → `photos.member-removed`: deletes the account's `asset_account_state`; albums owned by the account get a new `owner` tuple for the household owner (the earliest `owner` from `list_subjects(core/household, own)`), and `owner_account_id` updated, so shared family albums survive. Assets follow their files (Files decides what happens to the member's files; Photos reacts to its events).
- Module data purge: core-foundation's default purge (reverse FK order over `m_photos`) is enough; blob-storage releases Photos' blob references, authorization and search purge their rows. No `PurgeHook`.
- Household deletion: Photos has no instance-scope work; the core purge of module rows for a deleted household is carried by files group 17 ("Export and purge", reconciliation finding 34).

### D21. Web UI (on the client-architecture contract)

The bundle exports `mount(el, ctx) -> { unmount() }` and uses only client-architecture's `ModuleContext` (web contract 1.0.0, reconciliation F22): `ctx.api` (session cookie, CSRF handled by the shell), `ctx.route`, `ctx.navigate` and `ctx.onRouteChange` (module-relative paths, F6), `ctx.theme` (token roles only), `ctx.window.id`, `ctx.window.setTitle`, `ctx.window.setBadge`, `ctx.objects.open(id)` and `ctx.objects.resolve(ids)`, `ctx.events.subscribe`, `ctx.dnd.draggable` / `ctx.dnd.dropTarget` (payload `application/x-stube-object`), `ctx.intent` (open/share intents), `ctx.toast`, `ctx.session` (role, to hide People for guests) and `ctx.signal`.

Delivery is staged: the Svelte package, build and module-contract tests may land before the timeline, but Photos SHALL NOT contribute a `WebBundle` or expose a launcher until the timeline is ready. The later task 21.1b embeds and registers that complete UI; this scaffold does not show a placeholder window in the shell.

- **Timeline:** virtualised justified rows (target row height from tokens, 180–240 px); month section headers; layout per bucket estimated from `count` × average aspect until loaded; buckets fetched within ±1 viewport, at most 3 in flight, cached with ETag; ThumbHash placeholders then `thumb`; the **month scrubber** on the right lists years and months from the bucket list, shows the hovered month label, jumps on click or drag (debounced 100 ms, loads only the target bucket and neighbours), keyboard `PageUp/PageDown`, `Home/End`. Selection: click toggles in selection mode, `Shift`-click range, `Ctrl/Cmd+A` within a month; bulk actions favourite, archive, hide, add to album, share link (single asset), download, delete (calls Files' delete for the source files; tiles disappear on `asset.deleted`/`asset.updated(trashed)` events).
- **Drag and drop (reconciliation F35):** tiles are `ctx.dnd.draggable` with two items per asset, the `photos/asset` id and its `source.file` id, so dropping on Files works. Album pages and the album grid are `ctx.dnd.dropTarget` with `accept: ["photos/asset", "files/file"]`; a dropped `files/file` is mapped with `GET /assets/by-file/{id}` (non-media or invisible files are skipped with a toast).
- **Viewer:** full-window overlay in the module window; `preview` first, original when zoomed past 100 % and the format is browser-displayable; video plays the original with Range (poster first); `←/→`, `Esc`, swipe on touch; info panel (date with time zone, camera, place with a mini map, people chips from photo-intelligence's asset faces, albums, file path with "Show in Files" via `ctx.objects.open(file)`); edit description, date and place for `edit` holders.
- **Albums:** grid of albums with cover, create, rename, sort, delete; album page with add (picker or drop), remove, share dialog driving authorization's share and share-link endpoints (role, audience, expiry, password) plus Photos' link options.
- **Map:** the routes `/photos/map` and `/photos/map/area/{bbox}`. Photos draws the shipped basemap on a canvas of its own with the colours of the theme, without a map library: no worker, no `blob:` URL and no stylesheet, so the shell CSP needs no exception. Clusters from `/map/clusters` when the map comes to rest are buttons over the canvas with their newest photo, their count and their place as the name. Choosing one zooms to its `area`, or opens its photos as a timeline when it cannot be split further. Zooming ends where the 1:50m map stops being right. See SA-14.
- **People:** on photo-intelligence's `/api/photos/v1/persons` API (reconciliation F2): grid of named then unnamed persons with face thumbnails, rename inline, hide, merge by multi-select or by dragging one person onto another (confirm dialog), "Not this person" on a face; the person page `/photos/person/{id}` is the timeline filtered with `person=`. Hidden for guests (`ctx.session.role`) and when `GET /status` reports `intelligence: null`; with `face_recognition` off it explains that an admin can turn it on.
- **Public shared album or photo:** rendered by the same bundle in client-architecture's public share page for link principals: album grid and viewer, or the single photo; no navigation, no people, location per album option (never for single photos), download button only when allowed.
- **Phone width:** the shell collapses to one full-screen app; the module switches to 3–4 columns, bottom tab bar (Timeline, Albums, People, Map, Search), and the scrubber becomes a draggable thumb.
- **Errors:** problem `title`/`detail` keyed by `type` (`derivative-unavailable` shows a neutral tile, `source-unavailable` shows "Storage offline", `step-up-required` triggers the shell's re-authentication).
- Accessibility: every tile has an accessible name (date, kind, place), grid arrow-key navigation, focus return after closing the viewer.

### D22. Mobile Photos app API

The app (mobile-apps) backs up through Files' resumable upload into `Photos/<device name>/` (mobile-apps may add `<yyyy>/<mm>/` below it), which Photos indexes like any file. From Photos it needs, and this change provides:

- `POST /assets/lookup` with BLAKE3 hashes of local originals (reconciliation F13; the app already hashes with BLAKE3 for upload, and the hash marks camera-roll items already backed up from any device). Photos fills `content_blake3` from Files' event data for managed files and computes it during `photos.derive`'s full read for external ones.
- `GET /timeline/buckets` and `/{key}` with ETags for an offline-capable cached timeline (mobile adopts bucket-ETag sync, F19).
- Derivative URLs with `v=` for immutable on-device caching; `GET /assets/{id}/original` for full downloads and video playback with Range.
- Single-asset share links (D7) and album share links through authorization's share-link endpoint.
- Albums, map, search and state endpoints as in D15; persons through photo-intelligence's API; SSE `photos.*` events through `stube_core`.
- `GET /status` for processing state ("12 photos still processing") and the `intelligence` section.

## Problem types

| type                                               | status | when                                                                                  |
| -------------------------------------------------- | ------ | ------------------------------------------------------------------------------------- |
| `urn:stube:problem:photos:derivative-unavailable`  | 404    | derivative not generated yet or failed; extension `state: "pending" \| "failed"`       |
| `urn:stube:problem:photos:source-unavailable`      | 503    | original cannot be read now (external mount offline); `Retry-After: 30`               |
| `urn:stube:problem:photos:album-limit`             | 409    | adding would exceed 50 000 items                                                      |
| `urn:stube:problem:photos:library-too-large`       | 503    | the caller's visible library exceeds `max_library_set`                                |

Core types used: `validation` 400 (bad bucket key, bbox, cursor, field values), `unauthenticated` 401, `step-up-required` 401 (hidden view), `forbidden` 403, `household-required` 403, `not-found` 404, `precondition-failed` 412, `idempotency-key-reused` 422, `conflict` 409 (in-flight idempotent retry), `insufficient-storage` 507 (derivative `put` over household quota: the job retries later, never surfaces to a request). Core search problems pass through the facade (`urn:stube:problem:search:semantic-unavailable`, `…:invalid-cursor`). Face and person problems (`faces-disabled` and others) are photo-intelligence's.

## Data portability

- **On disk (blob store):** derivatives under hint `photos/derived/<asset>/<variant>.<ext>` and Stube XMP sidecars under `<original path>.xmp` (D5), listed in blob-storage's `manifest.jsonl`; the recovery recipe therefore puts each sidecar next to its original.
- **Export** (`Exporter`, formats `{name: "xmp", standard: "XMP (ISO 16684-1)", ext: "xmp"}` and `{name: "photos-json", standard: "JSON Lines (Stube photos library v1)", ext: "jsonl"}`), under `photos/`:
  - `library.jsonl`: household export: one line per asset `{asset, file_path, origin, taken_local, tz_offset_min, location, place, description, rating, people: [names], favourite_by, archived_by, hidden_by, albums}`; account export: the assets in the account's library and in albums it owns, with only that account's own state.
  - `albums/<safe title> (<short id>)/album.json` (`{id, title, description, created_at, owner, items: [{asset, path: "../../../files/<file_path>" | null, file_path, included: bool}]}`) and one `<file name>.xmp` per item, with `dc:subject` including the album title and MWG regions for named faces (from the hook). Every path component the exporter writes is passed through blob-storage's hint-segment rules (split on `/` and `\`, drop empty, `.` and `..` segments, replace NUL, control characters and `\`, strip absolute and drive prefixes, 255-byte segments): the sidecar name is one segment `<safe file name>.xmp` (collisions get ` (2)`, ` (3)`), the album folder is one segment, and `path` is `../../../files/` plus the sanitised `file_path`, so no entry or link leaves `photos/albums/<album>/` or `files/`. Originals are not duplicated: `path` points into the `files/` folder that Files' exporter writes in the same archive; items whose original is not in the archive (external mounts, files outside an account export) have `included: false`.
  - Persons, faces and embeddings are exported (or not) by photo-intelligence; derivatives are derived data and never exported.

## Cross-change needs

Reconciled with `docs/mvp-reconciliation.md` (Part A binding).

| # | what                                                                                                                                                                                         | from                         |
| - | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- |
| N1 | `Content::read` (job scope, `content_reads: ["files/file"]`) and `Content::read_for(scope, object, via)` checking `view` on the Photos `via` object and its `source` relation; `ContentRead.meta.etag`; `files:mount-unavailable` (F10, F13, F21). | `files` groups 1–2 and the `read_for` addition |
| N2 | File event data as in files' design (incl. `origin`, `blake3`, `content_version`) and folder data `{path, old_path, old_parent}` (F8, F9); `SnapshotSource` for `dev.stube.files.file`. | `files` group 12 |
| N3 | `files/file` with permissions `view`, `edit`, `share` (arrow targets of `photos/asset#source`).                                                                                            | `files` group 6 |
| N4 | `Authz::write` / `remove_object` and `Blobs::reference(Grant::Receipt)` in job and event scopes for the calling module's own types (F3).                                                     | `files` core-amendment group "Core: writes from job and event scopes" |
| N5 | `ModuleContext` (members listed in D21), drag and drop, bundle embedding, public share page for album and single-asset links.                                                              | `client-architecture` groups 4, 7, 17, 24 and "Public share page" |
| N6 | `scratch` contract and provider.                                                                                                                                                             | `music` groups 1–2 (F16) |
| N7 | Runtime packages (`vips` with libheif + libde265, libavif, libwebp, libjpeg-turbo, optional libraw; `ffmpeg`/`ffprobe`) through `deploy/image/runtime-packages.txt` lines Photos adds (task 7.4). | `distribution` groups 11–12 (F16, reconciliation-2 V4) |
| N8 | Implementation of `PhotoIntelligence` (D13), persons, faces, embeddings, their API, tools, events, resolver, search source and `DELETE /faces` (F2).                                         | `photo-intelligence` |
| N10 | Photos app: BLAKE3 per uploaded original, bucket-ETag sync, single-asset links (F13, F19).                                                                                                 | `mobile-apps` |

## Amendments to core-foundation's Photos walkthrough

1. Capabilities are `db, blobs, search, activity, jobs, events, mcp, authz, scratch` plus `content_reads: ["files/file"]`.
2. Originals are read through the object-content service (`read` in jobs, `read_for` with the asset as `via` in requests), not by referencing the file's blob with `Grant::Via` (D2). Photos references only its own derived blobs, with `Grant::Receipt`.
3. The subscriber also covers video MIME types, XMP sidecar files and folder events.
4. Photos' `AuthzTypeDef`s are `photos/asset` and `photos/album`; `photos/person` is photo-intelligence's.
5. Embedding and face work belongs to photo-intelligence through the D13 hook, in the same crate and module id.
6. Settings: household `face_recognition` (as in the walkthrough) plus `semantic_search`; account `default_view` with the screen that uses it.

No `Module` trait or `ModuleCtx` change is made by this change; the SDK additions it uses (content service, job/event-scope writes, `scratch`) are owned by files, music and notifications-and-outbound.

## Risks / Trade-offs

- **Large libraries and `list_objects`.** Timeline queries intersect with an authz-computed id set; shared authz cache entries stop at 100 000 ids, while one household transaction may retain at most 4 MiB of candidate IDs across its paginated listing. Each page still re-verifies every returned candidate. Above `max_library_set` Photos refuses. → Typical family libraries are below; the limit is configurable and documented; a later change can add a denormalised per-account visibility table fed by authz type revisions.
- **Decoding untrusted media** (libheif, ffmpeg CVEs). → Child processes with a scrubbed environment, Landlock file confinement, seccomp, no network, rlimits, timeouts and pixel caps (fails closed without Landlock), metadata parsed by pure-Rust header readers; the image is rebuilt by distribution on security releases.
- **HEVC patents and LGPL libraries** in the image. → Decoding only (no encoding), dynamic linking, documented in distribution; admins can disable HEIC by removing libheif (assets then fail with `unsupported-format`).
- **Per-viewer bucket etags require an authorization listing** per request. → The bounded authz candidate memo reuses reverse-walk results within the household transaction while checking every page; the bucket result cache is keyed before aggregation by visible-set hash, view, kind, ACL epoch, Photos revision and caller state revision, and expires after 30 s.
- **Live Photo heuristics** may pair unrelated clips. → Strict rules (same folder and stem, ≤ 5 s, ≤ 2 s apart, or identical Apple content identifier); a wrong pair is undone by moving either file.
- **Tile URL privacy.** → Off by default; admin docs warn; link principals never get it.
- **Hidden is not access control.** → UI copy and docs say so explicitly; it only filters the hider's views and needs recent authentication.
- **Single-asset links leak the original's embedded metadata.** Derivatives are stripped, but an original download carries its EXIF GPS. → The share dialog warns when the photo has a location; JSON responses to links never carry location.
- **Depends on Files' content service and core amendment.** → Groups 1–4 (scaffold, schema, authz, parsers) land without them; later groups cite them.

## Migration Plan

- New module: the binary gains Cargo feature `photos` (default on). First start creates `m_photos` and applies every migration of `m_photos`, photo-intelligence's included; enabling the module for a household triggers the Files snapshot backfill (jobs-and-events D12), so existing files are indexed without user action.
- Forward-only, schema-only migrations (core-foundation D6). Rollback: stop the server, restore the pre-upgrade database backup, start the previous binary; for the first release, disabling the module and `DELETE /api/v1/household/modules/photos/data` per household removes all Photos data and blob references, and `DROP SCHEMA m_photos CASCADE` after removing the feature removes the schema.
- Derived data is rebuildable: `POST /assets/{id}/reprocess`, or purge and re-enable, regenerates everything from Files.

## Open Questions

1. The status route: reconciliation F2 writes `GET /api/v1/photos/status`; module routes live under `/api/<module>/v1/` (api-gateway D2), so this change uses `GET /api/photos/v1/status` as the one status endpoint.
2. Whether the `scratch` groups move from music to a core change; Photos' `Requires:` lines follow wherever they land.

## Spec amendments

### SA-1: Space-scoped XMP sidecar pairing (D3)

Sidecar ownership and pairing are now scoped to `household_id + Files space_id + folder_path`. A sidecar with `space_id = NULL` (unknown legacy scope, pre-migration-4 row) never pairs and its XMP is never loaded, so metadata from one private home can never leak to an asset in a different private home that happens to share the same relative folder path. The fail-closed rule applies to both the `ASSIGN_OWNERS` pairing query and the `load_sidecar` extraction read.

Pairing recovery (`photos.sidecar.pairing.recovery.v1`) uses a two-phase approach: Phase 1 sets `space_id` on the sidecar from the event data; Phase 2 checks for a scoped candidate asset before settling (`pairing_revision` 0→1). A sidecar whose `space_id` is not yet hydrated defers settlement to prevent premature pairing against unscoped rows.

Cross-space file moves: when a file's `space_id` changes (detected via CTE in `update_file`), the asset's `state` is set to `pending` and re-extraction is enqueued, so metadata imported from the former space's sidecars is cleared.

### SA-2: Migration 4 — `space_id` columns (D18)

Migration `0004_space_id.sql` adds `space_id uuid` (nullable) to both `m_photos.assets` and `m_photos.sidecar_files`. Existing rows get `NULL` (unknown legacy scope) and become unreadable for XMP until a Files snapshot hydrates the value. Forward-only. Rollback: `ALTER TABLE m_photos.assets DROP COLUMN space_id; ALTER TABLE m_photos.sidecar_files DROP COLUMN space_id`.

### SA-3: Derive-extract race guard (D3)

The `DerivePayload` carries the sidecar identity (`sidecar_file_id`, `sidecar_content_version`) that extraction observed when enqueueing the derive job. Both the extraction write transaction and the derive commit transaction acquire `pg_advisory_xact_lock` via `sidecar::lock_pairing` before writing, serializing pairing changes against metadata writes within the same household. The derive dedup key includes the sidecar identity so a re-enqueue after a pairing change produces a distinct job entry.

**Success-path guard**: `photos.derive` acquires the advisory lock and reads the current effective same-space sidecar identity before touching any derivative rows or blob references. If the effective sidecar no longer matches the payload identity, the guard fires and the function returns early, leaving all existing rows in `m_photos.derivatives` and all associated blob references intact. If the asset is still `pending` with the same `content_version`, a fresh `photos.extract` job is enqueued under the same dedup key (collapsing with any already-queued extraction) before the obsolete derive job is marked complete. An asset that is already `ready`, has a newer `content_version`, or is trashed enqueues nothing.

**Failure-path guard**: `fail_asset` acquires the same `pg_advisory_xact_lock` and reads the current effective sidecar before the `state = 'failed'` UPDATE. If the sidecar no longer matches, the permanent failure is suppressed and a fresh `photos.extract` is enqueued instead — the asset is re-extracted rather than marked failed. `NULL IS NOT DISTINCT FROM NULL` matches when neither the payload nor the current effective sidecar carries a sidecar file_id, so assets with no sidecar can still be permanently failed.

### SA-4: Space hydration subscribers (D3)

Two subscribers handle space hydration for existing installs where `photos.files` has already completed and legacy photo and video assets remain with `space_id = NULL`:

- **`photos.space.hydration.v1`** (backfill only): processes historical `dev.stube.files.file.snapshot` events. For a **photo** asset it sets `space_id` via CAS, calls `assign_owners(Scope::Media { space_id })` to re-pair any sidecar already scoped to that space, and enqueues re-extraction for the hydrated asset and any displaced sidecar owners. For a **video** asset it only sets `space_id` and enqueues re-extraction.

- **`photos.space.hydration.restore.v1`** (live restore): processes `dev.stube.files.file.restored` events for files trashed before the backfill ran and later restored. Applies the same hydration logic as the snapshot subscriber, restricted to live (non-trashed) assets.

Both subscribers call `mark_stale_pending` when pairing reveals stale metadata. `mark_stale_pending` marks the asset `pending` at detection time even while trashed, using `SELECT ... FOR UPDATE` to acquire a row lock that serializes with concurrent restore transactions. `enqueue_restored` (called by the live-restore handler) enqueues extraction only for assets already in `pending` state, so a healthy `ready` asset restored after the backfill completes is not needlessly re-transcoded.

The pairing recovery subscriber (`photos.sidecar.pairing.recovery.v1`) is amended in two ways: (1) When no scoped replacement candidate exists and the sidecar was previously attributed to a cross-space asset, it now detaches the sidecar immediately (sets `pairing_revision = 1`, runs `assign_owners`, re-extracts the previous owner to clear contaminating metadata) rather than deferring indefinitely. (2) The Phase 1 guard now also processes sidecars with `pairing_revision = 1 AND space_id IS NULL` — sidecars settled before migration 4 added the `space_id` column — so they are re-recovered and their `space_id` is hydrated.

### SA-5: Canonical Photos links carry global ids (D19, tasks 17.1a–c)

A canonical link is `<origin>/app/photos/asset/<global id>` or `…/album/<global id>`; `ObjectSummary.deep_link` is the same route without `/app`, and the bundle receives `/asset/{id}` and `/album/{id}`. The id is the global id as one path segment, matching Files' canonical links and the Albums screen's existing `/albums/{id}`; the bundle refuses a bare UUID or another module's id. Only the routes the bundle opens are declared: `/photos`, `/photos/asset/{id}`, `/photos/albums`, `/photos/album/{id}`. The rest of D19's list stays with the views that implement them, and `open_with`, `share_targets`, `/photos/file/{id}`, `SettingsSchema` and the asset `SnapshotSource` stay open under 17.1 so that Files keeps opening documents and Photos claims no image it does not hold. A single-asset route reads `GET /api/photos/v1/assets/{id}` and shows the viewer over the timeline without favourite or archive, since that read does not carry them.

**Resolvers (decided: option b).** The routes were first declared without a resolver, because a type-wide `photos/asset` resolver also makes assets resolvable, linkable and renderable in activity. With the single-photo link that is accepted, and no core addition separates resolution from sharing: whoever may view a photo can already open it, so naming it for them reveals nothing new. The asset resolver answers only for ids the core already checked `view` on, leaves out videos (paired clips included) and trashed assets, and titles a photo by its capture time (`YYYY-MM-DD_HHMMSS.ext`), never by file name, place, people, album or camera. For a link principal it answers nothing. A photo the caller hid still resolves, so that they keep finding their own link to it. A trashed photo does not resolve: its link gives a visitor nothing, and stays in its maker's `mine=true` list as an unavailable item (authorization sharing). Activity gains no entry from this: Photos records activity for albums only. Search keeps its own summaries, so a hit is not doubled.

### SA-6: The existing library is paired by an hourly sweep (D3, task 6.2a)

"Before activation" left open how a library from before activation gets its pairs. `photos.pair-sweep` does it, as a recurring job and not a snapshot lane: a lane that completes while the gate is off never runs again. It needs the server to register declared recurring jobs (jobs-and-events task 6.1a). A `photos.pair` job whose seeds overflow together now splits in half, so one crowded folder no longer keeps the rest of its batch unpaired.

### SA-7: Off means off; the sweep lets the pairs go (D3, task 6.2b)

"Before activation" said turning the gate off later unpairs nothing and left deactivation open. It is now decided: while `live_photos_pairing` is off, the hourly `photos.pair-sweep` reads the paired clips by id in pages of 1024 and clears their `motion_of` in one transaction per page, under the pairing lock, through `pairing_apply::apply` with a plan that only clears (clearing is always safe, so no plan is computed), then re-submits the freed clips to search as any cleared pair does. It writes nothing else: the clip and still rows, their per-account flags (`favourite`, `archived`, `hidden`) and every album row stay as they are, so the two are ordinary items again, grouped by hash like any other, and a later pairing treats them as before. No setting, migration or event is added. A pair thus goes within the hour after the gate is turned off.

Shared albums. A clip a shared album passes on only through its still (`curation::passed_on`) is an ordinary video once its pair is cleared, so `curation::after_pairing`, called by `photos.pair` and by this release in the same transaction as `search::after_pairing`, removes the `album_grants` row and `in_album` tuple of every cleared clip in each album that does not hold the clip as an item of its own (the rule of `after_remove`), and queues the curation check, so a new or re-paired clip is put right soon. A clip paired again to another still in the same plan loses the grant too, and the check gives it back. The albums are locked in id order before their grants change; a check and a removal lock an album row first, and nothing locks an album before taking the pairing lock, so there is one lock order.

### SA-8: Album viewers get a Live Photo's clip through the album grant (D7, tasks 13.2b and 13.3)

The "Live Photo clips in shares" design (a motion-only companion bound to the album item, carried only when the adder holds `share` on both files, with a new content-read scope) is not built for albums, and is not needed there. The curation grants of an album already give its viewers `view` on a clip whose owner may `curate` it, the clip is withheld behind its still on every other route, and `/motion` already asks for `view` on both. Albums therefore use that. Differences from the old text, each a decision: the right is `curate` on the clip (`source->edit`), the one the album add needs, not `share` on both files; a pair set after the still joined the album reaches the viewers, and a pair set again after it went comes back, by the check, where the old text said pairing never changes a share and re-pairing never restores one; and the pairing job ends the grants of a cleared clip in its own transaction and queues the check when it sets or clears a pair, where a pair used to wait for the hourly run. Links keep the companion text under 13.3.

### SA-9: A guest's file changes only what the same link brought (D3)

Someone with an upload link may add files but not edit the folder. A name was enough to give a photo a new caption, time, place and rating, or a clip. Photos therefore stores `link_id` on assets and sidecars (migration 0019) when `written_by` in Files' events (`files` D10) names a link.

- The sidecar an asset imports leaves out one with a `link_id` other than the asset's. The same rule holds when a sidecar gets its owner, so one that may give no details belongs to no photo and causes no extraction.
- Among the photos a sidecar could belong to, one with the same `link_id`, also none, comes first. Without that a guest's `IMG_1.AVIF` would take the owner's `IMG_1.xmp`.
- New content can change the `link_id` of a sidecar or a photo. `file.updated` with `content` therefore takes the pairing lock, computes the owner again and extracts every photo that gained or lost a sidecar.
- When a photo is deleted for good, its sidecars go to the next photo that may own them, or to none. Their rows go only with their own file, so a photo that arrives later still gets the details.
- `link_id` is part of `pairing::eligible`, of the groups that `match_motion` counts and of the steps by which the plan widens. Files from a link so never count towards the 16 photos or clips or the 128 candidates of another photo, and pairs by identifier stay within one origin too. So a clip that the owner adds beside a guest's photo stays a video.
- Null means "through no link, or unknown". Mounts, files from before the change and sync have null, so nobody loses details they have.
- Everybody who uses one link is one origin. Two guests with the same link can change the details of each other's pictures. Stube cannot tell them apart; a link for each guest does.
- New content for a guest's photo from someone who may edit makes it an ordinary photo. The guest's XMP file then no longer counts for it.

### SA-10: Live Photos pair by default (D3, task 6.2c)

`live_photos_pairing` defaults to `true`, where "Before activation" kept it `false` until its list was done. The list is done, the sweep pairs a library from before (SA-6) and the setting lets every pair go again (SA-7). A server with no value for the setting starts pairing: its hourly `photos.pair-sweep` pairs the existing library, and a still and its clip are one item in the timeline, counts and albums (a clip is no longer counted as a video of its own). A configuration that says `false` stays off. Two things stay open and are not part of this decision: Photos has no delete of its own for a photo yet, and when it gets one, deleting a still must take its paired clip along, or the clip would show as a video of its own; and the legacy MP4 etag backfill under "Before activation" runs where it is needed, an etag-less video is simply no candidate.

### SA-11: The hook starts with what faces need (D13, D18, group 14)

Three points of D13 did not survive contact with the code.

- **No `migrations()` on the hook.** Photos was to have two migrations when photo-intelligence appended its own. It has 19 and gets more. Versions appended at run time would move with each new Photos migration, and an installed server would refuse to start. The `ml_*` tables are therefore ordinary migrations of `m_photos` with fixed numbers, whether or not an implementation is present.
- **Only members with a caller.** The trait starts with `contribute`, `preview_ready` and `asset_deleted`, and the store with `preview` and `settings`. D13 names the task that adds each other member. `semantic_search` came with photo-intelligence 10.0, together with what reads the photos.
- **The fake lives in `stube-photos`.** `stube-photos` uses `stube-testkit` in its tests, so a fake there would implement the trait of another copy of the crate.

`face_recognition` can be stored before anything looks for faces. No screen shows it until photo-intelligence 19.1 acts on it. Rollback: an older binary ignores the stored value. A binary with `face_recognition` but without `semantic_search` refuses a stored document that has both and uses the defaults, so face recognition is off until an admin turns it on again.

### SA-12: Photos catches up with files that changed while it was off (D3)

A household can turn Photos off. Files' events then pass it by, and turning it on again replays only the files that exist. So Photos has to ask afterwards.

- **The job.** `photos.catch-up`, built on `stube_sdk::catch_up`, asks Files about the file of every asset with `Content::presence` (files D15) and settles what it learns: `gone` deletes the asset through the code of `file.deleted`; `trashed` and `present` take over the trash state through the code of `file.trashed` and `file.restored`, so a later restore brings back albums, caption and favourites.
- **Only a plain "gone" deletes.** A file that is missing from the replay says nothing. An error, no answer or an offline mount keeps the photo, and the household's next run follows an hour later. The same goes for a photo whose change fails; the others go on.
- **When.** Once per household for what is left from before, and again after each `dev.stube.core.module.enabled` for Photos. Assets of shared albums come first. A check of the file on every read was rejected: `view` through an album is used in about ten paths, and each would need another query.
- **How.** 200 assets per step and one transaction per changed asset. A job works for 20 seconds, then queues the next one. `file_catch_up` (migration 20) keeps the place, so a run that breaks off continues within five minutes. A run that Photos was turned on after cannot end the new one. The job runs on the default queue, because a backup can fill the `photos` queue.

Left open: an XMP file that was deleted while Photos was off keeps its row in `sidecar_files`. Rollback: restore the backup made before the update with the previous image, because an older binary refuses a database with a migration it does not know.

### SA-13: A photo that waits without a job is picked up again (D3)

`photos.extract` and `photos.derive` give up after 8 and 5 attempts, which is about 20 minutes. When storage was away for longer, the photo stayed `pending` for ever, without details, pictures or both.

- **The check.** `photos.waiting-check` runs every hour per household. It looks for managed, untrashed photos that are `pending` and have no job, and queues `photos.extract` for them, which leads to the pictures as for a new photo. It also finds photos that were given up before this version.
- **Waiting is not lost.** In a large import a photo waits for hours in the line. The jobs of one household and priority run in the order they came (jobs-and-events D4), so the check goes through that line itself. The hourly job only queues a second one, with the time one hour before as `before`. When the second one runs, all jobs that waited in front of it have started. It looks only at photos that were neither changed nor tried since `before`; its next pages keep the same `before`. While one waits, the hourly job adds no other.
- **Running and waiting for the next attempt.** Such a job is not in front of the check. So `photos.extract` and `photos.derive` set `assets.tried_at` (migration 24) when an attempt starts. The hour covers the longest wait between two attempts. A photo that is queued again gets a new `tried_at` too. `photos.derive.again` has a line of its own (priority -1); a photo that waits only there may be queued again once more than needed.
- **Reading first.** Before that, it reads one byte of each photo's file. If storage is away, the run ends there and uses up no try, so an hour without storage costs one read. A file that is lost while others can be read is passed over and does not hold up the rest.
- **Three tries.** `assets.waiting_tries` (migration 25) counts how often a photo whose file could be read was queued again. After three the photo is left alone, so one that ends the decoder each time cannot keep the server busy. New content and a finished photo set it back to 0. A photo that was read and cannot be decoded is `failed`, not `pending`, and the check does not touch it.

Left open: a later reading of a finished photo, such as for faces or the pairing identifier, that was given up is not found by this check.

### SA-14: The map needs no download and no map library (D10, D19, groups 9, 23 and 25)

The map waited for `stube data fetch`, a download command that was never built, and it would have shown a blank background to every household whose operator does not run it. Place names had the same problem and were solved by shipping the data in the server (`photos-search-places`); the basemap follows.

- **Data in the server.** The basemap is compiled in, 600 KB. `GET /map/config`, `[modules.photos.map]` and the optional tile URL are gone: with one background there is nothing to configure. Streets are therefore not shown; a household that wants them is a new change, which has to answer that a tile server learns what people look at.
- **No map library.** With four simple layers and no tiles, MapLibre GL would bring a worker, a stylesheet, glyph files and several hundred kilobytes to do what a canvas does. The same data and rules draw the map in the apps.
- **One spot stays one cluster.** The rule that every photo is a cluster of its own from zoom 17 is gone: photos of one house would lie on top of each other, out of reach. A cluster that cannot be split opens its photos.
- **The photos of a cluster** are the timeline with `bbox`, as a person's photos are the timeline with `person`: the same grid, selection and viewer. `GET /assets?bbox=` is not needed for it. Like there, the archive is included and hidden photos are not.
- **Less to ask with.** `from`, `to` and `view` had no user on the map and are left out.
- **In the apps.** mobile-apps left the map out because it would have needed a tile source. That reason is gone (group 25).

Nothing is stored and no schema changes. Rollback: an older server does not have the routes, and clients do not offer the map without them.

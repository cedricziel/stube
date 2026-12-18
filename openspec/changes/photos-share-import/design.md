## Context

A person looks at a photo in a chat, a browser or a mail app and wants it in their own Stube library. Today the only ways in are the backup engine (`mobile-apps` D6, which reads the device photo library) and the Files web UI. Neither takes "this one, from here, now".

The server already has everything this needs. This change is a client change: two OS entry points, a confirmation sheet, a small durable queue, and a pipeline built from calls the backup design already uses.

The server surface used, all existing (see `server/openapi.json`):

| Step | Call | Scope |
| --- | --- | --- |
| Library lookup | `POST /api/photos/v1/assets/lookup` | `photos:read` |
| Blob check | `POST /api/v1/blobs/check` | `core:write` |
| Upload | `POST/HEAD/PATCH/DELETE /api/v1/uploads` | `core:write` |
| Landing folder | `POST /api/files/v1/folders` (`ensure: true`) | `files:write` |
| Create file | `POST /api/files/v1/files` with `Idempotency-Key` | `files:write`, `core:write` |
| Albums | `GET /api/photos/v1/albums?filter=owned`, `POST /api/photos/v1/albums/{id}/assets` | `photos:read`, `photos:write` |

The Photos app already requests all of these scopes (`clients/apps/photos/lib/sign_in_panel.dart` asks for `photos` and `files`). The server answers 403 for a module the household has switched off.

## Goals / Non-Goals

**Goals**

- One or many photos and videos from the OS share sheet to the person's own library, once each, with original bytes.
- The person sees which account and household receive them, and picks an optional album they may write to.
- Private by default; sharing is never a side effect.
- A confirmed import survives kills, restarts and flaky networks, never mixes accounts, and cleans up after itself.
- No server change.

**Non-Goals**

Those in the proposal: outbound sharing, camera-roll backup, third-party integrations, deleting originals, similarity dedup, editing, other media types and other modules, and web share-in.

## Decisions

### D1: The client runs the pipeline; the server stays unchanged

Alternatives: a server "import" endpoint that takes a batch (rejected: the upload, link and album routes already compose, and a batch endpoint would need its own authorization, parity and MCP surface for no new capability); a module-side inbox (rejected: modules never see the phone).

Pipeline per item, after the person confirms:

1. Hash the staged file (BLAKE3, streaming).
2. In-batch dedupe: equal hashes collapse to one item.
3. `assets/lookup`: a hit means the library holds it; skip upload and link, and add the asset to the album when one was chosen.
4. `blobs/check`: present means create the Files entry from the claim without bytes.
5. Otherwise resumable upload via `ResumableUploader` (`clients/packages/stube_core/lib/src/upload/resumable_uploader.dart`), which already runs its own check, create, append and HEAD-resume.
6. `POST /api/files/v1/files` into `Shared to Stube/` with a stored `Idempotency-Key`.
7. If an album was chosen, wait for the asset (D6), then `POST .../albums/{id}/assets` with a stored `Idempotency-Key`.

There is no server change, no new scope, no migration, no OpenAPI diff and therefore no `make api-client` run. REST/MCP parity holds trivially: this change adds no capability to the server, so no tool or `ParityExemption` is needed.

### D2: What is reused, and where it does not fit

| Existing piece | Path | Use here | Gap |
| --- | --- | --- | --- |
| Resumable uploader | `clients/packages/stube_core/lib/src/upload/resumable_uploader.dart`, `state_store.dart`, `upload_source.dart`, `abort.dart` | Used as is for step 5 | Needs a BLAKE3 for the item, which does not exist yet (D4) |
| Backup ledger | `clients/apps/photos/lib/backup/backup_ledger.dart`, `ledger_database.dart`, `ledger_upload_state_store.dart` | `ItemKeyCodec` idea and the "ledger per account" scoping | Does not fit: items are keyed by `device_id` and a photo-library `local_id`, `modified_at` is `NOT NULL`, the destination is `device.root_folder_id` under `Photos/<device>`, rows hang off run accounting, and schema v1 refuses newer schemas. A shared item has no device resource, no run and a different folder |
| Account scoping | `clients/apps/photos/lib/backup/account_scope.dart`, `clients/packages/stube_core/lib/src/household_scope.dart`, `account_sessions.dart` | Used as is: one queue per `(server, account)`, sign-out hook | None |
| Album list | `owner_album_list_client.dart` | Used as is for the picker | Returns owner albums only; the role and sharing fields are read for the safeguard in D7 |
| Account labels | `clients/apps/photos/lib/account_labels.dart` | Used for the sheet and the extension snapshot | None |
| Sheet and progress | `clients/packages/stube_ui` (`StubeSheet`, `StubeProgressRow`) | The Android and in-app sheets | The iOS extension cannot run Flutter (D8) |
| Backup folder rules | `mobile-apps` D6 name-conflict handling | Same 409 policy for D5 | Different folder |

Alternative considered and rejected: add a "shared" device to the ledger. It would put share imports on the backup screen's counters, make a backup reset delete them, and bind their lifecycle to a library scan.

### D3: A separate small `ImportQueue` per account

A drift database per `(server, account)`, in the app's private storage, schema version 1. A newer schema is refused rather than migrated down.

- `import_batch(id, created_at, confirmed_at, server, account, household_id, album_id NULL, album_ack, state, reason, expires_at)`
- `import_item(id, batch_id, staged_name, display_name, media_type, size, blake3 NULL, state, reason, upload_key NULL, create_key, add_key, file_id NULL, asset_id NULL, album_added, attempts, next_attempt_at)`

States: `staged`, `hashing`, `waiting_network`, `uploading`, `linking`, `waiting_asset`, `adding_to_album`, `done`, plus terminal `skipped`, `failed`, `expired`, `cancelled`. `reason` carries the named cause for the UI.

An `UploadStateStore` adapter stores the uploader's state in the item row. `create_key` and `add_key` are written before their request is sent.

Data portability: the queue is transient client state, not household data. Everything that matters lands in Files and Photos, which stay readable without Stube. No export format is needed.

Rollback: delete the database file and sweep the staging directory. Nothing server-side depends on it. Uploads in flight become unfinished uploads the server expires, and files already linked remain.

No CloudEvents are produced or consumed by the client. The server already emits `file.created`, which makes the asset (see D6).

### D4: Hashing needs a streaming BLAKE3 that does not exist yet

No BLAKE3 exists in the clients (`mobile-apps` 12.2 is unbuilt). Group 1 builds a streaming hasher behind an interface in `stube_core` (additive SDK piece; no break). Pure Dart or FFI is chosen by a benchmark on a mid-range Android device and a recent iPhone, with the 120 MB iOS extension limit in mind: the hasher runs in the app, not in the extension. `mobile-apps` 12.2 later reuses it.

### D5: The landing folder and name conflicts

Files go to `Shared to Stube/` in the person's home space, created with `POST /api/files/v1/folders {space: "home", path, ensure: true}`. It is deliberately not under `Photos/`, because `mobile-apps` D6 offers each folder there as a backup device. The folder is private to the account, like the rest of the home space.

The original filename is kept after sanitizing; `modified_at` is passed when the provider supplies it. The first create uses `on_conflict: "fail"`. On 409 `files:name-conflict` the response's `existing` file is compared by BLAKE3: equal records that file as the item; different retries with `rename`. This is the backup policy (`mobile-apps` D6), reused unchanged.

### D6: Album membership waits for the asset, by lookup

Photos creates assets from Files `file.created` events, asynchronously. The client therefore cannot add to the album right after the link. It polls `assets/lookup` for the hash with backoff 1, 2, 4, 8, 16, 32 s, up to about 5 minutes while the app is in the foreground, then parks the item as `waiting_asset`. Parked items retry on app open and on background runs for up to 24 hours. After that the item stays a library file and shows "Added to Stube, not to the album". The wait is bounded so a broken Photos worker never loops forever.

`album_added` and `add_key` make the add idempotent; the server's `already-present` skip reason counts as added. Alternative: a client-side server event stream. Rejected for v1: the app has no event subscriber and polling is bounded and simple.

### D7: Private by default and the album safeguard

The destination is private unless the person chooses an album. Albums are owner-only today (`PhotosAlbumSummary.role == "owner"`, `shared == false`). The sheet is written for the day sharing lands, without waiting for it:

- Offer only albums where `role` is `owner` or `editor`.
- If `shared` is true, `role` is not `owner`, or either value is missing or unparseable, treat the album as shared: show who can see it (when known) and require a second explicit acknowledgement.
- The sheet never creates a share, a link or a permission and never changes an album's sharing.
- Location: an album may show location to viewers (`link_show_location` defaults off server-side). The acknowledgement names that photos carry their location unless the album hides it.

### D8: Platform entry points

**Android.** The Photos app's `MainActivity` (`clients/apps/photos/android/app/src/main/AndroidManifest.xml`, `singleTop`) gains an intent filter for `ACTION_SEND` and `ACTION_SEND_MULTIPLE` with `image/*` and `video/*` only. A `MethodChannel` hands the URIs to Dart; a small Kotlin helper copies each into app-private staging with `ContentResolver.openInputStream` and a streaming copy while the sender's grant lives (the grant lasts until the receiving task ends and cannot be persisted for `ACTION_SEND`). No third-party sharing plugin: the surface is a few lines, and a plugin would add a dependency that sees every shared file.

No new permission. `MediaStore.setRequireOriginal` is used only when the app already holds `ACCESS_MEDIA_LOCATION` (it does not today) and the URI is a MediaStore URI; the share flow never asks for it.

The General app does not register for `image/*` or `video/*` (Amendment A2); it keeps its other share types.

**iOS.** A Share extension target `dev.stube.photos.share` in `clients/apps/photos/ios`, a native SwiftUI sheet, not Flutter: a Flutter engine does not fit in the extension's memory limit (about 120 MB) and starts slowly. This is a documented exception to "one UI" in `ui-components`: the extension uses system fonts and colours only, no literal brand colours, and mirrors the sheet's wording from one shared strings list that a test compares with the Flutter sheet.

The extension:

1. Receives `NSItemProvider`s. It uses file representations only (`loadFileRepresentation`, preferring the highest-fidelity registered type such as `public.heic`), never `UIImage` or `Data` re-encodes.
2. Copies each file into the App Group container `group.dev.stube.photos` in 64 KiB chunks.
3. Reads a non-secret snapshot the app wrote to the same container: account labels (privacy-safe, from `account_labels.dart`), households, owner albums with `shared` and `role`, and an `updatedAt`. No token is ever shared with the extension, and the extension makes no network call.
4. Shows the sheet; on confirm it writes `manifest.json` (batch id, items, target, `confirmed: true`) and finishes.
5. The app picks up confirmed manifests when it next runs, once, idempotent by batch id, and creates the batch in the `ImportQueue`.

An extension cannot reliably open its host app, so the sheet says "Stube Photos will upload these when you next open it" until background continuation (D10) exists. An unconfirmed manifest older than 24 hours is deleted. If the snapshot is missing or stale, the sheet says to open Stube Photos once and signs nothing.

Alternative: the extension only stages and the app asks for confirmation on open. Rejected as the primary design: the person leaves the share sheet believing it worked, and the account and household choice should be made where the photo was chosen. It stays as the documented fallback when the snapshot is unavailable.

### D9: Original bytes, and what the OS withholds

The app never decodes or re-encodes a media file. Metadata, including GPS, is exactly what the supplied file holds. The OS can still withhold things before the app sees them, and the guide says so without claiming a result:

- Android photo pickers and `MediaStore` can redact GPS unless `ACCESS_MEDIA_LOCATION` is held; the sender may also strip it.
- iOS shares of "Most compatible" convert HEIC to JPEG and the sheet cannot undo that; sender apps may strip location (the Photos share sheet has a "Location" option).
- A Live Photo arrives as a still unless the provider supplies the paired video; v1 imports stills only and never searches for the companion.
- Some providers hand over a lower-resolution preview or no readable file; the item is marked unreadable, not uploaded in a lesser form.

### D10: Scheduling and the dependency on `mobile-apps`

Until background scheduling exists, uploads run while the app is alive and resume on the next open; the sheet and queue say so. Background continuation (Android WorkManager and the user-initiated data-transfer job on API 34+, a `dataSync` foreground service on 29–33 with its Android 15 limits, `POST_NOTIFICATIONS`; iOS background `URLSession`, `BGProcessingTask`) is `mobile-apps` D7 and D8 (tasks 13.1, 15.x, 16.x), which are not built. This change builds on them in its last functional group rather than duplicating them, and Requires them there.

An explicit share is a user-initiated action: it uses any connected network and ignores the backup's Wi-Fi-only and charging policies, except that iOS Low Data Mode makes it wait. This is a stated policy, not a setting, in v1.

### D11: Accounts, households and sign-out

A batch binds to the confirmed `(server, account, household)`. Uploads proceed only with the session whose `hh` claim equals the batch's household; a mismatch parks the batch (never uploads elsewhere), so switching the active account or household in the app neither redirects nor drops it. Sign-out (`AccountSignOutHooks.cancelScheduledWork`) deletes that account's batches, in-flight uploads and staging, and removes it from the extension snapshot.

The sheet names account, server and household. With several accounts it shows a picker; the household is the one the session is bound to and cannot be changed in the sheet (switch in the app, then share again).

### D12: Bounds

Initial, tunable values: 100 items per share; about 5 GiB staged in total; the free-space floor is 1 GiB after staging; an unconfirmed batch's staging is deleted after 24 hours; a confirmed unfinished item expires after 7 days. A sweeper deletes staging directories with no batch row. Staging is excluded from OS backups (Android `allowBackup=false` already; iOS `isExcludedFromBackup` on the group directory).

### D13: Problem handling

Mapping reuses `mobile-apps` D17; the rows that apply: 401 refresh then sign-in-required (batch waits, keeps staging to the 7-day limit); 403 `access` pause with sign-in again; 404 on the album → items stay in library, album step ends; 409 `files:name-conflict` per D5; 413 `payload-too-large` skip the item; 422 `idempotency-key-reused` new key once; 429 wait `Retry-After`; 507 `insufficient-storage` pause naming the scope; 503 and network errors back off. Nothing is marked `done` unless the server confirmed the file (and the album add, when chosen).

## Failure states

| State | What the person sees | Behaviour |
| --- | --- | --- |
| Extension killed before confirm | Nothing was sent | Unconfirmed staging deleted after 24 h |
| Extension killed after confirm | Waiting to upload | App picks up the manifest once |
| No network | "Waiting for network" | Resumes when a connection returns |
| Signed out or expired token | "Sign in to finish" | Waits; staging kept to 7 days; sign-out deletes it |
| Account switched | Unchanged | Batch keeps its own account; household mismatch parks it |
| Album deleted or not writable | "Not added to the album" | Photos stay in library |
| Quota (507) | "Server is out of space (scope)" | Pause, retry later |
| Too large (413) | "Too large for this server (limit)" | Item skipped |
| Duplicate | "Already in your library" | No upload; album add if chosen |
| Unsupported type | "Not a photo or video" | Left out of the batch |
| Unreadable URI | "Couldn't read this item" | Item marked unreadable |
| Phone storage full | "Not enough space on this phone" | Item refused, rest continue |
| OS kills background work | "Will continue when you open Stube Photos" | Resume from the server's offset |
| 429 | "Server is busy" | Wait `Retry-After` |
| Asset never appears | "Added to Stube, not to the album" | After 24 h, item stays a file |

## Prerequisites

**iOS (needs the Apple Developer account owner; real blocker for signed builds, not for code or unsigned lanes):**

- New App ID `dev.stube.photos.share` and App Group `group.dev.stube.photos`, enabled on both it and `dev.stube.photos`. Portal actions are the account owner's to make.
- Entitlements: `Runner.entitlements` gains the App Group; the extension gets its own entitlements file with the same group.
- Provisioning profiles through `match`: add only the missing profile for the new App ID and refresh the app's, never `match nuke` (rule from `ios-fastlane-builds`).
- `clients/fastlane/Fastfile`: `APPS` has one bundle id per app and `build_signed_app` calls `match` and sets `export_options` provisioning profiles with one identifier; both must take two for Photos. `verify_signed_entitlements` expects one app in the IPA; it must check `PlugIns/*.appex` too (App Group and no unexpected capability) and keep the applinks and webcredentials checks.
- Unsigned lanes (`flutter build ios --release --no-codesign`) must still compile the extension target, so a broken extension fails `make check`'s iOS lane before any signing.
- Info.plist `NSExtensionActivationRule` as a dictionary (`NSExtensionActivationSupportsImageWithMaxCount`, `NSExtensionActivationSupportsMovieWithMaxCount`), never `TRUEPREDICATE`. Deployment target 17.4 for the extension.
- The extension's memory (about 120 MB) and time limits bound what it may do: copy and confirm only.

**Android:**

- Exported intent filter on `MainActivity` for the two actions and the two MIME families; no new permission; `taskAffinity ""` and `singleTop` already set, so the handoff must handle `onNewIntent`.
- Foreground-service and background limits (Android 14/15) apply to the last group only.

## Risks / Trade-offs

- [Memory in the extension] → copy in 64 KiB chunks, no decoding, no network; a XCTest measures peak memory on a synthetic 500 MB file.
- [Apple prerequisites delay signed builds] → ship Android, the engine and the extension code behind unsigned compile checks first; signing is its own group.
- [Polling for the asset hides a stuck Photos worker] → bounded to 24 hours, and the failure is named.
- [Staging holds a lot of private data] → bounded size, app-private/App Group storage, excluded from backup, deleted on cancel, sign-out and expiry.
- [A person confirms for the wrong account] → the sheet names account and household before the button; a test fails when they are absent.
- [BLAKE3 in Dart is slow] → benchmark decides pure Dart or FFI; the interface hides the choice.
- [mobile-apps changes shape under this change] → Requires lines pin the groups this change depends on.

## Migration Plan

Additive. Each group lands behind the app's normal release. Nothing needs a server release. Rollback of the feature: remove the intent filter and the extension target in a release; the queue's database and staging are removed at the next start (`import_queue` is deleted when the feature flag in the build is off). Already-imported files stay in Files and Photos.

## Spec amendments

Both amendments are narrow and edit `mobile-apps`' own files in this PR (listed in the proposal):

- A1: `openspec/changes/mobile-apps/proposal.md` Non-Goals: the iOS share extension exclusion gains "other than the Photos app's for photos and videos (change `photos-share-import`)".
- A2: `openspec/changes/mobile-apps/specs/general-app/spec.md`, requirement "Android share intents reach modules": the General app SHALL NOT register for `image/*` or `video/*`; the Photos app owns those.

## Open Questions

Decisions for the owner, with the recommendation taken in this plan:

1. iOS confirmation: native SwiftUI sheet fed by an App Group snapshot (taken) versus open-app-to-confirm.
2. Apple Developer portal actions need the account owner.
3. Explicit share ignores Wi-Fi-only and charging, waits on Low Data Mode (taken).
4. The General app does not handle images or videos (taken).
5. Landing folder name `Shared to Stube/` (taken; low stakes).
6. Caps: 100 items, about 5 GiB, 1 GiB floor, 24 h and 7 d TTLs (taken; tunable).
7. Live Photos import as stills only in v1 (taken).
8. BLAKE3 pure Dart versus FFI decided by benchmark in group 1.
9. Name-conflict rename policy as in backup (taken).
10. Background continuation waits on `mobile-apps` 13.1, 15 and 16 (taken).

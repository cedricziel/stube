## Context

A person looks at a photo in a chat, a browser or a mail app and wants it in their own Stube library. Today the only ways in are the backup engine (`mobile-apps` D6, which reads the device photo library) and the Files web UI. Neither takes "this one, from here, now".

The server already has everything this needs. This change is a client change: two OS entry points, a confirmation sheet, a small durable queue, and a pipeline built from calls the backup design already uses.

The server surface used, all existing (checked against `server/openapi.json` and the module code on `main` bfa73ea0):

| Step | Call | Scope | Checked in |
| --- | --- | --- | --- |
| Library lookup | `POST /api/photos/v1/assets/lookup` | `photos:read` | `stube-photos/src/lookup.rs` |
| Blob check | `POST /api/v1/blobs/check` | `core:write` | OpenAPI `BlobCheckRequest` |
| Upload | `POST/HEAD/PATCH/DELETE /api/v1/uploads` | `core:write` | `stube-blobs` |
| Home root | `GET /api/files/v1/spaces` (`kind: home`, `root`) | `files:read` | `stube-files/src/spaces.rs:28-39` |
| Landing folder | `POST /api/files/v1/folders {parent, name}` | `files:write` | `stube-files/src/folders.rs:339` |
| Read a node | `GET /api/files/v1/nodes/{id}`, `GET .../nodes/{id}/path`, `GET .../folders/{id}/children` | `files:read` | `stube-files/src/nodes.rs:110,171` |
| Create file | `POST /api/files/v1/files` with `Idempotency-Key` | `files:write` and `core:write` | `stube-files/src/uploads.rs:77` |
| Folder sharing state (Files folders only, never albums) | `GET /api/v1/shares?object=`, `GET /api/v1/share-links?object=` | `core:read` | `stube-authz/src/shares.rs:147,307`, `links.rs:511`; Files resolvers `stube-files/src/lib.rs:159-161` |
| Albums | `GET /api/photos/v1/albums?filter=owned`, `POST /api/photos/v1/albums/{id}/assets` | `photos:read`, `photos:write` | `stube-photos/src/album_items.rs` |

The Photos app already requests all of these scopes (`clients/apps/photos/lib/sign_in_panel.dart` asks for `photos` and `files`). The server answers 403 for a module the household has switched off.

## Goals / Non-Goals

**Goals**

- One or many photos and videos from the OS share sheet to the person's own library, once each, with original bytes; a Live Photo keeps both of its parts when the sender supplies both.
- The person sees which account and household receive them, and picks an optional album they may write to.
- Private by default; sharing is never a side effect, and a folder or album that became shared since the confirmation is noticed before anything is added.
- A confirmed import survives kills, restarts and flaky networks, never mixes accounts, never silently discards confirmed work, and cleans up after itself.
- No server change.

**Non-Goals**

Those in the proposal: outbound sharing, camera-roll backup, third-party integrations, deleting originals, similarity dedup, editing, other media types and other modules, and web share-in.

## Decisions

### D1: The client runs the pipeline; the server stays unchanged

Alternatives: a server "import" endpoint that takes a batch (rejected: the upload, link and album routes already compose, and a batch endpoint would need its own authorization, parity and MCP surface for no new capability); a module-side inbox (rejected: modules never see the phone).

Before anything is copied, the eligibility check of D14 passes. Pipeline per item, after the person confirms and the destination checks of D5 and D7 pass:

1. Hash the staged file (BLAKE3, streaming).
2. In-batch dedupe: equal hashes collapse to one item.
3. `assets/lookup`: a hit means the library holds it; skip upload and link, and add the asset to the album when one was chosen.
4. `blobs/check`: present means create the Files entry from the claim without bytes.
5. Otherwise resumable upload via `ResumableUploader` (`clients/packages/stube_core/lib/src/upload/resumable_uploader.dart`), which already runs its own check, create, append and HEAD-resume.
6. `POST /api/files/v1/files` into the landing folder with a stored `Idempotency-Key`.
7. If an album was chosen, wait for the asset (D6), re-check the album (D7), then `POST .../albums/{id}/assets` with a stored `Idempotency-Key`.

There is no server change, no new scope, no migration, no OpenAPI diff and therefore no `make api-client` run. REST/MCP parity holds trivially: this change adds no capability to the server, so no tool or `ParityExemption` is needed.

**How the plan is recorded (task 2.1).** The planner writes its decision to the item row, so a restart repeats nothing: a hash match inside the share becomes `skipped` with reason `duplicate` (the first item stays); a library hit becomes `done` with reason `in_library` and the `asset_id`, or `adding_to_album` when an album was chosen; a blob that is present without a library asset becomes `linking` with reason `blob_present`; everything else becomes `uploading`; a 403 from either route holds every undecided item with reason `access` and sends nothing further; a staged file whose size or bytes no longer match the row is held with reason `content_changed`. Cancellation is checked at every boundary: before a cached hash is used, before and after each read and at the end of the file, before the hash is recorded, before the lookup is sent, after it answers and before the blob check is sent, and before every queue write. Once it is set nothing more is sent and no decision is written; the report lists only decisions the queue really wrote and counts what is left undecided for the next run. Every planning write names the item's `create_key` as it was when the work began (`restage` draws a new one, so no schema change is needed): work for bytes that were replaced meanwhile finds another key and is discarded and counted as stale, never applied. A library hit is decided against the batch's album as it is in the same transaction as the write, so a change of album during the lookup is honoured. **A duplicate verdict names its representative.** No representative is stored: it is the earliest item of the batch with the same hash that is not skipped. `skipped`/`duplicate` is written only if that item, read again inside the write, is another item of the same batch that still has the `create_key` the planner saw, still has the hash and is not skipped; otherwise the twin stays undecided and the next run elects again (so a representative restaged while its twin was hashing never leaves the twin skipped against a stale digest). The same rule runs the other way inside `restage`: when no other item of the batch still holds the old bytes unskipped, every `skipped`/`duplicate` twin of them goes back to `staged` with its hash kept, in the same transaction. Both contents then stay covered, also after a restart, because the decision lives only in the rows. Only the first run decides an item: an item already past `staged`/`hashing` is never decided again. A share carries at most 100 items (D12), so one lookup and one blob check each cover the whole batch. The planner talks to the server through two small interfaces (`LibraryLookup`, `BlobPresence`) and reads staged files through `StagedSource`; thin adapters over the generated `lookupAssets` and `checkBlobs` calls arrive with task 2.3, which needs the abort-aware `checkBlobs` the uploader already wraps.

**What the lookup and the check actually say.** `assets/lookup` takes up to 1000 BLAKE3 hashes and returns, per hash, the oldest asset the caller holds in their library (`library` permission, `source->view`). It leaves out trashed assets and assets the caller has hidden (`lookup.rs:216`), and an asset visible only through an album or a direct share. So "not found" does not prove the bytes are absent from the server: the file may be trashed, hidden or only shared with the person. `blobs/check` covers that case, because it answers for content the household already stores and the caller may claim. A hidden or trashed copy therefore leads to step 4 (a new Files entry from the claim) rather than a second upload, and, when an album was chosen, the new asset is added.

### D2: What is reused, and where it does not fit

| Existing piece | Path | Use here | Gap |
| --- | --- | --- | --- |
| Resumable uploader | `clients/packages/stube_core/lib/src/upload/resumable_uploader.dart`, `state_store.dart`, `upload_source.dart`, `abort.dart` | Used as is for step 5 | Needs a BLAKE3 for the item, which does not exist yet (D4) |
| Backup ledger | `clients/apps/photos/lib/backup/backup_ledger.dart`, `ledger_database.dart`, `ledger_upload_state_store.dart` | The `ItemKeyCodec` idea and "one store per account" scoping | Does not fit: items are keyed by `device_id` and a photo-library `local_id`, `modified_at` is `NOT NULL`, the destination is `device.root_folder_id` under `Photos/<device>`, rows hang off run accounting, and schema v1 refuses newer schemas. A shared item has no device resource, no run and a different folder |
| Account scoping | `clients/apps/photos/lib/backup/account_scope.dart`, `clients/packages/stube_core/lib/src/household_scope.dart`, `account_sessions.dart` | Used as is: one queue per `(server, account)`, sign-out hook | None |
| Album list | `owner_album_list_client.dart` | Used as is for the picker | Returns owned albums only; the role and sharing fields are read for D7 |
| Account labels | `clients/apps/photos/lib/account_labels.dart` | Used for the sheet and the extension snapshot | None |
| Sheet and progress | `clients/packages/stube_ui` (`StubeSheet`, `StubeProgressRow`) | The Android and in-app sheets | The iOS extension should not run Flutter (D8) |
| Backup folder rules | `mobile-apps` D6 name-conflict handling | Same idea for D5 | Different folder, and a different 409 reading (D5) |
| Backup network policy | `mobile-apps` D7 (Wi-Fi only by default; a metered Wi-Fi counts as cellular; roaming never uploads) | Followed by D10 | The settings screen and policy code are not built (`mobile-apps` group 14, no code under `clients/`), so this change carries a minimal per-share version |
| Live Photo model | `apps/photos/lib/backup/library_source.dart` (`pairedVideoName`, `isLivePhoto`) | Naming only | It reads `PHAssetResource`s from a photo-library asset; a share extension receives no `PHAsset`, so the resources are not available (D9) |

Alternative considered and rejected: add a "shared" device to the ledger. It would put share imports on the backup screen's counters, make a backup reset delete them, and bind their lifecycle to a library scan.

### D3: A separate small `ImportQueue` per account

A drift database per `(server, account)`, in the app's private storage, schema version 1. A newer schema is refused rather than migrated down. The scope is pinned to the file (`import_scope`), and every row accessor also filters by it (a row counts only when its batch belongs to the pinned scope), so a handle never reads or changes another scope's rows even if some other writer put them in the file.

- `import_scope(id, server, account)`: one row, `CHECK (id = 1)` and primary key, written by the first open of the file in the same transaction as the schema (`INSERT OR IGNORE`, then read back). Every later open compares it with the requested `(server, account)` and refuses any other scope with `ImportScopeMismatch`, **even while the file is still empty**, so two accounts that open the same new file cannot both win. This is part of schema version 1: no `import_scope`-less database was ever released, so no migration exists or is needed.
- `import_batch(id, created_at, confirmed_at, server, account, household_id, album_id NULL, album_role NULL, album_ack, landing_folder NULL, state, reason, attention_since NULL)`; `state` defaults to `'staged'` and has no `CHECK`, because groups 2 and 3 define the batch states
- `import_item(id, batch_id, group_id NULL, part ('single'|'still'|'motion'), staged_name, display_name, media_type, size, blake3 NULL, state, reason, upload_key NULL, upload_path NULL, create_key, create_key_rename NULL, add_key, file_id NULL, asset_id NULL, album_added, attempts, next_attempt_at, key_replaced NULL)`; `upload_path` is the server path of the created upload (the uploader's resume state needs it next to `upload_key`); `key_replaced` is a fixed code naming the last deliberate key replacement or restage
- `landing_folder(id, server, account, household_id, folder_id, name, created_at, verified_at)`, `UNIQUE(server, account, household_id)`: one current row per account and household (D5). The scope columns let opening a file that holds another account's folder be refused structurally

States per item: `staged`, `hashing`, `waiting_network`, `uploading`, `linking`, `waiting_asset`, `adding_to_album`, `done`, plus `held` (needs the person's decision: see D5, D7, D12), `skipped`, `failed`, `cancelled`. `reason` carries the named cause for the UI. There is no silent terminal "expired" state (D12).

An `UploadStateStore` adapter stores the uploader's state in the item row. `create_key` and `add_key` are drawn when the item row is created, `create_key_rename` the first time the rename body is needed, and every key is stored before its request is sent.

**A key is stable per request body, not forever per row.** The same body, restarted, retried or resumed, always uses the same key: no normal path rotates one. A key is never shared between two bodies (each key column is unique and a drawn key is checked against every key in the queue). Keys change only through deliberate, named calls that touch nothing else:

- *Changed content.* After the first recorded hash, a different hash or size is refused (`ImportContentChanged`). `restage` is the one way to new bytes: in one transaction it clears the hash, the upload key and path, the rename key, `file_id`, `asset_id`, `album_added` and the attempts, and draws new `create_key` and `add_key`. No key of the old bytes survives next to the new ones. Twins left out only because of the old bytes are reopened in the same transaction (see "A duplicate verdict names its representative").
- *Changed destination.* `replaceAddKey` gives the album add a new key for a new album. It leaves the file, the upload and the create keys alone.
- *Authorised recovery.* `replaceCreateKey(body, reason)` replaces the create key of one body, and only after the reconciliation of D5 (`reuseReconciled`, the 422 case) or the person's retry (`userRetry`).

Each deliberate replacement is recorded in `key_replaced`. Replaced keys are not remembered: drawing is 128 random bits, so a retired key is not issued again in practice.

Data portability: the queue is transient client state, not household data. Everything that matters lands in Files and Photos, which stay readable without Stube. No export format is needed.

Rollback: delete the database file and sweep the staging directory (after the person has retried or discarded held work). Nothing server-side depends on it. Uploads in flight become unfinished uploads the server expires, and files already linked remain.

No CloudEvents are produced or consumed by the client. The server already emits `file.created`, which makes the asset (see D6).

### D4: Hashing needs a streaming BLAKE3 that does not exist yet

No BLAKE3 exists in the clients (`mobile-apps` 12.2 is unbuilt). Group 1 builds a streaming hasher behind an interface in `stube_core` (additive SDK piece; no break): `Blake3Hasher` takes the input in pieces of any size and `finalizeHex()` returns the standard digest as **lowercase** hexadecimal, so tasks 2.1 and 2.3 can pass it straight to `blobs/check` and `assets/lookup`, which take lowercase hashes. It is pure Dart (`package:hashlib`) for now, chosen over `blake3_dart` (one-shot API only, no streaming) and over a native build (no existing native BLAKE3 dependency, and a toolchain cost nobody has asked for yet). The hasher runs in the app, not in the iOS extension. `mobile-apps` 12.2 later reuses it.

Measured on a MacBook with an Apple M-series chip (single thread, 64 KiB reads of one reused buffer), not on a phone: compiled ahead of time 248 MiB/s (1 GiB) and 249 MiB/s (4 GiB), JIT 171 MiB/s, resident memory 13 to 16 MiB for both the 1 GiB and the 4 GiB input. For reference, the native Rust `blake3` crate on the same machine does 1683 MiB/s. Phone numbers are a release gate (task 8.2), not part of group 1, and a native implementation is revisited only if that measurement shows it is needed.

The engine hashes between reads without blocking the UI and stops when cancelled: it hashes one piece, yields to the event loop, checks cancellation, and reads the next, so an interface this small (`update` per piece) is enough. Whether that needs a background isolate is an implementation choice, decided by the measured behaviour in task 2.1, not fixed here.

### D5: The landing folder, and the 409

**Why not `ensure: true`.** `POST /folders` with `ensure` is `mkdir -p`: it returns 200 with whatever live folder already has that name (`folders.rs:362`, `descend_or_create` at `folders.rs:468-490` returns the existing id). In the home space that folder can be one the person created and shared on purpose. Permissions flow down the tree: `files/folder` and `files/file` take `view` from `parent->view` and `edit` from `parent->edit` (`stube-files/src/authz.rs:15-33`), so a share or link on the folder, or on an ancestor, reaches every file created below it, and a Photos asset reads its source file's `view` (`stube-photos/src/authz.rs`, `library: source->view`). Reusing a pre-existing folder by name could therefore expose imported photos without any album or consent.

**Safe default.** The app never reuses a folder by name. It creates its own and remembers it:

1. Find the home root: `GET /api/files/v1/spaces`, the item with `kind: "home"` and its `root` (`files:read`).
2. Create `POST /api/files/v1/folders {parent: <root>, name: "Shared to Stube"}` (no `ensure`). `201` creates a fresh folder. `409 files:name-conflict` means the name is taken: do not look inside, try `Shared to Stube (2)`, `(3)`, and so on (client-side; folder creation has no rename option, `OnConflict::Fail` at `folders.rs:435`). Record the created folder's id and name in `landing_folder`.
3. At execution, before the first `POST /files` of every engine run, verify the recorded folder: `GET /nodes/{id}` answers 200 as a folder (404 means trashed, missing or invisible: create a fresh one as in step 2), and no share or link exists on it **or on any ancestor up to and including the home root**: `GET /nodes/{id}/path` gives the chain, whose first item must be the `root` from step 1 (a chain that does not reach it is cut and counts as unknown), and for each node of the chain `GET /api/v1/shares?object=stube:files:folder:<id>` and `GET /api/v1/share-links?object=...` must answer 200 with an empty list (`core:read`; they need `share` on the object, which the home owner holds through `owner` and `parent->share`). A freshly created folder is checked like any other: it inherits whatever the root or an ancestor grants, so "fresh" says nothing about its audience.
4. If a share or link is found, the batch is `held` with "Your folder for shared photos is visible to other people. Import anyway, choose a new private folder, or cancel?". If the check cannot be completed (an error, 403, a cut chain), the batch is `held` with "Can't check who can see your folder for shared photos". "Import anyway" only acknowledges that audience; it never applies to a folder that is missing, trashed, unreadable or whose chain is cut. "Choose a new private folder" creates the next free name and records it, and the check runs on it too. Nothing is created in a folder found shared or unknown without the person saying so, and never in a missing one.

A folder this app recorded for another account is never used: `landing_folder` is per account and per household. Naming it under the home root (not under `Photos/`) keeps it out of the backup "devices" of `mobile-apps` D6.

**How the check is recorded (task 2.2).** `LandingFolders.prepare` reads the home root, then either takes the recorded folder (read as a live folder first) or creates a fresh one; a 404 on the recorded folder creates a fresh one. Every folder is checked the same way: the chain from the root, then both share routes on every node of it. Anything that cannot be answered ranks above a found share, so a found share is acknowledgeable only when the whole chain could be read: the batch is held with reason `folder_shared` (import anyway offered), `folder_unknown` (a failed read, a cut chain, or no free name after 50 tries) or `access` (a 403), and the last two never offer import anyway. A held batch gets `state = 'held'` and keeps its first `attention_since`; a successful check stamps `landing_folder.verified_at` (informational only: every run checks again), writes `import_batch.landing_folder` and lifts a hold that one of those three reasons put on the batch. **The check fails closed and is applied inside one write.** Before any Files call, a batch held for a reason the check did not put there (for example `household_changed`) is not checked at all: the outcome carries that reason, nothing is read, created or written. After the reads, `holdBatch` and `useLandingFolder` look at the batch inside their own transaction, because a hold can arrive while the check is reading: a hold for another reason is never replaced by a failed check and never lifted by a good one, and the outcome then reports the batch's own reason. `useLandingFolder` also compares the folder id it checked with the one now recorded for the household and attaches nothing when they differ (reported as `superseded`), so a slow check of a replaced folder cannot stamp, attach or release anything. A failed check is held to the same rule: it names the folder it was about (the one recorded when it began, or the one it recorded itself), and `holdForLandingFolder` writes the hold only if that is still the recorded folder inside the transaction. A late `folder_shared`, `folder_unknown` or `access` for a replaced folder writes nothing, offers no import anyway and reports `superseded`, so it cannot overwrite the replacement's result. Replacing the recorded folder clears `verified_at`, so a new folder never inherits the old one's timestamp. The folder-create body is a type with only `parent` and `name`, so `ensure` cannot be sent. The Files reads go through a `LandingFiles` interface, tested against a fake tree; the adapter over the generated client arrives with 2.3.

**What the check can and cannot prove.** These two routes can be trusted for Files folders, unlike for albums (D7): Files registers object resolvers for `files/file`, `files/folder` and `files/mount` (`stube-files/src/lib.rs:159-161`), so a share or link row on a live folder resolves and is listed; `share_item` and `link_item` only drop rows whose object does not resolve (`stube-authz/src/shares.rs:510`, `links.rs:511`). Household audiences appear as share rows too (`ShareItem.audience`). So an empty answer for every node of a complete chain is real evidence that no direct grant existed on the folder or its ancestors **at the moment of the check**. It cannot prove: anything about a moment after the check (a person or another client can share the folder or the root while the run is in progress, and the run does not recheck per file; the guarantee is "checked at execution time", never "private forever", and the next run checks again); grants on siblings or descendants (they do not reach new files, so they are not read); or a grant on an object the routes cannot resolve (treated as unknown, which holds the batch). The routes list direct grants only, so the client walks the chain itself.

**The 409 on creating a file.** `POST /api/files/v1/files` with `on_conflict: "fail"` answers `409 urn:stube:problem:files:name-conflict` with the extension `existing`, a global id only (`stube-files/src/tree.rs:463-471`). The id's type says what is in the way: `stube:files:file:<uuid>` or `stube:files:folder:<uuid>`.

- Folder: a folder owns the name. Do not read inside it, never overwrite; create the file again with `on_conflict: "rename"` under a new key.
- File: `GET /api/files/v1/nodes/{id}` (`files:read`) returns a `FilesNode` with `blake3`, `size` and `available`. Same `blake3` as the item: record that file as the item (nothing created). Different `blake3`, or a node without one: create again with `on_conflict: "rename"`. `replace` is never sent.
- A missing blob is not a 409: `POST /files` answers 404 `not-found` for a blob "the caller holds no claim on" (`uploads.rs:74-77`). The client then uploads the bytes, not retries the link.
- `409 files:not-a-folder` or `files:too-deep` means the recorded folder no longer fits: `held`, re-verify (D5 step 3).

**Idempotency.** The create body is fixed per key: `create_key` belongs to the `fail` body, `create_key_rename` to the `rename` body, both written before sending. A changed payload always takes a new key; a retry takes the same key and the server replays the stored response, or completes a half-settled create (`uploads.rs:778`). `422 urn:stube:problem:idempotency-key-reused` means the server saw that key with another body, which the client's own rules should make impossible. The client does not rotate and resend, because the earlier request may have created the file. It re-resolves first: `GET /folders/{landing}/children` (`files:read`) and look for the item's name or a node with its `blake3`. A node with the item's `blake3`: record it. A same-named node with another `blake3`: handle as a file conflict above. Nothing found, and no pending half-created file: the item is `held` with "Couldn't confirm this file", and a retry from the person uses a new key once. The same applies to `409 conflict` while a request is in flight: wait and retry with the same key.

**How the link step is recorded (task 2.3, link and recovery).** `ImportLinker.link(itemId)` runs for an item in `linking` in a batch with a landing folder. The body in play is the `fail` body under `create_key` until the rename key exists, then the `rename` body under `create_key_rename` (so a restart after a conflict resumes the rename). A lost answer is a connection fault, the item waits, and the next run sends the same key, so the server's stored response is replayed and nothing is made twice. Outcomes: 201 or its replay records the file (`done`, or `waiting_asset` when the batch has an album, D6); 409 name-conflict with a folder renames without reading it, with a file reads `GET /nodes/{id}` and records it when its `blake3` is the item's, else renames under `create_key_rename` (403 on that read holds the item as `existing_unreadable`, a failed read waits and keeps the key); 404 re-checks the landing folder first (below) and only then sends the item back to `uploading`; 422 key-reused reads `children` of the landing folder first and records a node with the item's `blake3`, renames around a same-named other file, else holds the item as `unconfirmed` without sending anything or replacing a key (the person's retry replaces the key of the body in play once, `userRetry`); 409 `files:not-a-folder` / `files:too-deep` holds as `landing_folder`; a 409 `conflict` in flight waits and keeps the key. `replace` has no value in the request type, so it cannot be sent. Every request is claimed first and every write names the item as the step found it (below), so work for bytes, keys or a folder that are gone is refused (`stale`).

**Waiting keeps the step.** A wait does not move the item: it keeps `linking` (or `uploading`), names the cause in `reason` (`rate_limited`, `insufficient_storage:<scope>`, `network`, `server_busy`, `sign_in_required`, ...) and sets `next_attempt_at` (null for the sign-in wait, which nothing but a sign-in wakes). `waiting_network` stays the state of the network-policy gate (D10). One table (`actionFor`, over the upload SDK's `UploadFailure` shapes from `stube_core`) maps a failed request to a wait, a hold or a skip for the link and the upload alike: 429 waits `Retry-After`, 507 pauses for 6 hours (D17's recheck) naming a known scope, 401/`signInRequired` waits for sign-in, 403 holds as `access`, 413 and `payloadTooLarge` skip as `too_large`, 5xx and connection faults back off from 5 s doubling to 15 minutes.

**Every send is gated, every write is guarded (review of the link step).** `ImportQueue.claimStep` reads and decides in one transaction before any request, follow-ups included: the item is still the one the step began with (create key, rename key, hash and landing folder, a `StepIdentity`), it is in the step's state, its batch is not held for any reason, the recorded landing folder is the batch's folder and was verified by the last check (a replaced or re-recorded folder, and a failed recheck, take that away), and nothing the item waits for is still due (`next_attempt_at`; the sign-in wait has no time and lasts until `resumeAfterSignIn`). Only then does it say `go`, and for a create it records the folder the body is addressed to (`create_parent`) and draws the rename key. Every write of the step (record, park, hold, skip, send to upload) compares the same identity inside its transaction; a restage, another landing folder or a rotated key makes it `stale`, and a state another path decided is `alreadyDecided`, which is reported as not applied, never as success. A late 409, 422 or node answer therefore posts nothing under a replacement's key.

A key belongs to one body and a body to one parent. When the batch's folder is not the one the keys were claimed for, nothing is sent: the old folder is read back first. Nothing of the item there: both create keys are replaced (`parent_changed`) and the item starts over for the new folder. A copy of it there, or no answer: the item is held as `unconfirmed` and the person's retry (which replaces the key once) accepts a possible copy in the old folder. The files are not linked into a folder the app replaced.

A 404 of the create is a missing parent or a missing blob. The landing folder is checked again first (`LandingFolders.prepare`): a folder that is gone or not fine holds the batch and sends nothing to upload; a replaced folder makes the step stale; only a folder that checks out makes it the blob, counted per item (`blob_misses`), and the third further miss holds the item as `blob_missing` instead of looping.

`create_parent` and `blob_misses` are two nullable or defaulted columns added to `import_item` in schema version 1: the queue is not shipped yet, so there is no installed v1 to migrate.

**How the upload step is recorded (task 2.3, upload resume).** `ImportUploader.upload(itemId)` runs for an item in `uploading` that has its hash, through `BlobUploads` (the SDK's `ResumableUploader` behind `ResumableBlobUploads`, whose state store is the queue's own `ImportUploadStateStore`). The upload key and path live in the item row, saved before the request they guard, so a killed process continues the same server-side upload from the offset the server reports, never a second one; a retryable failure keeps them, and only a finished upload forgets them (`recordUploaded`, which also moves the item on to `linking`, whether the server stored the bytes or already held them). A failure goes through the same `actionFor` table as the link: 413 skips as `too_large` (the server's limit is passed on), 507 pauses 6 hours naming the scope, 429 waits `Retry-After`, a signed-out account waits with no timer, 403 holds as `access`; a staged file that no longer matches holds the item as `content_changed`, an unreadable one as `unreadable`. A cancelled call writes nothing. The upload is claimed first (`claimStep`, as for a send: batch not held, no wait still due, the sign-in wait lasting until `resumeAfterSignIn`) and every write names the item as the step found it (`StepIdentity`), so the result for restaged, re-keyed or re-homed bytes, or for an item another path decided meanwhile, is discarded and reported as not applied (`stale` when the item changed, `notDue` when it is no longer uploading). Hold, skip and park name the expected step (`uploading`, with the same identity), so a late upload error never regresses an item that was linked, held or advanced meanwhile. The claim comes before the staged source is opened: a held batch or a parked item opens nothing and sends nothing. The SDK's state store is addressed by the item's create key, not its id (`ImportUploadStateStore`; `uploadStateFor`, `saveUploadState`, `clearUploadState` take the key): a restage draws a new create key and drops the state, so a load, save or clear that the old call makes late finds no item and touches nothing of the replacement, with the same bytes or other, and also from another handle on the same database file. A reply that reaches a call the caller cancelled is discarded, whatever it says; a stored blob is found again by the next run (the server reports it present).

### D6: Album membership waits for the asset, by lookup

Photos creates assets from Files `file.created` events, asynchronously. The client therefore cannot add to the album right after the link. It polls `assets/lookup` for the hash with backoff 1, 2, 4, 8, 16, 32 s, up to about 5 minutes while the app is in the foreground, then parks the item as `waiting_asset`. Parked items retry on app open and on background runs for up to 24 hours. After that the item stays a library file and shows "Added to Stube, not to the album". The wait is bounded so a broken Photos worker never loops forever.

Album add semantics as the server defines them (`album_items.rs`, OpenAPI `POST /albums/{id}/assets`): up to 500 asset ids per call, answered with which were added and which skipped. A skipped id is `not-found` (missing, trashed, hidden by the caller, or a motion clip its still withholds), `forbidden` (viewable but not in the caller's library) or `already-present`. An add that adds nothing changes nothing, and a retry with the same `Idempotency-Key` replays. The album routes answer 404 for an album that is not the caller's own, 403 for a share-link caller, 409 `photos:album-limit` at 50 000 and 422 for a reused key. The client reads the three skip reasons as: `already-present` is added; `not-found` for a photo it just waited for is shown as "Couldn't add: hidden or removed in your library"; `forbidden` as "Not in your library". Neither is retried silently. On `422 idempotency-key-reused` the client re-reads the album's assets through lookup before deciding, never blindly rotating (same rule as D5).

Alternative to polling: a client-side server event stream. Rejected for v1: the app has no event subscriber and polling is bounded and simple.

### D7: Private by default, and the album is re-checked at execution

The destination is private unless the person chooses an album.

**What the client can and cannot learn about an album's audience in v1.** `GET /api/photos/v1/albums` lists the caller's own albums only, each with `role` (always `owner`) and `shared` (documented as always `false` while albums are owner-only, so a constant, not a measurement); a share-link caller gets an empty page; the summary has no link or visibility field. The core share routes are **not** evidence for albums: Photos registers no object resolver (`stube-photos/src/lib.rs:136-157`, test `photos_contributes_source_summaries_and_no_object_resolver` asserts zero), and `share_item` and `link_item` drop every row whose object has no resolved summary (`stube-authz/src/shares.rs:510`, `links.rs:511`). An empty share or link list for an album therefore never means the album is private, and this change reads neither route for albums. The album's audience cannot be verified in v1, for any album. This is a stated limitation of the server today, not something the client works around; when album sharing lands, that change defines the field the client reads.

Rules:

- **Writability source.** The own-albums list is the source: the album must be listed with a `role` that may add (`owner` today, `editor` once it exists). Nothing else is offered.
- **Audience warning on selection.** Because the audience cannot be verified, the sheet shows an explicit warning whenever an album is chosen: "Stube Photos can't check who can see this album. Photos you add join it, with their location, for everyone who can see it." The wording claims neither that the album is private nor that it is shared. The person acknowledges it once. The acknowledgement is stored with the album id (`album_ack`: album id and time) and is not asked again for that destination within the batch. If the list ever reports `shared: true` or a role other than `owner` for it, the warning is stronger ("This album is shared") and counts as a changed audience.
- **At execution, from the live list, not from the confirmation.** Before the first album add of every engine run and before every retry, the app re-reads `GET /albums`. It proceeds only if the album is still listed, its `role` still allows adding, and its id and `role` equal those confirmed. Gone, not writable, different id or different role: the album step is `held`, nothing is added and the photos stay in the library.
- **No consent loop.** A retry of the same destination never re-asks the audience question. It is asked again only when the destination changed (another album), or the list changed the audience facts (`shared` turned `true`, the role changed, the id differs).
- **What "continue" does.** The held-state action that acknowledges the audience ("Add anyway", if the UI offers it) only records the acknowledgement. It never overrides a missing, unwritable or changed album: those states offer only "Choose another album" and "Skip the album".
- The import never creates a share, a link or a permission and never changes an album's sharing.

**Album-only recovery: "Choose another album".** When only the album step fails (the add answered 403 or 404, or the album is gone, not writable or held), the batch offers "Choose another album" next to "Skip the album". It keeps every library file: `file_id` and `asset_id` stay on the item rows, nothing is uploaded or linked again, and no second asset is created. Choosing runs the whole of D7 for the new destination: the album must be listed with a writable `role`, the audience warning is shown and acknowledged again (an acknowledgement for the first album does not carry over), and a new `album_ack` replaces the old one. Only the album add is retried, under a new `add_key` stored before the request, because the destination changed (the old key stays tied to the old album's request body). In the queue this is one call, `changeAlbum`: in one transaction it records the new album, drops the old `album_ack` and gives every item that has not joined the old album a new `add_key`, so the album cannot change without the keys nor the keys without the album; group 2 must use it and nothing else to change an album. Items already added keep their key and stay in the first album. Items already added to the first album stay there. If the new album is also refused (403, 404, not writable, over the limit), the batch stays where it is, nothing is added, the library files stay, and the person can try another album, skip the album, or leave the photos in the library.

### D8: Platform entry points

**Android.** The Photos app's `MainActivity` (`clients/apps/photos/android/app/src/main/AndroidManifest.xml`, `singleTop`) gains an intent filter for `ACTION_SEND` and `ACTION_SEND_MULTIPLE` with `image/*` and `video/*` only. A `MethodChannel` hands the URIs to Dart; a small Kotlin helper copies each into app-private staging with `ContentResolver.openInputStream` and a streaming copy while the sender's grant lives (the grant lasts until the receiving task ends and cannot be persisted for `ACTION_SEND`). No third-party sharing plugin: the surface is a few lines, and a plugin would add a dependency that sees every shared file.

No new permission. `MediaStore.setRequireOriginal` is used only when the app already holds `ACCESS_MEDIA_LOCATION` (it does not today) and the URI is a MediaStore URI; the share flow never asks for it.

**Coexistence with the General app.** Nothing here narrows the General app or Files: Files declares `share_targets` `*/*` (`openspec/changes/files/design.md`), and the General app's own share handling and its future "Save to Files" stay as they are and mean something different (store the file in Files, with a folder choice) from importing into Stube Photos (an exactly-once library import with an optional album). Where both apps are installed and both declare a matching share target for the shared type (Files declares `*/*`, so the General app may), the person picks one in the OS chooser, and only the app picked acts. This change asserts nothing about how the OS lists or orders them, and nothing about whether the General app registers for a given type; there is no cross-app handoff, no shared queue and no shared staging.

**iOS.** A Share extension target `dev.stube.photos.share` in `clients/apps/photos/ios`, a native SwiftUI sheet, not Flutter: extensions run under tight, OS-controlled memory limits, and a Flutter engine inside one is an avoidable risk and a slow start. The extension therefore streams, never loads a whole file, and does no hashing, decoding or networking. This is a documented exception to "one UI" in `ui-components`: the extension uses system fonts and colours only, no literal brand colours, and mirrors the sheet's wording from one shared strings list that a test compares with the Flutter sheet.

The extension:

1. Receives `NSItemProvider`s. It uses file representations only (`loadFileRepresentation`, preferring the highest-fidelity registered type such as `public.heic`), never `UIImage` or `Data` re-encodes.
2. Copies each file into the App Group container `group.dev.stube.photos` in small chunks.
3. Reads a non-secret snapshot the app wrote to the same container: account labels (privacy-safe, from `account_labels.dart`), households, owned albums as last seen (id and name only, with the time they were last seen), and an `updatedAt`. The snapshot carries no counts, no `shared` value and no claim about who can see an album, and the extension labels the list "Albums as last seen in Stube Photos". The live checks (D7) happen in the app at execution. No token is shared with the extension, and the extension makes no network call. The snapshot is a convenience for the sheet only; the app re-checks everything at execution (D5, D7).
4. Shows the sheet; on confirm it writes `manifest.json` atomically (write a temporary file, then rename) with the batch id, items, target and `confirmed: true`, and finishes.
5. The app adopts confirmed manifests when it next runs, once, idempotent by batch id (D12).

**v1 iOS behaviour: next open.** An extension cannot reliably open its host app and the OS gives no guarantee that the app runs afterwards. In v1 the extension hands off and the app completes the upload the next time the person opens it, and also opportunistically if a real background transfer is actually scheduled (D10). The sheet's last line and the queue say "Stube Photos will upload these the next time you open it." This is a stated limitation, not a defect, and the guide repeats it.

If the snapshot is missing or stale, the sheet says to open Stube Photos once and sends nothing.

Alternative: the extension only stages and the app asks for confirmation on open. Rejected as the primary design: the person leaves the share sheet believing it worked, and the account and household choice should be made where the photo was chosen. It stays the documented fallback when the snapshot is unavailable.

### D9: Original bytes, Live Photos, and what the OS withholds

The app never decodes or re-encodes a media file. Metadata, including GPS, is exactly what the supplied file holds. The OS can still withhold things before the app sees them, and the guide says so without claiming a result:

- Android photo pickers and `MediaStore` can redact GPS unless `ACCESS_MEDIA_LOCATION` is held; the sender may also strip it.
- iOS shares of "Most compatible" convert HEIC to JPEG and the sheet cannot undo that; sender apps may strip location (the Photos share sheet has a "Location" option).
- Some providers hand over a lower-resolution preview or no readable file; the item is marked unreadable, not uploaded in a lesser form.

**Live Photos: both parts, only when both are supplied.** A Live Photo is a still and a short video. The app keeps both, byte for byte, when the sender supplies both, and never invents, merges or strips a part.

- A pair is recognised from the structure the OS hands over, never from file names. On iOS: one `NSItemProvider` whose registered type identifiers include a still image type and a movie type that both load as file representations, or a single bundle type that holds both files (a Live Photo is delivered by some senders as a bundle). On Android: nothing pairs the parts at the intent level, so a still and a video in one `ACTION_SEND_MULTIPLE` are two plain items; a Motion Photo is one file with the clip embedded and is imported as that one file.
- What iOS senders really hand over for a Live Photo is not verified here. A `PHLivePhoto` object loaded with `loadObject(ofClass:)` carries no file bytes and no `PHAssetResource` is available without photo-library access, so it is not a source. The first task of the iOS group is a spike on real devices (Photos, Files, Messages, Safari as senders) that records the exact type identifiers and what loads, and fixes the recognition rule in the spec's scenarios. Until it says a sender supplies both parts, that sender's Live Photo imports as the still alone, and the sheet says "Live Photo: still only (the sender didn't include the video)".
- Pair handling in the queue: the two parts are two `import_item` rows sharing a `group_id`, with `part` `still` and `motion`. Each has its own hash, upload state, `create_key` and `file_id`; each moves through the pipeline on its own and resumes on its own. A group is `done` only when every part is `done`. If one part uploads and the other fails, a retry skips the finished part (its `file_id` or upload completion is stored) and resumes only the other; nothing is re-uploaded and no part is dropped.
- Names: both parts keep their supplied names. If either needs a conflict rename, both take the same ` (n)` suffix, because the server pairs a still with a clip in the same folder by content identifier or by equal stem (`stube-photos/src/pairing.rs:80-100`, clip at most 5 s and 2 s from the still). Pairing is the server's job: the client creates no link between the parts and does not claim they are paired.
- Link order: the motion part first, then the still, so the still's ingestion finds its clip. The album add names the still's asset only; a clip is not an album entry of its own. If the server leaves the two unpaired, both are still in the library as two items and the group is `done`.
- Dedupe is per part: a part whose hash is already in the library is not imported again; the missing part alone is.

**How groups are recorded (group 2.4).** `ImportGroups` reads a group as the rows that share `group_id`; nothing else links the parts.

- *Shared suffix.* Before the first create of a group is claimed, the linker reads the landing folder once and, when any part's name is taken, renames every unsent part to the smallest ` (n)` (n from 2) that is free for all of them (`renameUnsentParts`). The read happens only after a peek claim says the step would go, so a held batch, a parked item or a waiting still reads nothing. Once any part has a claimed or linked create, the names are fixed: a body is fixed once it is sent, and a later conflict falls back to the per-part rename of D5.
- *Clip first.* `claimStep` makes a still wait with the reason `motion_first` while its clip is anywhere before `linking` is finished (`staged` to `linking`). A clip that is `held`, `skipped`, `failed` or `done` no longer holds the still back, so a clip that needs the person does not strand the still.
- *Clip is not an album entry.* `recordLinked` sends a clip to `done` even in an album batch; only a single item and a still go to `waiting_asset`. `albumTargets` is the list the album add (2.5) works through: every item but the clips.
- *Retry.* `retryPart` moves one `held` or `failed` part that has no `file_id` back to its own step (`uploading` once it has its hash, else `staged`; `unconfirmed` keeps its one-time key replacement). A part that is `done` or running is not touched, so nothing finished is uploaded again. `ImportGroups.retry` applies it to each part.
- *Done.* `GroupStatus.isDone` holds when every part is `done`, whether or not the server paired them.

Spec amendment (2.4): D9 said a retry "skips the finished part (its `file_id` or upload completion is stored)". The queue already gives each part its own state, so the retry works on state alone: a finished part is simply not in a state `retryPart` moves.

### D10: Network, scheduling and the dependency on `mobile-apps`

**Network policy.** A manual share does not get to spend mobile data silently. It follows the backup default from `mobile-apps` D7: Wi-Fi only, a metered Wi-Fi network counts as cellular, roaming never uploads, Low Data Mode and Android Data Saver wait. The sheet shows the batch's total size and, when the current network is not allowed, offers "Upload over mobile data for this share" as an explicit, per-share opt-in. When the backup policy settings of `mobile-apps` group 14 exist, a global opt-in there is honoured as the default and the per-share choice still overrides it for that share. Until then (the settings are unbuilt: no network-policy code exists under `clients/`) group 2 carries a minimal check with the same defaults and the per-share flag.

**What runs when.** Group 4 (Android) runs the queue in the foreground while the app process is alive and resumes on the next open, with basic status, retry and verification (group 4, task 4.4). Android and iOS background continuation (WorkManager and the user-initiated data-transfer job on API 34+, a `dataSync` foreground service on 29–33 with its Android 15 limits, `POST_NOTIFICATIONS`; iOS background `URLSession`, `BGProcessingTask`) is `mobile-apps` D7 and D8 (tasks 13.1, 15.x, 16.x), which are not built. It is the last functional group here, Requires them, and is not needed for the first usable slice.

### D11: Accounts, households and sign-out

A batch binds to the confirmed `(server, account, household)`. Uploads proceed only with the session whose `hh` claim equals the batch's household; a mismatch parks the batch (never uploads elsewhere), so switching the active account or household in the app neither redirects nor drops it. Sign-out (`AccountSignOutHooks.cancelScheduledWork`) deletes that account's batches, in-flight uploads and staging, and removes the account from the extension snapshot.

The sheet names account, server and household. With several accounts it shows a picker; the household is the one the session is bound to and cannot be changed in the sheet (switch in the app, then share again).

### D12: Staging, the sweeper and confirmed work

Initial, tunable bounds: 100 items per share; about 5 GiB staged in total; a free-space floor of 1 GiB after staging. Staging is excluded from OS backups (Android `allowBackup=false` already; iOS `isExcludedFromBackup` on the group directory).

**Layout and ownership.** Each batch has its own directory `<staging>/<server-key>/<account-key>/<batch-id>/` with a `manifest.json` and a `lease` file. The app and the extension create the directory and take the lease (a heartbeat timestamp rewritten at least once a minute while they copy or upload). A batch is in exactly one phase, recorded in `manifest.json`: `staging` (copy in progress, lease held), `unconfirmed` (copy done, waiting for the person), `confirmed` (the person confirmed; written by atomic rename), `adopted` (the app has a batch row). Every file is written to a temporary name and renamed.

**Claiming, the budget and links.** These are the rules the code holds beyond the layout:

- The directory's name, the manifest's `batch_id` and its `owner` marker (`<server-key>/<account-key>`, hashes of the server and the account, so no name appears in a path) must agree; item ids must be file-name safe and unique ignoring case, and `lease` and `manifest.json` are reserved in any case. A manifest that disagrees is reported and kept, never read as the batch and never deleted.
- A batch is claimed exclusively: an id that already names anything in the account's directory (a batch of any phase, a file, a link) is refused with nothing touched, and a failed staging deletes only the directory that call created. The lease file is created exclusively as the claim, so two callers that race cannot both own the directory.
- The byte budget is spent on the bytes actually read, a chunk at a time and before the chunk is written; a declared size is only a hint, used to refuse an item that obviously cannot fit without reading it. The room is the smaller of the account's remaining cap and the free space above the floor, read once per item, so free space is never subtracted twice. An item that goes over is refused alone, its partial file removed and its bytes released, and later items still stage. The count is shared by every share staging at the same time in the account, so two cannot spend the same room. The stream is flushed every few hundred KiB, so memory stays bounded for any length.
- Nothing follows a link: size counting, listing and deletion skip links. Below the staging root (which the app chose and trusts), the server and account directories must be real directories or absent: a link or a file in either place makes every create, read and delete throw `StagingUnsafePath` and the size count read zero, before anything is touched. The check is made when an operation starts; a link planted in between by something that can write to the root is out of scope.
- Free space is shared across simultaneous copies on one staging root **in this isolate**: the ledger is a Dart static, so another isolate or process has its own and is seen only through the next idle reading of the disk (no native or cross-isolate coordination here). It is read once when no copy is running, every chunk written since is subtracted from that reading, and a copy that is refused or fails gives its bytes back **only after they are gone**: the stream is cancelled and awaited, the sink closed and the partial file deleted (a failed share likewise gives back its finished items only after it has deleted their directory). A refused or failed copy's partial file therefore still counts while its stream is being cancelled, so a competing copy cannot spend the same room; the cost is that streams which overrun together may both be refused. If a deletion fails the charge stays, since the bytes are still on disk; the next idle reading counts the file while it exists and not after the sweeper has removed it, so the charge cannot outlive the file by more than one idle period. A failed lease write or rename discards the partial file and releases its charge exactly once. A chunk is refused when the bytes in flight plus the chunk would pass `free - floor`; the reading is never retaken while a copy runs, so no byte is counted twice. Writes by other processes are not seen until the next idle reading.
- `confirm` drops the lease: a confirmed batch is protected by its phase, not by a heartbeat. An item of unknown size is judged by its real bytes, like any other.

**What the sweeper may delete.** Only these, and only inside the account scope it runs for:

1. An `unconfirmed` or `staging` directory with no batch row, whose lease heartbeat is older than 24 hours. This is the only silent expiry.
2. A temporary file older than 24 hours, inside a batch that holds no fresh lease.
3. A directory of an account that was signed out (done by the sign-out hook, not by the sweeper's age rule).

It never deletes: another account's directory; a `confirmed` manifest that is not yet `adopted`; any directory whose lease is fresh (an extension or an app crash between "copy done" and "manifest written" leaves a stale lease, never a deleted file earlier than 24 hours); a directory with a batch row in a non-terminal state. Adoption writes the batch row in one transaction and only then flips the manifest to `adopted`, so a crash between the two re-adopts by batch id instead of losing or duplicating the batch. A `confirmed` manifest older than 24 hours with no batch row is pending adoption, not an orphan: the sweeper keeps it, and the app surfaces it (the queue shows it as waiting to be adopted, with retry and discard) instead of deleting it. The sweeper takes the set of batch ids the queue has rows for and never deletes those (the engine owns them). A directory whose manifest cannot be read, or does not describe it, is reported as unreadable and kept, never deleted. A directory with neither manifest nor lease ages from its own modification time, so a crash before the first manifest write still expires only after 24 hours, and a directory with a batch row is kept. The sweeper never follows a link: a link is neither entered nor deleted through. The primitives `pendingAdoption`, `adopt` and `discard` land with the sweeper (task 1.3); task 5.4 only wires them into app start. Adoption also refuses a batch whose staged item is not a plain file (a link would make the upload read whatever it points at): it throws `StagingUnsafePath`, changes neither the manifest nor the queue, and leaves the batch waiting for the person to discard it. The sweeper and the listing of waiting batches do not enter a linked or non-directory server or account directory at all. Adoption is bound to the staging area's own server and account: it compares the queue's scope with the area's scope before it reads or writes anything and refuses a mismatch with a code-only error, so the same batch id staged in two accounts is adopted only by its own. The regression test is `share_import_sweeper_keeps_a_confirmed_manifest_older_than_24h_without_a_batch_row`, with the controls `share_import_sweeper_deletes_an_unconfirmed_dir_older_than_the_ttl`, `share_import_sweeper_keeps_in_progress_staging_with_a_fresh_lease` and `share_import_sweeper_never_touches_another_accounts_staging`.

**Confirmed work is never silently discarded.** After 7 days without finishing, a confirmed unfinished item becomes `held` with "This didn't finish. Retry or discard?" (the queue shows it, and a notification when notifications are allowed). The reason code is `unfinished`; the hold is scoped to the queue's own server and account and never touches an item that finished. Its staged file stays until the person retries or discards it. Discard deletes the staging for that item. Because held staging counts against the cap, a new share that would exceed the cap is refused with a message that names the waiting items.

Cancel by the person aborts in-flight uploads (`DELETE /api/v1/uploads/{id}`), deletes that batch's staging and leaves files already linked in Files.

### D13: Problem handling

Mapping reuses `mobile-apps` D17; the rows that apply: 401 refresh then sign-in-required (batch waits, staging kept); 403 `access` pause with sign-in again; 404 on the album → items stay in library, album step ends; 409 `files:name-conflict` per D5; 413 `payload-too-large` skip the item; 422 `idempotency-key-reused` re-resolve per D5 and D6, never blind rotation; 429 wait `Retry-After`; 507 `insufficient-storage` pause naming the scope; 503 and network errors back off. Nothing is marked `done` unless the server confirmed the file (and the album add, when chosen).

### D14: Eligibility is checked before any byte is copied

Copying a shared file is the costly and sensitive step, so it comes last. On both platforms the app finds out first whether a share can be taken at all.

- **Android.** `MainActivity` receives the intent and, before the Kotlin helper opens any URI, asks Dart for the eligible accounts: signed-in accounts whose session is restorable and bound to a household (`AccountSessions`, `AccountScope`). None: the sheet says to sign in to Stube Photos first, no URI is opened, nothing is staged and no request is sent.
- **iOS.** The extension reads the App Group snapshot before it loads any `NSItemProvider` representation. The snapshot is eligible when it exists, parses at a schema version the extension knows, lists at least one account with a household, and is not older than the freshness limit (7 days, tunable). Missing, unreadable, newer-schema, empty or stale: the sheet shows "Open Stube Photos once, then share again" and stages zero bytes and sends zero requests. Staleness cannot be proven wrong the other way: the snapshot only changes when the app runs, so an account the server revoked is caught at execution, not here.
- **Again at confirmation.** When the person taps confirm, the app (Android) or the extension (iOS, against the snapshot's `generation`, which the app bumps on every sign-in, sign-out, account switch and household change) checks the same things. If the chosen account is no longer signed in, the household changed, or the snapshot generation moved, this is a failure before confirmation: nothing is adopted, the bytes staged so far (not yet confirmed) are deleted at once, and the sheet says why and to share again. On iOS the extension does not write a `confirmed` manifest in that case. Deletion is limited to this pre-confirmation case and to an explicit sign-out of the account; once a batch is confirmed, a household mismatch never deletes it.
- **At adoption.** The app adopts a confirmed manifest only for an account that is still signed in and whose session household equals the manifest's. Account explicitly signed out: the batch is not adopted and its staging is deleted (as sign-out does, D11). Account signed in but bound to another household: the batch is adopted as parked (D11), never uploaded elsewhere and never deleted, by this check or by the sweeper (D12: a confirmed batch is only ever removed by sign-out or by the person's discard), until the session's household matches again or the person discards it.
- **Accounts that exist but cannot upload.** A restorable session that later answers 401 or 403 is handled by D13 (the batch waits or pauses with the access reason), not by this check.

## Failure states

| State | What the person sees | Behaviour |
| --- | --- | --- |
| No eligible account, or stale or missing iOS snapshot | "Sign in to Stube Photos" or "Open Stube Photos once" | Nothing copied, nothing sent |
| Account signed out or household changed before confirm | "Share again after signing in" | Staged bytes deleted, nothing adopted |
| Extension killed before confirm | Nothing was sent | Unconfirmed staging deleted after 24 h without a lease |
| Extension killed after confirm | Waiting to upload | App adopts the manifest once |
| No network, or only mobile data | "Waiting for Wi-Fi" with the opt-in | Resumes when allowed |
| Signed out or expired token | "Sign in to finish" | Waits; staging kept; sign-out deletes it |
| Account switched | Unchanged | Batch keeps its own account; household mismatch parks it |
| Landing folder visible to others, unreadable or its chain cut | "Your folder for shared photos is visible to others" or "can't be checked" | `held`; "import anyway" only for a found share, never for a missing or unreadable folder |
| Album gone, not writable, or its id or role changed | "The album changed since you confirmed" | Album step `held`; photos stay in library; only "Choose another album" or "Skip the album" |
| Album add refused (403/404) | "Not added to the album" | Photos stay; "Choose another album" retries the add only, with a new key and the sharing check again |
| Quota (507) | "Server is out of space (scope)" | Pause, retry later |
| Too large (413) | "Too large for this server (limit)" | Item skipped |
| Duplicate | "Already in your library" | No upload; album add if chosen |
| Hidden or trashed copy exists | Imported as a new file | The check finds the blob; a new library entry is created |
| Unsupported type | "Not a photo or video" | Left out of the batch |
| Unreadable URI | "Couldn't read this item" | Item marked unreadable |
| Phone storage full | "Not enough space on this phone" | Item refused, rest continue |
| One part of a Live Photo failed | "1 of 2 parts uploaded" | Retry resumes only the missing part |
| OS kills background work | "Will continue when you open Stube Photos" | Resume from the server's offset |
| Waiting longer than 7 days | "This didn't finish. Retry or discard?" | `held`; staging kept until the person chooses |
| 429 | "Server is busy" | Wait `Retry-After` |
| Asset never appears | "Added to Stube, not to the album" | After 24 h, item stays a file |

## Prerequisites

**iOS (needs the Apple Developer account owner; a real blocker for signed builds, not for code or unsigned lanes):**

- New App ID `dev.stube.photos.share` and App Group `group.dev.stube.photos`, enabled on both it and `dev.stube.photos`. Portal actions are the account owner's to make.
- Entitlements: `Runner.entitlements` gains the App Group; the extension gets its own entitlements file with the same group.
- Provisioning profiles through `match`: add only the missing profile for the new App ID and refresh the app's, never `match nuke` (rule from `ios-fastlane-builds`).
- `clients/fastlane/Fastfile`: `APPS` has one bundle id per app and `build_signed_app` calls `match` and sets `export_options` provisioning profiles with one identifier; both must take two for Photos. `verify_signed_entitlements` expects one app in the IPA; it must check `PlugIns/*.appex` too (App Group and no unexpected capability) and keep the applinks and webcredentials checks.
- Unsigned lanes (`flutter build ios --release --no-codesign`) must still compile the extension target, so a broken extension fails before any signing.
- Info.plist `NSExtensionActivationRule` as a dictionary (`NSExtensionActivationSupportsImageWithMaxCount`, `NSExtensionActivationSupportsMovieWithMaxCount`), never `TRUEPREDICATE`. Deployment target 17.4 for the extension.
- Extensions run under tight, OS-controlled memory and time limits; the extension copies and confirms only, and streams, never loading a whole file. No fixed number is promised here; the XCTest in task 5.2 measures peak memory against the limit of the test device and fails on growth with file size.

**Android:**

- Exported intent filter on `MainActivity` for the two actions and the two MIME families; no new permission; `taskAffinity ""` and `singleTop` already set, so the handoff must handle `onNewIntent`.
- Foreground-service and background limits (Android 14/15) apply to the last group only.

## Risks / Trade-offs

- [Memory in the extension] → copy in small chunks, no decoding, no network; an XCTest checks that peak memory does not grow with file size.
- [Apple prerequisites delay signed builds] → ship Android, the engine and the extension code behind unsigned compile checks first; signing is its own group.
- [Polling for the asset hides a stuck Photos worker] → bounded to 24 hours, and the failure is named.
- [Staging holds a lot of private data] → bounded size, app-private/App Group storage, excluded from backup, deleted on cancel, sign-out and unconfirmed expiry; confirmed work is held visibly, not kept invisibly.
- [A person confirms for the wrong account] → the sheet names account and household before the button; a test fails when they are absent.
- [BLAKE3 in Dart is slow] → benchmark decides pure Dart or FFI; the interface hides the choice.
- [An album's audience cannot be verified] → the sheet says so on every album choice and never claims private or shared; the acknowledgement is asked once per destination; when album sharing lands that change supplies a real field. [A folder's audience is checked only at execution time] → the guarantee is stated as such and each run checks again.
- [The Live Photo recognition rule depends on what senders hand over] → a spike fixes it before the iOS group's pairing code; unpaired parts still import safely as plain items.
- [mobile-apps changes shape under this change] → Requires lines pin the groups this change depends on.

## Migration Plan

Additive. Each group lands behind the app's normal release. Nothing needs a server release. Rollback of the feature: remove the intent filter and the extension target in a release. The queue's database and staging are deleted at the next start only when they hold no held or confirmed unfinished work; otherwise the app keeps them until the person retries or discards. Already-imported files stay in Files and Photos.

## Spec amendments

One amendment, narrow, edits `mobile-apps`' own file in this PR (listed in the proposal):

- A1: `openspec/changes/mobile-apps/proposal.md` Non-Goals: the iOS share extension exclusion gains "other than the Photos app's for photos and videos (change `photos-share-import`)".

## Open Questions

Decisions still for the owner, with the recommendation taken in this plan:

1. Apple Developer portal actions (App ID, App Group, profiles) need the account owner. Blocks signed iOS builds only.
2. Whether a pre-existing folder may ever be reused: the plan says no, create a fresh private folder and offer "choose a new folder" when a check fails.
3. The caps (100 items, about 5 GiB, 1 GiB floor, 24 h unconfirmed expiry, 7-day attention prompt) are tunable defaults.
4. Whether to ship Android first as slice 1 and iOS after the Live Photo spike and the signing prerequisites (the plan says yes).

Decided here and no longer open: native SwiftUI sheet fed by an App Group snapshot (with open-the-app as the fallback); Wi-Fi-only default with explicit per-share cellular opt-in; the General app and Files are not narrowed and coexist with Stube Photos on the share sheet; landing folder name `Shared to Stube` with collision-safe fresh creation; Live Photos keep both parts when both are supplied; BLAKE3 implementation by benchmark in group 1; name-conflict policy per D5; background continuation waits for `mobile-apps` 13.1, 15 and 16.

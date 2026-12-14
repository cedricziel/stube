# Design: mobile-apps

## Context

`clients/` is a Dart pub workspace with one package, `stube_core`, that parses `/.well-known/stube`. The core changes add the server pieces the apps use, and several of their task groups already put code into `stube_core`:

- core-foundation group 13 extends `ServerInfo`; groups 17 and 19 add `GET /api/v1/household/modules` (with `ClientSurface`) and `POST /api/v1/objects/resolve`.
- api-gateway groups 14 to 17 generate `stube_api` from `server/openapi.json` (typed `StubeProblem`, `Idempotency-Key` reuse on retry, page streams, `ifMatch`) and make `stube_core` read discovery through it; group 12 adds JMAP-style `/changes` with `cannot-calculate-changes` (410).
- identity preregisters the public client `stube-app` with the claimed redirect `https://stube.58lab.org/oauth/app-callback` (the app-link domain is a build-time setting of the first-party apps, default `stube.58lab.org`) and the private-use redirect `dev.stube.app:/oauth/callback` (the store apps do not use it, see Redirect rules), serves `/.well-known/assetlinks.json` and `/.well-known/apple-app-site-association` from `[identity.app_links]`, never issues `instance:admin` to `stube-app`, requires PKCE S256 and `resource`, sends `iss` in responses, rotates refresh tokens with strict reuse detection (no grace period), and switches households by token exchange of the refresh token with `household=<global id>`. Its design notes that `stube_core` must serialise refreshes and store the new token before acknowledging.
- jobs-and-events group 19 adds `EventStream` to `stube_core` (resume with `Last-Event-ID`, `/changes` on `state`, full resync on `reset`, reconnect with a fresh token on `reauth`).
- blob-storage group 16 adds a resumable upload client to `stube_core` (empty-body creation, chunked append, resume via HEAD, `Stube-Blake3`, check first). Under the MVP reconciliation (F13) BLAKE3 is the only content hash: the apps send no SHA-256 `Repr-Digest`.
- The web desktop (client-architecture) defines the web `ModuleContext` (contract `1.0.0`, `contractVersion` a string), the UI manifest `GET /api/v1/ui/manifest` with the import map, deep links `/app/<module>/<route>`, the `stube_tokens` Dart package, and the webview session handoff (`POST /bff/handoff`, `GET /bff/handoff`) that this change uses (reconciliation F5, F6, F23).

This change builds the two apps and the shared Flutter packages on top of those pieces, and adds what they lack: browser sign-in, durable sync state, background scheduling, the module webview bridge and the design system.

The brief fixes: backup goes into Files under `Photos/<device name>/` in the uploader's home space through the resumable upload API; Photos indexes it like any image (decision 2). The General app hosts module web bundles in a webview through a bridge that implements the same `ModuleContext` and prefers a module's native Flutter package when compiled in; guideline 4.7 applies (decision 7). Tokens come from one W3C DTCG source generated into Dart for `stube_ui` (decision 6). Specs name token roles and components, not colours.

## Goals / Non-Goals

**Goals:**

- Background backup that a family can install and forget: it survives app restarts, flaky networks and reinstalls without duplicating files, and says clearly when it is stuck and why.
- One sign-in implementation for both apps that supports every server sign-in method without the app ever seeing a password or passkey.
- Module UI written once for the web desktop runs in the General app unchanged.
- iPad workflows that use the available window width and keep the person's place through split view and resize.
- Store-compliant by construction: each platform rule we rely on is named, and the code path that satisfies it is tested or listed for manual review.

**Non-Goals:** see proposal.md.

## Decisions

### D1. Package and app layout

| path                            | kind          | depends on                                                                | owns                                                                                                   |
| ------------------------------- | ------------- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `clients/packages/stube_api`    | generated     | `http`                                                                    | unchanged; api-gateway owns it                                                                         |
| `clients/packages/stube_core`   | Dart + plugin | `stube_api`, `drift`, `crypto`, `http`                                    | servers, auth, tokens, sync, local store, upload client (blob-storage), event stream (jobs-and-events) |
| `clients/packages/stube_ui`     | Flutter       | `flutter`                                                                 | tokens → `ThemeData` + `StubeTokens` extension, icons, components                                      |
| `clients/packages/stube_module` | Flutter       | `stube_core`, `stube_ui`, `webview_flutter`                               | `NativeModule`, `NativeModuleContext`, `ModuleWebView`, bridge host page                               |
| `clients/packages/stube_photos` | Flutter       | `stube_core`, `stube_ui`, `stube_module`                                  | photo library UI; `NativeModule` for `photos`                                                          |
| `clients/apps/photos`           | Flutter app   | all of the above, `photo_manager`, `workmanager`, `background_downloader` | onboarding, backup engine and schedulers, backup UI                                                    |
| `clients/apps/general`          | Flutter app   | `stube_core`, `stube_ui`, `stube_module`, `stube_photos`                  | shell, navigation, deep links, share intents                                                           |

`stube_core` stays importable from pure Dart (tests run with `dart test`); the platform pieces it needs (secure storage, browser auth, file lock path) sit behind interfaces (`SecretStore`, `BrowserAuthenticator`, `AppPaths`) with Flutter implementations in `stube_core/lib/flutter.dart`, which only Flutter packages import. The backup engine lives in the Photos app, not in a package: no other app backs up photos, and keeping it in the app keeps the platform scheduling code next to the native project files it configures.

App identifiers: iOS bundle ids `dev.stube.photos` and `dev.stube.general`; Android application ids the same. Minimum platforms: iOS 17.4 (the first release whose `ASWebAuthenticationSession` accepts an `https` callback), Android 10 (API 29) with target SDK as required by Play at release time.

### D2. Sign-in through the platform browser (RFC 8252)

Flow, implemented in Dart in `stube_core` (`OAuthClient`), with only the browser hop delegated to the platform:

1. Discover: `GET /.well-known/stube` (through `stube_api`), then `links.openid-configuration`; cache the metadata per server for its `Cache-Control` lifetime.
2. Authorize: `code_challenge` S256 from 32 random bytes, `state` and `nonce` from 16 random bytes each, `client_id=stube-app`, `redirect_uri` per D2's redirect rules, `resource=<public_url>/api`, `scope=openid profile offline_access core:read core:write <module>:read <module>:write …` for the modules the app needs (Photos app: `files:*`, `photos:*`; General app: every module enabled for the household, read from discovery).
3. Browser: `ASWebAuthenticationSession` (iOS, `prefersEphemeralWebBrowserSession = false` so an existing server session and saved passkeys are reused) with an `https` callback on the app-link domain, and Android's Auth Tab (Custom Tabs with an `https` redirect handed back to the launching app) where the browser supports it, else Custom Tabs, from which Android delivers the same `https` redirect as a verified App Link. The server's own pages run passkeys (WebAuthn in the system browser, platform authenticators and synced passkeys), password + TOTP and the upstream federation redirect. Federation's `__Host-stube_fed` cookie binding works because the whole flow stays in one browser session.
4. Callback: verify `state`, verify `iss` equals the discovered issuer (RFC 9207), exchange the code with `code_verifier`, validate the ID token (signature from JWKS, `iss`, `aud`, `exp`, `nonce`), read the household from the access token's `hh` claim (decoded, not verified; the server verifies).

Embedded webviews are never used for sign-in (RFC 8252 §8.12); `ModuleWebView` refuses navigation to `/login`, `/oauth/*` and `/account/*` and opens them in the platform browser instead.

Library choice: the browser hop uses `flutter_web_auth_2` (maintained, supports both platform APIs); PKCE, metadata, token requests and validation are our own Dart code, because AppAuth does not check `iss` in responses and its Android redirect activity needs a manifest-level scheme per app anyway. JWT validation uses `jose_plus` (EdDSA and RS256).

Redirect rules: only claimed `https` redirects (RFC 8252 §7.2), one path per app on the app-link domain: `https://<app-link domain>/oauth/app-callback/photos` and `…/general`. The association files name only the signed Photos app for the first path and only the signed General app for the second, so the operating system delivers each code only to its app, including in the Custom Tabs fallback where no session object returns the redirect. Private-use scheme redirects are not used: any app can register a scheme, and `stube-app` is a public client, so a code delivered to a scheme could be redeemed by another app with its own PKCE verifier. This is amendment A1, implemented by this change's group 6. Neither app requests `instance:admin` (identity refuses it for `stube-app`); instance administration stays in the web desktop.

### D3. Tokens, refresh and household switching

- Storage: refresh tokens in the platform keystore (`SecretStore`: iOS Keychain with `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, so background tasks can read it while the phone is locked after the first unlock; Android Keystore-backed encrypted storage). Access tokens live in memory per isolate and are never persisted. Nothing is in iCloud or Google backups (`ThisDeviceOnly`, Android `allowBackup` excludes the store).
- Refresh serialisation: identity rejects refresh-token reuse with no grace period, and the Photos app runs UI and background work in separate isolates (WorkManager headless engine, iOS background task engine) that may be alive at once. `TokenManager.refresh()` takes an exclusive lock on `<app support>/auth/<account-key>.lock` by creating that file exclusively (`File.create(exclusive: true)`, which the OS makes atomic and, unlike `RandomAccessFile.lock`, also serialises isolates of one process; a lock older than two minutes is treated as stale), re-reads the stored refresh token after acquiring it and refreshes with whatever is stored at that moment, so each rotation is spent once (the second isolate uses the token the first stored), writes the rotated token durably before using the new access token, and only then releases the lock. A lock is never taken from its holder on a timer, because a suspended holder could resume and spend the token: the wait is bounded and a lock left by a dead process is cleared once at app start. Access tokens are refreshed when less than 60 s remain or after a 401 `unauthenticated`.
- Lost rotation responses: if the token request fails after sending (network error, no response), the stored token is kept and the next attempt uses it; if the server answers `invalid_grant` (reuse detected, family revoked), the account moves to `signedOut(reason)` and both apps show "Sign in again"; backup pauses with the reason `auth`.
- Household switching: token exchange of the current refresh token with `household=<global id>` (identity D6). The exchange rotates the token under the same lock. Each app keeps one active household per server account; the General app shows a switcher when the account has several memberships. Caches and sync states are keyed by (server, account, household), so switching never mixes data.
- Sign-out: `POST /oauth/revoke` for the refresh token (best effort), delete the secret, clear the webview cookie store (D9), cancel scheduled backup work, keep the local backup ledger (so signing in again does not re-upload), drop caches for that account after confirmation. Photos confirms first, then atomically writes a scoped non-secret `signOutRecovery` marker with a unique attempt identity before calling `AccountSessions.signOut`. It preserves the prior selection and pending server. The marker routes startup to the canonical server's sign-in step with privacy-safe explicit open choices, even for one remaining account, and is consumed only by a kept sign-in or an explicit open. A safely abandoned or blocked attempt restores its prior recovery marker only if its unique durable attempt identity is still current; path-keyed selection transactions reread and serialize updates across replacement roots in this process. Blocked/secret-still-live outcomes retain the current session with retry; revoked-secret, record and cache partials keep the marker and route off the signed-in screen with outcome-specific copy. An interrupted operation leaves the marker in place, preventing automatic fallback to another account. Photos currently has no account sign-out cleanup hooks; this change adds none.
- Photos account labels: recovery "Open other account" choices and the signed-in account picker use one shared privacy-safe builder over locally saved names, saved email only when needed to disambiguate, and each account's canonical server origin. It strips Unicode format and default-ignorable code points before display and comparison, then uses NFC comparison keys while preserving sanitized saved spelling; it does not attempt general visually confusable detection. Opaque IDs or raw saved URIs are never shown, and list order never distinguishes an account. Accounts group by NFC name and canonical origin. Within a colliding group, a sanitized email appears only when nonempty, distinct from the name, and unique after NFC; shared emails are never displayed. Preliminary email-suffixed labels are checked against all candidate labels, including the current account. Colliding generated suffixes are removed in batches with labels recomputed until stable; every entry involved stays ambiguous, while unique suffixes survive and literal saved names stay unchanged. Final label collisions after NFC remain disabled with a visible and spoken explanation. Recovery choices show a unique name and origin without unnecessary email; only an explicit distinct choice opens and persists the account. On signed-in selection, the app keeps its in-flight guard, confirms the selection file is readable, runs `AccountSessions.restore`, then calls `AccountSessions.restoreAccount` as the final availability check for the chosen internal account key. That targeted check reads the current record and reuses the same server, pending-marker, account-lock, token-presence and fresh-record checks without waiting for unrelated accounts afterward. If the selected key's normalized visible label changed since the tap, the active session and saved choice stay put and the person must choose again from refreshed labels. An accounts-file lock during the final targeted reread is `RestoreStorage.busy`; ordinary restore still reports it as per-account `storageUnavailable`, and a target account lock remains `accountLocked`. For picker comparisons, a usable restore record with the live account's key replaces its cached label fields whether that record restored, is unavailable or is signed out; the live screen session and key stay intact, with its record used only as fallback. A target that disappeared, lost its token, became locked or pending, or became ambiguous leaves the active session and saved choice alone; the picker cache refreshes only when both reads report usable account storage, with the targeted result replacing the selected entry. The signed-in picker uses the route's safe area and leaves unavailable or ambiguous rows disabled with an explanation.
- Step-up: a 401 `step-up-required` (only for credential and admin operations, which these apps do not offer in the MVP) opens the browser flow with `max_age=0`.

### D4. Server registry and discovery

`ServerRegistry` stores servers by origin: discovery document, OIDC metadata and the signed-in accounts. Adding a server accepts a URL typed or pasted by the person (scheme defaults to `https://`), or an invitation link (`https://host/invite/...`, opened in the platform browser, whose completion redirects into the app through the normal sign-in). Rules: release builds require `https` and a certificate the platform trusts; debug builds also accept `http://localhost`, `http://10.0.2.2` and `http://127.0.0.1` for the throwaway test server. The discovery `name` and `public_url` are shown; if `public_url` differs from the typed origin, the app switches to `public_url` after confirming with the person (reverse proxy setups). Confirming the switch discards everything fetched from the typed origin; discovery and `/.well-known/openid-configuration` are fetched again from `public_url`. OpenID metadata is accepted only when `issuer` equals `public_url` and `authorization_endpoint`, `token_endpoint` and `jwks_uri` are same-origin with the issuer, so a hostile origin that names someone else's `public_url` cannot supply its own token endpoint and collect a code and `code_verifier` (OAuth mix-up).

### D5. Local store and sync cursors

One SQLite database per (server, account) through `drift`, in the app support directory (excluded from backups):

```sql
-- schema version 1, owned by stube_core
CREATE TABLE sync_state (household TEXT NOT NULL, collection TEXT NOT NULL,      -- "photos/asset", "files/folder:<uuid>"
  state TEXT, full_sync_cursor TEXT, updated_at INTEGER NOT NULL, PRIMARY KEY (household, collection));
CREATE TABLE etag_state (household TEXT NOT NULL, resource TEXT NOT NULL,       -- "photos/timeline", "photos/timeline/2026-11", "photos/albums"
  etag TEXT NOT NULL, updated_at INTEGER NOT NULL, PRIMARY KEY (household, resource));
CREATE TABLE event_position (household TEXT PRIMARY KEY, last_event_id TEXT, reset_id TEXT);
CREATE TABLE object_cache (household TEXT NOT NULL, id TEXT NOT NULL, type TEXT NOT NULL,
  json TEXT NOT NULL, etag TEXT, updated_at INTEGER NOT NULL, PRIMARY KEY (household, id));
CREATE TABLE media_cache (key TEXT PRIMARY KEY, path TEXT NOT NULL, bytes INTEGER NOT NULL,
  last_used INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0);
```

`SyncEngine` per (server, account, household) registers targets of two kinds, because modules sync in two ways:

- **`ChangesTarget`** for collections that offer api-gateway's JMAP-style `/changes` (Files folders, and any module that offers them):
  1. No stored `state`: full sync by pages; the first page's `state` is stored only after the last page committed locally (`full_sync_cursor` lets an interrupted full sync resume).
  2. Stored `state`: `GET …/changes?since=<state>&max_changes=500` until `has_more` is false; apply `created`/`updated` by fetching objects in batches, delete `destroyed` locally, store `new_state` in the same SQLite transaction as the applied changes.
  3. 410 `cannot-calculate-changes` (old state, ACL epoch changed, or one transaction larger than `max_changes`): drop the collection's state, run a full sync, then delete local rows that the full sync did not see.
  4. 404 (collection gone or access lost): delete the collection's local rows and state. 403 `forbidden` (scope missing): stop syncing it and surface "No access".
- **`BucketEtagTarget`** for resources that are revalidated by ETag instead (reconciliation F19). Photos offers no `/changes` collections, because a household-wide log would leak ids of assets private to other members; it gives per-viewer ETags instead:
  1. `GET /api/photos/v1/timeline/buckets` with `If-None-Match` of the stored list ETag; 304 → nothing changed.
  2. 200 → compare each bucket's `etag` with the stored one; fetch only buckets whose etag changed or is new (`GET /timeline/buckets/{key}` with `If-None-Match`), replace that month's local rows in one transaction with the bucket's ETag; delete local months that are no longer listed.
  3. `GET /albums` list revalidation continues with `If-None-Match` when its own response carries an `ETag`, and refetches in full otherwise. Opened owner album contents use the current plain paginated JSON contract: every open or refresh starts with an unconditional first-page `GET /albums/{id}/assets` and follows fresh response cursors; an album-detail revision ETag does not validate contents. If a supported contents endpoint/client later supplies conditional responses, a 304 may reuse only a matching live in-memory page scoped to the exact active session, album, query, and page; never reuse a validator without its body or across Back, disposal, album change, or account change. For a still-active contents request, missing support, validator, or matching body, or an unusable 304, falls back to an unconditional fetch. Owner-content pages, thumbnail bytes, and validators are not persisted.
  4. 404 or 403 → as for `ChangesTarget`.

Triggers for both kinds: app foreground, pull to refresh, `state` events from `EventStream` naming the collection (coalesced 1 s; for Photos, any `photos/…` state event revalidates the bucket list), and the end of each background backup run.

Evicting: `media_cache` is LRU-bounded (default 1 GiB, setting 256 MiB to 8 GiB); thumbnails for the most recent 2,000 timeline items are `pinned` so the timeline renders offline. `object_cache` is not size-bounded; it holds metadata only.

Connectivity: `Connectivity` combines the platform network state with the outcome of the last request; the UI shows "Offline, showing saved items" when requests fail with network errors, and never infers offline from a 4xx or 5xx.

Schema migration: drift migrations, forward-only. A database whose `user_version` is newer than the app knows (downgrade, restored backup) is deleted and rebuilt: everything in it is a cache, except the backup ledger, which lives in its own database (D6) and is rebuilt from the server.

### D6. Backup engine

Components (Photos app, `lib/backup/`): `LibrarySource` (platform asset enumeration via `photo_manager`), `BackupLedger` (drift, its own database), `BackupPlanner` (decides what to do next under the policy), `Uploader` (blob-storage's resumable client plus background transfer), `FilesTarget` (files module calls), `BackupScheduler` (per platform, D7, D8).

Ledger (schema version 1):

```sql
CREATE TABLE device (id TEXT PRIMARY KEY, server TEXT NOT NULL, account TEXT NOT NULL, household TEXT NOT NULL,
  name TEXT NOT NULL, root_folder_id TEXT,             -- stube:files:folder:<uuid> of Photos/<device name>
  created_at INTEGER NOT NULL);
CREATE TABLE asset (local_id TEXT NOT NULL, resource TEXT NOT NULL,   -- 'photo' | 'video' | 'paired_video' | 'alternate'
  device_id TEXT NOT NULL, modified_at INTEGER NOT NULL, size INTEGER, blake3 TEXT,
  status TEXT NOT NULL CHECK (status IN ('pending','hashing','uploading','linking','done','skipped','failed')),
  attempts INTEGER NOT NULL DEFAULT 0, last_problem TEXT, upload_url TEXT, idem_key TEXT,
  upload_blake3 TEXT, upload_size INTEGER,           -- the content upload_url/idem_key belong to; blake3/size are the latest fresh hash
  file_id TEXT, file_name TEXT,
  file_blake3 TEXT, file_size INTEGER,               -- the content the Files link holds: set at done, kept when a modification resets the row
  taken_at INTEGER, PRIMARY KEY (device_id, local_id, resource));
CREATE TABLE run (id INTEGER PRIMARY KEY, started_at INTEGER, ended_at INTEGER, trigger TEXT,
  uploaded INTEGER, skipped INTEGER, failed INTEGER, bytes INTEGER, stop_reason TEXT);
```

`file_blake3` and `file_size` amend schema v1 in place (the ledger is unshipped, as with `upload_blake3`): content, not metadata, decides whether a changed asset needs a new upload, so the engine compares a fresh hash with `file_blake3` and keeps the existing Files link when they are equal.

Per asset resource, the pipeline is:

1. **Scan.** Enumerate the library newest first (recent photos matter most). New `(local_id, resource)` or a changed `modified_at` → `pending`. `local_id` is `PHAsset.localIdentifier`, unchanged (iOS), or on Android the tuple `a1:<volume>:<version>:<id>`: the MediaStore volume name, that volume's `MediaStore.getVersion`, and the `_ID` as canonical positive decimal within a signed 64-bit integer, each part strictly percent-encoded so a colon only separates parts (`LibraryIdentity`). MediaStore ids repeat across volumes and are reassigned when a volume's version changes, so there is no bare-`_ID` or made-up-version form. Text is parsed with the platform given explicitly (an iOS identifier is never read as the tuple, even if it starts with `a1:`), and only the exact canonical spelling is accepted. A volume that is not listed is unavailable: its rows are kept and skipped, never marked missing. A volume whose current version differs from an identity's is stale: that version's namespace is abandoned, also when the version changes during a scan, and the content step opens an item only through its own volume's content URI and only while the identity is current. Resources: the original photo, the paired video of a Live Photo (`IMG_1234.MOV` next to `IMG_1234.HEIC`), the original video; RAW+JPEG pairs back up both. Edited assets back up the current rendition; an asset edited after it was backed up is uploaded again as a new file named `<stem> (edited <yyyy-mm-dd>).<ext>`, keeping the original file.
2. **Hash.** Stream the resource from the platform (iOS `PHAssetResourceManager` with `isNetworkAccessAllowed` only when the network policy allows it, for iCloud-optimised libraries; Android `ContentResolver`) into a BLAKE3 hasher and a temp file in the app's cache directory (needed anyway for background transfer). Android needs `ACCESS_MEDIA_LOCATION` and `MediaStore.setRequireOriginal` so EXIF GPS is not redacted.
3. **Dedupe.** Batch up to 1,000 hashes to `POST /api/v1/blobs/check`. `present` means the account already references or claims that content: no bytes are sent, and the claim from the check is used for linking. Absent → upload.
4. **Upload.** Create with an empty body, `Upload-Length`, `Stube-Blake3` (BLAKE3 only, reconciliation F13; no SHA-256 `Repr-Digest`) and a stored `Idempotency-Key`; then one `PATCH` from offset with `Upload-Complete: ?1` whose body is the rest of the temp file (one request per remaining file keeps background wake-ups to a minimum; resumption uses HEAD). The upload URL and key are stored in the ledger before the request, so a retry after a crash resumes the same upload.
5. **Link.** `POST /api/files/v1/files {parent: <root_folder_id>, name: <original name>, blob: <blake3>, modified_at, on_conflict: "fail"}` creates the Files entry from the claim in the device folder `Photos/<device name>` (flat, as the brief and Files state; reconciliation F31). On 409 `urn:stube:problem:files:name-conflict` the app reads the `existing` sibling: the same `blake3` means this content is already there (a reinstall or a lost response), so the existing file is recorded; a different `blake3` repeats the request with `on_conflict: "rename"`, which appends ` (n)`. Mark `done` with the file id.
6. **Cleanup.** Delete the temp file.

Reinstall: the ledger is gone, but the device folder still exists. On sign-in the person picks "Continue backup of <device name>" (devices are the subfolders of `Photos` in the account's home space) or a new name; the app lists the chosen folder with each file's `blake3` (Files listing, reconciliation F32) and marks local assets whose hash is present as `done` while scanning, without uploading.

Folder setup: `POST /api/files/v1/folders {space: "home", path: "Photos/<device name>", ensure: true}` returns the folder (existing or new); its id is stored as `root_folder_id`.

Device name: the platform's device name (iOS returns only the model name, such as "iPhone", without a special entitlement, so the person is asked to confirm or edit it at onboarding). The folder is tracked by `root_folder_id`; renaming the device later renames the folder (Files rename by id) instead of starting a new one. If the folder was deleted on the server (404), backup pauses with "Backup folder was deleted" and offers to recreate it, which re-uploads everything.

Concurrency: one engine run at a time per device, guarded by the same kind of file lock as D3 (`backup.lock`); 2 concurrent transfers by default (1 on cellular).

Retries: network errors and 5xx retry with exponential backoff (1 s base, factor 2, jitter, cap 15 min) without counting toward the item limit; `Retry-After` on 429 or 503 is honoured. Item-level failures (digest mismatch twice, platform read errors, `payload-too-large`) count attempts; after 3 the item is `failed` with its problem and retried only on the next manual "Retry failed".

### D7. Policies and scheduling: Android

Policies (settings, per device, defaults in bold): network **Wi-Fi only** / Wi-Fi and cellular for photos / Wi-Fi and cellular for photos and videos; **pause on battery saver**; only while charging (off); include videos (**on**); back up from (all time / **from setup date**, chosen at onboarding with the count shown). A metered Wi-Fi network counts as cellular; roaming never uploads.

- Periodic: WorkManager `PeriodicWorkRequest` every 60 minutes (minimum 15) with constraints from the policy (`NetworkType.UNMETERED` or `CONNECTED`, `requiresBatteryNotLow`, `requiresCharging`), exponential backoff.
- New media: a WorkManager content-URI trigger on `MediaStore.Images.Media.EXTERNAL_CONTENT_URI` and `Video` (`addContentUriTrigger`, 30 s update delay) enqueues a one-time run.
- User-initiated: "Back up now" and the first backup after onboarding run as a user-initiated data transfer job (`JobInfo.Builder.setUserInitiated(true)`, Android 14+, `RUN_USER_INITIATED_JOBS`) with a progress notification; on Android 10 to 13 as an expedited WorkManager job promoted to a foreground service of type `dataSync`. Play requires the foreground service type declaration and video justification; Android 15 limits `dataSync` services to 6 h per 24 h, which user-initiated jobs avoid.
- Permissions: `READ_MEDIA_IMAGES` and `READ_MEDIA_VIDEO` (Android 13+), `READ_EXTERNAL_STORAGE` before; partial access (`READ_MEDIA_VISUAL_USER_SELECTED`, Android 14+) backs up only the selected items and shows "Backing up N selected items; allow all photos to back up everything". `ACCESS_MEDIA_LOCATION` is requested with an explanation. Play's Photo and Video Permissions policy allows broad media access for apps whose core function is backup; the Play Console declaration states that.
- Each run stops cleanly when WorkManager signals stop (`onStopped`): the current transfer is abandoned, its offset is recovered through HEAD next time.

### D8. Policies and scheduling: iOS

- Uploads: background `URLSession` (`background_downloader`, which wraps it) so transfers continue while the app is suspended or terminated. Each upload request is a file-backed upload task (required for background sessions) built from the temp file from the stored offset. When a task finishes, iOS relaunches the app in the background; the engine records the result and enqueues the next item. iOS delays relaunches of apps that the person rarely opens, so the queue drains over hours, not minutes; the UI says so.
- Discovery of new items: `BGAppRefreshTask` (identifier `dev.stube.photos.refresh`, earliest begin 1 h) scans and hashes up to 30 s of work, then hands uploads to the background session. `BGProcessingTask` (`dev.stube.photos.backup`, `requiresNetworkConnectivity = true`, `requiresExternalPower` per policy) runs long hashing and iCloud downloads overnight while charging. Every opportunity also runs on foreground and on the photo library change observer while the app is in the foreground.
- "Back up now" and the first backup: `BGContinuedProcessingTask` (iOS 26+) with the system progress UI, which may continue after the person leaves the app; on iOS 17 to 25, the run continues in the foreground and then through the background session.
- Policies: `allowsCellularAccess`, `allowsExpensiveNetworkAccess` and `allowsConstrainedNetworkAccess` (Low Data Mode) on the session configuration mirror the network policy; Low Power Mode pauses non-user-initiated runs; "only while charging" uses `requiresExternalPower` and checks `UIDevice.batteryState` before starting a run.
- Permissions: full or limited PhotoKit access. Limited access backs up only the selected items and shows the same message as Android. `NSPhotoLibraryUsageDescription` explains backup.
- No silent push, no background location, no audio session tricks: the app uses only the background APIs designed for this (App Store guideline 2.5.4).

### D9. Module hosting in the General app

`NativeModule` (Dart, `stube_module`) is the Dart twin of the web contract (client-architecture D3, web contract `1.0.0`). A native module gets the same members with Dart types:

```dart
abstract interface class NativeModule {
  String get id;                            // module id, e.g. "photos"
  String get contract;                      // web contract range the module was written for, e.g. "^1"
  Widget build(BuildContext context, NativeModuleContext ctx);
}
abstract interface class NativeModuleContext {
  String get contractVersion;               // "1.0.0", a string as on the web
  ModuleInfo get module;                    // id, version
  String get basePath;                      // "/app/photos"
  SessionInfo get session;                  // accountId, householdId, role, displayName, locale, timeZone, scopes
  StubeApi get api;                         // authenticated stube_api client for this household
  ThemeState get theme;                     // scheme, contrast, reducedMotion, changes
  EventAccess get events;                   // subscribe(collections) -> Stream<StateChange>
  ObjectAccess get objects;                 // open(idOrRef, {mime}), resolve(ids)
  DragAndDrop get dnd;                      // offer(payload) -> "Send to…"; draggable/dropTarget unsupported
  BackgroundControl get background;         // start(surfaceId, input), stop(surfaceId), running(surfaceId)
  void progress(String taskId, TaskProgress? state); // {label, done, total?}; null ends the task
  void toast(String message, {ToastOptions? opts});
  Future<void> openModule(String moduleId, {String? path});
  Future<void> get disposed;                // completes when this mount ends (the web `signal`)
  WindowHandle get window;                  // id, presentation = fullscreen, setTitle, setBadge, close, onBeforeClose
  ModuleRoute get route;                    // module-relative path and query
  Stream<ModuleRoute> get routeChanges;
  void navigate(String path, {bool replace = false});   // module-relative
  Intent? get intent;                       // open {objects} | share {objects?, files?}
}
```

Selection: the General app compiles in `stube_photos` (and later other packages) through a static list `nativeModules`. For each enabled module: a compiled-in `NativeModule` whose `contract` admits the server's web contract version is used; else the web bundle from the UI manifest; else the module is listed as "Open in browser".

`ModuleWebView` (web bundle path):

1. Session: the app calls `POST /bff/handoff` with its bearer token (client-architecture's "Webview session handoff", reconciliation F5) and receives a code that lives at most 60 s, is single use and is stored hashed. The webview loads `<public_url>/bff/handoff?code=…&return_to=<same-origin path>`; the server exchanges it for a new `stube-web` token family linked to the app's `sid` and sets `__Host-stube_web` in the webview's own cookie store. The app's refresh token is never shared with the web session, so the two never race on rotation; revoking the app's family cascades to the linked web family. JavaScript never sees a token. Sign-out also clears the webview cookie store.
2. Host page: an app-bundled HTML page (asset of `stube_module`, plain ES modules, no build step) loaded with base URL `<public_url>/` (`loadHtmlString` / `loadDataWithBaseURL`), so the page is same-origin with the API and the cookie applies. It reads `GET /api/v1/ui/manifest` (which carries the import map), installs the import map, imports the module's bundle and calls `mount(el, ctx)`, or a `backgrounds` entry for a background surface.
3. CSP: because a page loaded from a string gets no response headers, the host page carries a `<meta http-equiv="Content-Security-Policy">` equal to the shell's `index.html` policy, except that `script-src` lists the SHA-256 hashes of the host page's two inline scripts (import map and bridge bootstrap) instead of the shell's import-map hash; `frame-ancestors`, which a meta policy ignores, is dropped. A test checks that the meta policy equals the shell's header after that substitution, and an integration test checks that the gateway's CSRF rule (`Sec-Fetch-Site`/`Origin`) accepts the page's same-origin requests on both platforms.
4. Bridge: `ctx` implements every `ModuleContext` and `BackgroundContext` member of the web contract the bundle declares. `contractVersion`, `module`, `basePath`, `session` and `route` are set at mount; `api.fetch` and `api.client()` use same-origin `fetch` with the cookie and the shell's CSRF header; `theme`, `events.subscribe`, `objects.open`/`resolve`, `background.*`, `progress`, `toast`, `openModule`, `navigate`, `onRouteChange`, `intent`, and the `window` members go through a `JavaScriptChannel` named `StubeBridge` as JSON messages `{id, method, args}` answered by `window.__stubeBridgeReply(id, result|error)`. `window.presentation` is `"fullscreen"`, `window.state` is `"maximized"`, `focus()` is a no-op, `close()` pops the module, `onBeforeClose` runs before the app leaves it. `events.subscribe` is fed from the app's single `EventStream`, so the webview opens no second SSE connection. `ctx.signal` aborts when the module is unmounted. `progress(taskId, state)` (Files reports every upload through it) shows one native progress row per (module, task id) above the navigation, with the label and a bar (indeterminate when `total` is null); the row outlives leaving the module, as module scope does in the kept webview, and disappears on `progress(taskId, null)` or when that webview is disposed. `dnd.offer(payload)` opens a native "Send to…" sheet listing the enabled modules whose bundles accept every item's type and delivers the payload to the chosen module's drop target once it mounts; `dnd.draggable` and `dnd.dropTarget` are the only members answered with "unsupported" (one module is visible at a time), as the web contract allows. Theme values come from `stube_ui` tokens so native chrome and web content match; dark-mode changes are pushed. Background surfaces (the music mini-player) run in their own webview that stays alive while the surface runs, one at a time.
5. Isolation: the webview allows navigation only to `<public_url>`; other origins open in the platform browser; `/login`, `/oauth/*`, `/account/*` and `/bff/login` open in the platform browser (D2). File inputs use the platform picker. Camera, microphone and location requests from a module are denied unless the person grants them for that module in a per-module prompt (guideline 4.7.3). No native API beyond the `ModuleContext` members is exposed (4.7.2).
6. Contract check: the manifest entry's contract range is compared with the bridge's version; a range the bridge does not satisfy shows "This module needs a newer app" with "Open in browser".

### D10. General app navigation, module index and deep links

- Navigation: `GET /api/v1/household/modules` (cached, refreshed on foreground and on `dev.stube.core.module.*` state events) gives enabled modules with `surface`. Modules with `surface.nav` become destinations: a bottom navigation bar with the existing "More" overflow when compact and a navigation rail when wide, using the current window width (D18), ordered by name, as the web shell orders them. Icons come from the `stube_ui` icon set by name; an unknown name falls back to a generic module icon.
- Module index (guideline 4.7.4): "Modules" lists every enabled module with name, icon, version, how it runs (native or web), and its deep-link base, and is reachable from Settings.
- URL scheme (reconciliation F6): `ClientSurface.routes` are module-qualified (`/photos/asset/{id}`), an `ObjectSummary.deep_link` is the route itself, and the canonical web URL is `<public_url>/app<deep_link>` (`https://home.example.org/app/photos/asset/stube:photos:asset:0190…`). Inside a module, `ctx.route` and `navigate` are module-relative (`/asset/{id}`); the app strips and adds the `/app/<module>` prefix. The app accepts a web URL in three forms: (a) universal links / App Links for builds whose app-link domain is the instance's own domain (self-built apps, or the project's instance), with identity's association files listing `/app/*` for the General app (amendment A2, group 23); (b) the private-use scheme `dev.stube.general:/open?url=<percent-encoded web URL>`, for links that other tools build; (c) web URLs pasted by the person or shared to the app. Store builds cannot pre-declare a self-hosted family's domain, so (b) and (c) are the default path.
- Resolution: origin → signed-in server account (else offer to add the server); path must start with `/app/`; the rest → the module whose route pattern matches (most specific first); `/app/system/…` and unknown paths open in the platform browser. The module receives the module-relative route. A route naming a global id that the household cannot see renders the module's own not-found state (the module's API answers 404 `not-found`).
- Share targets (Android): `ACTION_SEND` / `ACTION_SEND_MULTIPLE` intents with MIME types from the union of `surface.share_targets`; the app shows the matching modules and opens the chosen route with the shared items as `ctx.intent = {kind: "share", files}`, the same intent the web shell uses for files dropped from the operating system. Files go through the resumable upload client before the module sees them as upload claims.

### D11. Photos library UI (`stube_photos`)

- Timeline: month sections from the photos module's timeline buckets (`GET /timeline/buckets`, `/{key}`), with ThumbHash placeholders, virtualised grid (`SliverGrid` with fixed extents per section), pinch to choose density (3, 5, or 7 columns where they fit, see D18), thumbnails from the `thumb` rendition with `ETag` caching in `media_cache`. Synced through `SyncEngine`'s `BucketEtagTarget` (D5).
- Viewer: horizontal pager, pinch zoom, `preview` rendition first then original on zoom beyond 2×, video playback from the streaming endpoint with HTTP Range (`video_player`), info sheet (date, camera, location text, album membership, the backing file's path in Files through object resolution).
- Albums: the signed-in Photos app lists only the current account's owner albums through the shipped Photos 13.1d `GET /albums?filter=owned` route and the generated paginated Dart `PhotosApi.listAlbums`/`listAlbumsAll` methods. The independent list order requires these capabilities plus the shipped signed-in account context (#754) and account-switch path (#756), using the existing `AccountSessions` APIs; it does not require the completion of whole Photos group 20 or mobile-apps group 35 and does not wait on mobile-apps groups 10–34. Account switches clear loaded pages and cursors before loading the new account. The empty state remains usable without a create affordance until creation ships. Owner album contents are a separate first useful browse surface in mobile-apps group 37, gated on shipped owner-list task 36.1 (#764), Photos 13.2a, and the generated `PhotosApi.listAlbumAssets` and `getAssetThumbnail` methods. Contents and thumbnails use the existing account-bound SDK path, so the server's owner-only authorization remains authoritative across clients and surfaces; album or session changes clear visible content and cursors before the next request, and late responses cannot restore prior data. Create, rename, add and remove assets (multi-select from the timeline), and delete remain in group 21 under its existing gates; mutations use `Idempotency-Key` (the generated client sends it).
- Owner album still preview is a separate capability-level group 38, gated on shipped group 37.1 (#769). It uses the same `preview` rendition and current `thumb_v` URL semantics as the web client's `previewUrl`, fetched through the active account-bound `stube_core` and generated `PhotosApi.getAssetThumbnail` so the existing server authorization remains authoritative. It displays one deliberately selected still and returns to the retained album contents on Back. Preview bytes and decoded image-cache entries are limited to that selection lifetime; leaving, denial, or changing the selection/session invalidates them. A denied asset is quarantined from the retained album contents while siblings and cursor stay intact; `derivative-unavailable` remains retryable and does not quarantine the asset. A response body completing after Back cannot render or announce. This does not relax group 20's gates or implement its full viewer: adjacent navigation, zoom, originals, motion playback, sharing, info, and Files remain out of scope.
- Search: the core search endpoint filtered to `photos/asset` (semantic results appear when photo-intelligence provides the space).
- Share: (1) create a share link with `POST /api/v1/share-links` on the album, or on a single asset with Photos' asset link sharing (`viewer` with `core/link` on `photos/asset`, location stripped as for album links; reconciliation F19), and pass the returned `url` (token in the fragment) to the system share sheet; (2) "Send copy" downloads the original (or preview, chosen by the person) to a temp file and opens the system share sheet with it.
- Backup state on items: thumbnails of assets whose backing file is in the local ledger show a "from this phone" marker; local assets not yet backed up appear in a "Not backed up" filter of the Photos app (not in the General app).

### D12. Design system (`stube_ui`)

- Tokens: `stube_ui` depends on client-architecture's generated pure-Dart package `clients/packages/stube_tokens` (`lib/src/tokens.g.dart`: `int` ARGB colours, `double` dimensions, `Duration`, cubic control points, per theme; reconciliation F23). `stube_ui` maps roles to `ThemeData` (`ColorScheme` from colour roles, `TextTheme` from the type scale) and exposes everything else through a `ThemeExtension<StubeTokens>` (spacing, radius, elevation, motion durations and curves, media grid gaps).
- Components (first set): `StubeScaffold` (adaptive bottom bar / rail), `StubeMediaGrid` (sectioned, virtualised, selection), `StubeEmptyState`, `StubeLoading`, `StubeOfflineBanner`, `StubeProblemView` (keyed by problem `type`, showing `title` and `detail`), `StubeProgressRow`, `StubeSheet`, `StubeSettingsTile` set (switch, choice, info). Every interactive widget has a semantics label, minimum 48×48 dp touch targets, and respects text scaling up to 200%, reduce motion and high contrast.
- Icons: `stube_tokens`' `icons.g.dart` (name → SVG source) rendered with `flutter_svg` through `StubeIcon(name)`, used for `NavEntry.icon` and in-app icons; unknown names fall back to a generic module icon.

### D13. App Store and Play constraints

| rule                             | what it requires                                                                                                                                                                                                                                          | how the apps comply                                                                                                                                                                                                                       |
| -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Apple 4.7 (HTML5 mini apps)      | software not embedded in the binary must be HTML5/JS in WebKit; 4.7.2 no native API access beyond what is approved; 4.7.3 no sharing data or permissions without consent; 4.7.4 an index of the software offered; 4.7.5 age-restricted content identified | bundles run only in WKWebView; bridge exposes only `ModuleContext` (D9.3); per-module permission prompts (D9.4); module index screen (D10); modules come from the person's own server, are first-party in the MVP, and offer no purchases |
| Apple 2.5.2                      | no downloaded code that changes the app's features                                                                                                                                                                                                        | only 4.7-compliant HTML5 modules are downloaded; native packages are compiled in                                                                                                                                                          |
| Apple 2.5.4                      | background modes only for their intended purpose                                                                                                                                                                                                          | background `URLSession`, `BGTaskScheduler` and `BGContinuedProcessingTask` only; `UIBackgroundModes` limited to `fetch` and `processing`                                                                                                  |
| Apple 5.1.1                      | purpose strings, privacy manifest, account deletion                                                                                                                                                                                                       | purpose strings for photo library; `PrivacyInfo.xcprivacy` with required-reason APIs (file timestamps, user defaults, disk space); account deletion links to the server's account page (identity's `/account/security`)                   |
| Apple 2.1                        | reviewers can use the app                                                                                                                                                                                                                                 | review notes with a demo server and account, written in `clients/apps/*/STORE.md` for whoever submits a release (store release itself is a non-goal of the MVP) |
| Play Photo and Video Permissions | broad media access only for apps whose core use needs it                                                                                                                                                                                                  | Photos app declares backup as core functionality; General app does not request media permissions (uses the system photo picker for uploads)                                                                                               |
| Play foreground service types    | declare type and justification                                                                                                                                                                                                                            | `dataSync` only on Android 10 to 13 fallback (D7)                                                                                                                                                                                         |
| Play Device and Network Abuse    | no code downloaded outside Play, except JavaScript in a webview                                                                                                                                                                                           | module bundles run only in the webview                                                                                                                                                                                                    |
| Play Data safety                 | declare collected data                                                                                                                                                                                                                                    | both apps send data only to the person's own server; no analytics, no crash reporting SDK                                                                                                                                                 |

### D14. Testing

- Unit tests (`dart test`): `stube_core` auth (PKCE, state, `iss`, ID token validation, refresh lock across isolates with `Isolate.spawn`), sync engine (against a fake server implementing `/changes` semantics including 410), backup planner and ledger, policy evaluation.
- Widget tests (`flutter test`): every screen in each state (empty, loading, populated, offline, problem), with fakes for `stube_api` and `stube_core` services; semantics checks (`meetsGuideline(androidTapTargetGuideline)`, `labeledTapTargetGuideline`, `textContrastGuideline`).
- Golden tests: `stube_ui` components in light and dark at text scale 1.0 and 2.0, run only on Linux CI to keep font rendering stable.
- Bridge tests: the host page is tested in a headless browser through `dart test -p chrome` against a fake `StubeBridge` channel, and in the integration suites through a fixture module bundle served by the throwaway server.
- Integration tests (`integration_test`) on the iOS Simulator (macOS runner) and Android Emulator (Linux runner with KVM): a throwaway Stube server started like the `verify` skill does (isolated ports, data dir and database), test accounts created through the CLI; the photo library seeded with `xcrun simctl addmedia` and `adb push` plus a MediaStore scan. Sign-in in tests uses a test-only `BrowserAuthenticator` that drives the server's password + TOTP form over HTTP, because the system browser cannot be scripted from `integration_test`; one manual checklist item covers the real browser and passkeys on devices.
- Use the iPad and iPhone acceptance matrix in D18 for adaptive layout. Width fixtures exercise reflow deterministically, and simulator runs exercise the real app and hosted webviews.
- Background scheduling cannot be triggered reliably in CI: the engine's entry points are invoked directly in integration tests, WorkManager is tested with `WorkManagerTestInitHelper` in an Android instrumented test, and iOS `BGTaskScheduler` registration is checked by a launch test plus the manual `_simulateLaunchForTaskWithIdentifier` checklist step.

### D15. SDK surface and contract versions

- Dart SDK packages: `stube_core` gains APIs (additive); `stube_ui`, `stube_module` and `stube_photos` are new. Nothing existing in `stube_core` is removed.
- Web module contract: unchanged. The bridge implements every member of web contract `1.0.0` (`contractVersion` is the string `"1.0.0"`) and checks each bundle's `contract` range; a bundle it cannot satisfy is shown as "needs a newer app" (D9.6). `NativeModuleContext` mirrors the same members, so its version follows the web contract.
- `stube_tokens` (client-architecture) is a new dependency of `stube_ui`, not an SDK change of this change.
- `Module` trait and `ModuleCtx`: unchanged, so no WIT impact.
- OpenAPI: this change adds no operation. Amendments A1 and A2 change identity's seeded client and well-known files, which are outside `/api` and the OpenAPI document; the handoff (A3) is client-architecture's.

### D16. Owned data, events and portability

- Server schema and tables: none. CloudEvents emitted: none directly; Files and Photos emit theirs for the backed-up files (`dev.stube.files.file.created`, then photos' asset events). Consumed through the SSE stream: `state` messages for `files/*`, `photos/*` and module-list changes; no CloudEvents opt-in.
- On the phone: the two SQLite databases (D5, D6), the media cache, temp files during backup, and the keystore entry. All are caches or rebuildable from the server except the keystore entry, which is re-created by signing in.
- On the server: backed-up photos and videos land as ordinary Files entries, byte-identical to the originals (HEIC, JPEG, DNG, MOV, MP4 as the phone stores them) with their original names, in the device folder `Photos/<device name>`. They stay readable without Stube and leave the server through the Files export. No sidecar or proprietary metadata is written by the app; EXIF and XMP stay inside the files.

### D17. Problem handling

| problem `type`                                                               | status | client behaviour                                                                                                                         |
| ---------------------------------------------------------------------------- | ------ | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `urn:stube:problem:unauthenticated`                                          | 401    | refresh once (D3), retry; second 401 → signed out                                                                                        |
| `urn:stube:problem:step-up-required`                                         | 401    | browser flow with `max_age=0`                                                                                                            |
| `urn:stube:problem:forbidden`                                                | 403    | `StubeProblemView` "No access"; backup pauses with reason `access`                                                                       |
| `urn:stube:problem:household-required`                                       | 403    | bug guard: re-run sign-in                                                                                                                |
| `urn:stube:problem:not-found`                                                | 404    | object removed locally; backup folder 404 → pause (D6)                                                                                   |
| `urn:stube:problem:conflict`                                                 | 409    | backoff and retry (upload append in flight)                                                                                              |
| `https://iana.org/assignments/http-problem-types#mismatching-upload-offset`  | 409    | HEAD, resume from `expected-offset`                                                                                                      |
| `urn:stube:problem:blobs:upload-completed`                                   | 409    | HEAD; complete → link                                                                                                                    |
| `https://iana.org/assignments/http-problem-types#inconsistent-upload-length` | 400    | discard upload, re-hash, start a new one                                                                                                 |
| `urn:stube:problem:blobs:digest-mismatch`                                    | 400    | re-hash and restart once; second time `failed`                                                                                           |
| `urn:stube:problem:validation`                                               | 400    | item `failed` with `detail`                                                                                                              |
| `urn:stube:problem:cannot-calculate-changes`                                 | 410    | full resync (D5)                                                                                                                         |
| `urn:stube:problem:precondition-failed`                                      | 412    | reload the object and show "Changed elsewhere"                                                                                           |
| `urn:stube:problem:payload-too-large`                                        | 413    | item `skipped` with the server's limit                                                                                                   |
| `urn:stube:problem:idempotency-key-reused`                                   | 422    | new key, logged as a client bug, retry once                                                                                              |
| `urn:stube:problem:rate-limited`                                             | 429    | wait `Retry-After`                                                                                                                       |
| `urn:stube:problem:insufficient-storage`                                     | 507    | backup pauses; message names the `scope` (`account`, `household`, `instance`); resumes when a check after 6 h or a manual retry succeeds |
| `urn:stube:problem:not-ready`                                                | 503    | wait `Retry-After`                                                                                                                       |
| `urn:stube:problem:internal`                                                 | 500    | backoff; show `trace_id` in the error detail for support                                                                                 |
| any other type                                                               | any    | `StubeProblemView` with `title` and `detail`                                                                                             |

### D18. iPad layouts and acceptance

General and Photos already set `TARGETED_DEVICE_FAMILY = "1,2"` for Debug, Release, and Profile, target iOS 17.4 or later, and declare all four iPad orientations. This makes them eligible to run on iPad. Current Ubuntu CI uses Flutter 3.50.1 and does not run iOS simulators. [Fastlane PR #419](https://github.com/cedricziel/stube/pull/419) uses macOS, Xcode 27, and Flutter 3.50.1 for signed archives. UI acceptance requires a separate simulator job.

Use the current app window width and `StubeTokens.breakpointCompact` for the shared navigation bar or rail. Measure the content area after navigation and safe areas for split panes. Native views use Flutter constraints and hosted bundles use their webview viewport. The same iPad can show either layout in Split View on supported versions or in a resizable window. Keep route, back stack, collection state, and focus identity above the layout choice. Resize the existing webview in place and keep the Music background surface mounted. Reparenting content must not trigger sign-in, navigation, mutations, or playback changes. [Apple resizable scenes](https://developer.apple.com/documentation/technotes/tn3192-migrating-your-app-from-the-deprecated-uirequiresfullscreen-key) · [Flutter adaptive layout](https://docs.flutter.dev/ui/adaptive-responsive/general)

| Workflow | Compact window | Wide window | State retained across resize |
| --- | --- | --- | --- |
| Files in General | Navigate spaces, folder contents, and details one at a time. Use an action sheet for file operations. | Keep breadcrumbs and folder contents visible with the selected file's details when both fit. Offer space navigation and the same actions from the browser. | Folder and back history, scroll anchor, selected IDs, open details, and upload progress. |
| Photos in either app | Use the timeline grid, push the viewer, and show metadata in a sheet. | Fit more tiles in the grid and show the viewer beside the grid when both fit. Offer the same info action in the viewer. | Timeline anchor, selected IDs, viewed asset, zoom, and video position. |
| Music in General | Browse albums and tracks. Use the mini-player to open Now Playing and the queue. | Browse album and track details with Now Playing and its queue available alongside the library when space permits. | Library route, current track, elapsed position, play state, queue order, and the same playback session. |

Keep Files folder creation, upload, download, rename, move, and trash on the existing bundle actions and server checks. Use the same Photos grid and viewer in both apps. Keep Files and Photos selection keyed by authorized global IDs. On household change or access loss, discard affected selection and details, and stop showing stale Music metadata for that scope. Resize only changes presentation. It needs no new storage format, API, bridge member, or event.

Use shared tokens and components for focus and touch affordances. Tab traverses visible landmarks and controls, arrows navigate focused collections, Enter or Space activates the focused control, and Escape dismisses the active sheet or modal and returns focus. If a focused control moves during resize, restore its logical focus or focus the corresponding visible control. Pointer hover, scrolling, and secondary click supplement touch and keyboard. Keep visible action buttons so no operation depends on hover or a gesture. VoiceOver announces selected state and count, viewer labels, and track changes. Retain the existing target, contrast, text scaling, and reduced-motion requirements. [Flutter input and accessibility](https://docs.flutter.dev/ui/adaptive-responsive/input)

The unsigned simulator suite uses a disposable household with visible and denied files, photos, and albums. Run General and Photos on an iPad in compact and wide layouts. Resize across the breakpoint in both directions while a detail or viewer is open and while Music is playing. Run the same compact workflows on iPhone as a regression check. Record the simulator model, iPadOS or iOS runtime, and app SHA. Test OS Split View or window resizing on a supported iPadOS simulator. Record a manual iPad check for system interactions the runner cannot drive, including VoiceOver and pointer checks.

The mobile CI owner uses existing General and Photos targets for the unsigned matrix. The Music owner adds the separate Music app to the same matrix when its native target and shared playback session are available. [CarPlay PR #422](https://github.com/cedricziel/stube/pull/422) plans that app separately. The Fastlane owner retains responsibility for signed archives. Simulator jobs use the pinned toolchain and require no match credentials, signing changes, or CarPlay entitlement. The current matrix can land before the dedicated Music target.

## Amends

This change implements A1 and A2 itself, in task groups that change `stube-identity` (identity owns the client registry and the association files on `origin/main`); it edits no other change's folder.

- **A1 (identity, oidc-provider "Preregistered first-party clients" and "App-link association files").** Seed `stube-app` with the claimed per-app redirects `https://<app-link domain>/oauth/app-callback/photos` and `…/general` next to the existing ones; let `[identity.app_links]` name several apps (one entry per app: Android package with signing fingerprints, iOS team and bundle id, and its callback path), and list each app only for its own path in the Apple association file (Android binds the path through each app's intent filter; `assetlinks.json` lists both packages for the host). No private-use redirect is added for the store apps. `instance:admin` stays refused for `stube-app` on every redirect. Group 6.
- **A2 (identity, "App-link association files"; optional).** When `[identity.app_links]` sets `deep_links = true`, the Apple association file also lists `/app/*` for the General app's entry and the Android file is unchanged (Android paths live in the app's intent filter). This is meaningful only when the app-link domain is the instance's own domain (self-built apps, or the project's instance). Absent or `false`, the files are unchanged. Group 23.
- **A3 (client-architecture, browser sessions).** The webview session handoff is client-architecture's group "Webview session handoff" (reconciliation F5): `POST /bff/handoff` (bearer, `stube-app` only, scope `core:read`) mints a code (≤ 60 s, single use, hashed at rest, bound to account, household and the caller's `sid`); `GET /bff/handoff?code&return_to` exchanges it for a new `stube-web` family linked to the parent `sid`, sets `__Host-stube_web` and redirects only to validated same-origin paths. This change only calls it.

## Cross-change needs

Resolved by the MVP reconciliation and cited with `Requires:` lines in tasks.md:

- **files:** `POST /folders {space: "home", path, ensure: true}`; `POST /files {parent, name, blob, on_conflict}` with 409 `files:name-conflict` carrying `existing`; rename by id; `blake3` on file items in listings and stat (reconciliation F32).
- **photos:** timeline buckets with per-viewer ETags and `304`; albums with ETag revalidation; renditions with `?v=` immutable caching and ThumbHash; `GET /assets/{id}` with `source.file`; originals and Live Photo motion with Range; `GET /api/photos/v1/status` for "Processing on the server" counts; asset link sharing (reconciliation F19).
- **client-architecture:** web contract `1.0.0` and `@stube/sdk` declarations; `GET /api/v1/ui/manifest` with the import map; CSRF rule; webview session handoff; `/app/<module>/<route>` deep links (F6); `stube_tokens` with tokens and icons (F23).
- **authorization (core):** `POST /api/v1/share-links` returns the link `url`.

Still open, no `Requires:` possible:

- **distribution, N-D1:** documentation and TrueNAS defaults that give the server a publicly trusted HTTPS certificate, since the apps and passkeys require HTTPS. Distribution documents a reverse proxy; the apps show "This server needs HTTPS" otherwise.

Dropped from the MVP (reconciliation F29): "Open in app" from the web shell, the server URL QR code, and household ordering of navigation entries.

## Risks / Trade-offs

- [iOS delays background relaunches for rarely opened apps, so backup can lag by hours] → one request per remaining file, `BGProcessingTask` overnight while charging, `BGContinuedProcessingTask` for explicit runs, and an honest "Last backed up" time and queue size on the home screen.
- [Strict refresh rotation logs out a phone when a rotation response is lost] → file lock and fsync before use (D3); backup pauses visibly with "Sign in again" instead of failing silently; revisit with identity if field reports show it.
- [Two isolates hold the lock while the OS kills one] → OS file locks are released by the kernel when the process dies; the lock covers only the token request (bounded by a 30 s timeout).
- [Hashing large libraries on the phone is slow and uses battery] → hashing happens once per asset and resource; pure-Dart BLAKE3 from blob-storage's client is measured in group 12 (goal: 100 MB in under 3 s on a mid-range 2023 phone); if it misses, an FFI binding of the BLAKE3 C implementation replaces it behind the same interface.
- [Temp copies double storage for large videos during upload] → one file at a time per transfer slot, skipped when free space is below 2× the file size plus 1 GiB, with a "Not enough space on this phone" item state.
- [Webview bridge drifts from the web `ModuleContext`] → the bridge's member list is generated from client-architecture's TypeScript declaration in a test (`bridge_covers_module_context_members`), so a new member fails CI until it is implemented or marked unsupported.
- [Background audio in a webview is unreliable on iOS] → require playback continuity across in-app navigation and resize while General is active. The dedicated Music app owns native playback and background audio.
- [Guideline 4.7 interpretation by App Review] → modules are first-party, served by the person's own server, with no purchases, and the index screen exists; if review still objects, the fallback is opening web modules in `SFSafariViewController` and keeping only native modules in-app, which needs no other change.
- [Universal links are impossible for arbitrary self-hosted domains in store builds] → private-use scheme and pasted or shared URLs; app links on the instance's own domain for self-builders (A2).
- [Strict CSP equality between the host page and the shell drifts when the shell's policy changes] → the host page's policy is generated from the shell's header in a test (D9.3), so a change fails CI until the host page follows.
- [CI cost of simulator and emulator jobs] → integration jobs run on pull requests touching `clients/` and nightly, not on every server-only change.

## Migration Plan

- No server schema changes. Clients have no previous version: the first release creates the local databases at schema version 1.
- Later local schema changes use drift migrations, forward-only; an unknown newer schema is deleted and rebuilt (D5), the backup ledger is rebuilt from the Files listing with `blake3` (D6).
- `stube_core` API additions are additive; the existing `ServerInfo` callers (core-foundation group 13) keep working.
- Rollback: an app release cannot be rolled back on installed phones (stores only move forward); a bad release is fixed by a new release, and server-side state written by the apps (Files entries, albums) is ordinary module data that the web desktop can correct.

## Open Questions

- Whether App Review accepts webview-hosted module bundles from a self-hosted server under 4.7 without a per-module listing in App Store Connect; answered only by submitting.
- Whether `background_downloader`'s iOS upload tasks support `PATCH` with custom headers on every iOS version in range; group 13 starts with a spike test, and the fallback is a small Swift plugin around `URLSession` upload tasks.

# Design: mobile-apps

## Context

`clients/` is a Dart pub workspace with one package, `stube_core`, that parses `/.well-known/stube`. The core changes add the server pieces the apps use, and several of their task groups already put code into `stube_core`:

- core-foundation group 13 extends `ServerInfo`; groups 17 and 19 add `GET /api/v1/household/modules` (with `ClientSurface`) and `POST /api/v1/objects/resolve`.
- api-gateway groups 14 to 17 generate `stube_api` from `server/openapi.json` (typed `StubeProblem`, `Idempotency-Key` reuse on retry, page streams, `ifMatch`) and make `stube_core` read discovery through it; group 12 adds JMAP-style `/changes` with `cannot-calculate-changes` (410).
- identity preregisters the public client `stube-app` with redirect `dev.stube.app:/oauth/callback`, requires PKCE S256 and `resource`, sends `iss` in responses, rotates refresh tokens with strict reuse detection (no grace period), and switches households by token exchange of the refresh token with `household=<global id>`. Its design notes that `stube_core` must serialise refreshes and store the new token before acknowledging.
- jobs-and-events group 19 adds `EventStream` to `stube_core` (resume with `Last-Event-ID`, `/changes` on `state`, full resync on `reset`, reconnect with a fresh token on `reauth`).
- blob-storage group 16 adds a resumable upload client to `stube_core` (empty-body creation, chunked append, resume via HEAD, `Stube-Blake3` and `Repr-Digest`, check first).

This change builds the two apps and the shared Flutter packages on top of those pieces, and adds what they lack: browser sign-in, durable sync state, background scheduling, the module webview bridge and the design system.

The brief fixes: backup goes into Files under `Photos/<device name>/` in the uploader's home space through the resumable upload API; Photos indexes it like any image (decision 2). The General app hosts module web bundles in a webview through a bridge that implements the same `ModuleContext` and prefers a module's native Flutter package when compiled in; guideline 4.7 applies (decision 7). Tokens come from one W3C DTCG source generated into Dart for `stube_ui` (decision 6). Specs name token roles and components, not colours.

## Goals / Non-Goals

**Goals:**

- Background backup that a family can install and forget: it survives app restarts, flaky networks and reinstalls without duplicating files, and says clearly when it is stuck and why.
- One sign-in implementation for both apps that supports every server sign-in method without the app ever seeing a password or passkey.
- Module UI written once for the web desktop runs in the General app unchanged.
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

App identifiers: iOS bundle ids `dev.stube.photos` and `dev.stube.general`; Android application ids the same. Minimum platforms: iOS 17, Android 10 (API 29) with target SDK as required by Play at release time.

### D2. Sign-in through the platform browser (RFC 8252)

Flow, implemented in Dart in `stube_core` (`OAuthClient`), with only the browser hop delegated to the platform:

1. Discover: `GET /.well-known/stube` (through `stube_api`), then `links.openid-configuration`; cache the metadata per server for its `Cache-Control` lifetime.
2. Authorize: `code_challenge` S256 from 32 random bytes, `state` and `nonce` from 16 random bytes each, `client_id=stube-app`, `redirect_uri=<app scheme>:/oauth/callback`, `resource=<public_url>/api`, `scope=openid profile offline_access core:read core:write <module>:read <module>:write …` for the modules the app needs (Photos app: `files:*`, `photos:*`; General app: every module enabled for the household, read from discovery).
3. Browser: `ASWebAuthenticationSession` (iOS, `prefersEphemeralWebBrowserSession = false` so an existing server session and saved passkeys are reused) and Custom Tabs via an auth-tab where available (Android). The server's own pages run passkeys (WebAuthn in the system browser, platform authenticators and synced passkeys), password + TOTP and the upstream federation redirect. Federation's `__Host-stube_fed` cookie binding works because the whole flow stays in one browser session.
4. Callback: verify `state`, verify `iss` equals the discovered issuer (RFC 9207), exchange the code with `code_verifier`, validate the ID token (signature from JWKS, `iss`, `aud`, `exp`, `nonce`), read the household from the access token's `hh` claim (decoded, not verified; the server verifies).

Embedded webviews are never used for sign-in (RFC 8252 §8.12); `ModuleWebView` refuses navigation to `/login`, `/oauth/*` and `/account/*` and opens them in the platform browser instead.

Library choice: the browser hop uses `flutter_web_auth_2` (maintained, supports both platform APIs); PKCE, metadata, token requests and validation are our own Dart code, because AppAuth does not check `iss` in responses and its Android redirect activity needs a manifest-level scheme per app anyway. JWT validation uses `jose_plus` (EdDSA and RS256).

Redirect schemes: the Photos app uses `dev.stube.photos:/oauth/callback`, the General app `dev.stube.general:/oauth/callback`. Two installed apps cannot share `dev.stube.app` on Android without an app chooser (and the risk that the wrong app receives the code). This needs amendment A1.

### D3. Tokens, refresh and household switching

- Storage: refresh tokens in the platform keystore (`SecretStore`: iOS Keychain with `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, so background tasks can read it while the phone is locked after the first unlock; Android Keystore-backed encrypted storage). Access tokens live in memory per isolate and are never persisted. Nothing is in iCloud or Google backups (`ThisDeviceOnly`, Android `allowBackup` excludes the store).
- Refresh serialisation: identity rejects refresh-token reuse with no grace period, and the Photos app runs UI and background work in separate isolates (WorkManager headless engine, iOS background task engine) that may be alive at once. `TokenManager.refresh()` takes an exclusive OS file lock (`RandomAccessFile.lock(FileLock.blockingExclusive)`) on `<app support>/auth/<account-key>.lock`, re-reads the stored refresh token after acquiring it, refreshes only if it is still the token this isolate last saw (otherwise it uses the newer one), writes the rotated token with `fsync` before releasing the lock, and only then uses the new access token. Access tokens are refreshed when less than 60 s remain or after a 401 `unauthenticated`.
- Lost rotation responses: if the token request fails after sending (network error, no response), the stored token is kept and the next attempt uses it; if the server answers `invalid_grant` (reuse detected, family revoked), the account moves to `signedOut(reason)` and both apps show "Sign in again"; backup pauses with the reason `auth`.
- Household switching: token exchange of the current refresh token with `household=<global id>` (identity D6). The exchange rotates the token under the same lock. Each app keeps one active household per server account; the General app shows a switcher when the account has several memberships. Caches and sync states are keyed by (server, account, household), so switching never mixes data.
- Sign-out: `POST /oauth/revoke` for the refresh token (best effort), delete the secret, clear the webview cookie store (D9), cancel scheduled backup work, keep the local backup ledger (so signing in again does not re-upload), drop caches for that account after confirmation.
- Step-up: a 401 `step-up-required` (only for credential and admin operations, which these apps do not offer in the MVP) opens the browser flow with `max_age=0`.

### D4. Server registry and discovery

`ServerRegistry` stores servers by origin: discovery document, OIDC metadata and the signed-in accounts. Adding a server accepts a URL typed or pasted by the person (scheme defaults to `https://`), a QR code containing the server URL (shown by the web Settings app; cross-change need N-CA4), or an invitation link (`https://host/invite/...`, opened in the platform browser, whose completion redirects into the app through the normal sign-in). Rules: release builds require `https` and a certificate the platform trusts; debug builds also accept `http://localhost`, `http://10.0.2.2` and `http://127.0.0.1` for the throwaway test server. The discovery `name` and `public_url` are shown; if `public_url` differs from the typed origin, the app switches to `public_url` after confirming with the person (reverse proxy setups).

### D5. Local store and sync cursors

One SQLite database per (server, account) through `drift`, in the app support directory (excluded from backups):

```sql
-- schema version 1, owned by stube_core
CREATE TABLE sync_state (household TEXT NOT NULL, collection TEXT NOT NULL,      -- "photos/asset", "files/folder:<uuid>"
  state TEXT, full_sync_cursor TEXT, updated_at INTEGER NOT NULL, PRIMARY KEY (household, collection));
CREATE TABLE event_position (household TEXT PRIMARY KEY, last_event_id TEXT, reset_id TEXT);
CREATE TABLE object_cache (household TEXT NOT NULL, id TEXT NOT NULL, type TEXT NOT NULL,
  json TEXT NOT NULL, etag TEXT, updated_at INTEGER NOT NULL, PRIMARY KEY (household, id));
CREATE TABLE media_cache (key TEXT PRIMARY KEY, path TEXT NOT NULL, bytes INTEGER NOT NULL,
  last_used INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0);
```

`SyncEngine` per (server, account, household): `register(collection, SyncTarget)` where a `SyncTarget` knows how to list (full sync, paginated, returning `state`) and fetch changes. Algorithm:

1. No stored `state`: full sync by pages; the first page's `state` is stored only after the last page committed locally (`full_sync_cursor` lets an interrupted full sync resume).
2. Stored `state`: `GET …/changes?since=<state>&max_changes=500` until `has_more` is false; apply `created`/`updated` by fetching objects in batches, delete `destroyed` locally, store `new_state` in the same SQLite transaction as the applied changes.
3. 410 `cannot-calculate-changes` (old state, ACL epoch changed, or one transaction larger than `max_changes`): drop the collection's state, run a full sync, then delete local rows that the full sync did not see.
4. Triggers: app foreground, pull to refresh, `state` events from `EventStream` naming the collection (coalesced 1 s), and the end of each background backup run.
5. 404 on `/changes` (collection gone or access lost): delete the collection's local rows and state. 403 `forbidden` (scope missing): stop syncing it and surface "No access".

Evicting: `media_cache` is LRU-bounded (default 1 GiB, setting 256 MiB to 8 GiB); thumbnails for the most recent 2,000 timeline items are `pinned` so the timeline renders offline. `object_cache` is not size-bounded; it holds metadata only.

Connectivity: `Connectivity` combines the platform network state with the outcome of the last request; the UI shows "Offline, showing saved items" when requests fail with network errors, and never infers offline from a 4xx or 5xx.

Schema migration: drift migrations, forward-only. A database whose `user_version` is newer than the app knows (downgrade, restored backup) is deleted and rebuilt: everything in it is a cache, except the backup ledger, which lives in its own database (D6) and is rebuilt from the server.

### D6. Backup engine

Components (Photos app, `lib/backup/`): `LibrarySource` (platform asset enumeration via `photo_manager`), `BackupLedger` (drift, its own database), `BackupPlanner` (decides what to do next under the policy), `Uploader` (blob-storage's resumable client plus background transfer), `FilesTarget` (files module calls), `BackupScheduler` (per platform, D7, D8).

Ledger (schema version 1):

```sql
CREATE TABLE device (id TEXT PRIMARY KEY, server TEXT NOT NULL, account TEXT NOT NULL, household TEXT NOT NULL,
  name TEXT NOT NULL, root_folder_id TEXT,             -- stube:files:folder:<uuid> of Photos/<device name>/
  created_at INTEGER NOT NULL);
CREATE TABLE asset (local_id TEXT NOT NULL, resource TEXT NOT NULL,   -- 'photo' | 'video' | 'paired_video' | 'alternate'
  device_id TEXT NOT NULL, modified_at INTEGER NOT NULL, size INTEGER, blake3 TEXT,
  status TEXT NOT NULL CHECK (status IN ('pending','hashing','uploading','linking','done','skipped','failed')),
  attempts INTEGER NOT NULL DEFAULT 0, last_problem TEXT, upload_url TEXT, idem_key TEXT,
  file_id TEXT, file_name TEXT, taken_at INTEGER, PRIMARY KEY (device_id, local_id, resource));
CREATE TABLE run (id INTEGER PRIMARY KEY, started_at INTEGER, ended_at INTEGER, trigger TEXT,
  uploaded INTEGER, skipped INTEGER, failed INTEGER, bytes INTEGER, stop_reason TEXT);
```

Per asset resource, the pipeline is:

1. **Scan.** Enumerate the library newest first (recent photos matter most). New `(local_id, resource)` or a changed `modified_at` → `pending`. `local_id` is `PHAsset.localIdentifier` (iOS) or the MediaStore `_ID` plus volume (Android). Resources: the original photo, the paired video of a Live Photo (`IMG_1234.MOV` next to `IMG_1234.HEIC`), the original video; RAW+JPEG pairs back up both. Edited assets back up the current rendition; an asset edited after it was backed up is uploaded again as a new file named `<stem> (edited <yyyy-mm-dd>).<ext>`, keeping the original file.
2. **Hash.** Stream the resource from the platform (iOS `PHAssetResourceManager` with `isNetworkAccessAllowed` only when the network policy allows it, for iCloud-optimised libraries; Android `ContentResolver`) into a BLAKE3 hasher and a temp file in the app's cache directory (needed anyway for background transfer). Android needs `ACCESS_MEDIA_LOCATION` and `MediaStore.setRequireOriginal` so EXIF GPS is not redacted.
3. **Dedupe.** Batch up to 1,000 hashes to `POST /api/v1/blobs/check`. `present` means the account already references or claims that content: no bytes are sent, and the claim from the check is used for linking. Absent → upload.
4. **Upload.** Create with an empty body, `Upload-Length`, `Stube-Blake3`, `Repr-Digest` and a stored `Idempotency-Key`; then one `PATCH` from offset with `Upload-Complete: ?1` whose body is the rest of the temp file (one request per remaining file keeps background wake-ups to a minimum; resumption uses HEAD). The upload URL and key are stored in the ledger before the request, so a retry after a crash resumes the same upload.
5. **Link.** Create the Files entry from the claim in `Photos/<device name>/<yyyy>/<mm>/` (year and month of `taken_at`, local time; folders created on demand) with the original file name, through the files module's "create from upload" operation (cross-change need N-F1). A name collision with different content gets ` (2)`, ` (3)`, …; a collision with identical content (same BLAKE3) returns the existing file (N-F1's conflict policy), so reinstalls and lost responses never duplicate. Mark `done` with the file id.
6. **Cleanup.** Delete the temp file.

Reinstall: the ledger is gone, but the device folder still exists. On sign-in the person picks "Continue backup of <device name>" (devices are the subfolders of `Photos/` that carry the `dev.stube.photos.device` marker, N-F3) or a new name; the app lists the folder tree with content hashes (N-F2) and marks local assets whose hash is present as `done` while scanning, without uploading.

Device name: the platform's device name (iOS returns only the model name, such as "iPhone", without a special entitlement, so the person is asked to confirm or edit it at onboarding). The folder is tracked by `root_folder_id`; renaming the device later renames the folder (N-F1 rename) instead of starting a new one. If the folder was deleted on the server (404), backup pauses with "Backup folder was deleted" and offers to recreate it, which re-uploads everything.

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

`NativeModule` (Dart, `stube_module`):

```dart
abstract interface class NativeModule {
  String get id;                          // module id, e.g. "photos"
  VersionConstraint get contract;         // web ModuleContext major the module was written for
  Widget build(BuildContext context, NativeModuleContext ctx);
}
abstract interface class NativeModuleContext {
  int get contractVersion;
  String get basePath;                    // "/photos"
  void navigate(String path, {bool replace = false});
  Stream<String> get routeChanges;
  StubeApi get api;                       // authenticated stube_api client for this household
  StubeTokens get theme;
  void setTitle(String title);
  void setBadge(int? count);
  Future<void> open(String globalId);     // resolves and routes to the owning module's surface
}
```

The members mirror the web `ModuleContext` from client-architecture one to one; members that make no sense on a phone (window id, drag and drop) are absent natively and answered with "unsupported" in the bridge.

Selection: the General app compiles in `stube_photos` (and later other packages) through a static list `nativeModules`. For each enabled module: a compiled-in `NativeModule` whose `contract` admits the server's contract major is used; else the web bundle; else the module is listed as "Open in browser".

`ModuleWebView` (web bundle path):

1. Session: the app calls client-architecture's handoff endpoint with its bearer token (N-CA2), receives a one-time code, and loads `<public_url>/auth/handoff?code=…&next=<host page>` in the webview, which sets the server's HttpOnly session cookie in the webview's own cookie store. JavaScript never sees a token. The session is bound to the app's refresh family, so revoking the family or signing out ends it; sign-out also clears the webview cookie store.
2. Host page: an app-bundled HTML page (asset of `stube_module`, plain ES module, no build step) loaded with base URL `<public_url>/` (`loadHtmlString` / `loadDataWithBaseURL`), so the page is same-origin with the API and the cookie applies. It fetches the shell's module manifest (N-CA1), builds the import map for the shared runtime, imports the module's bundle and calls `mount(el, ctx)`.
3. Bridge: `ctx` is a JavaScript object implementing `ModuleContext`. `api.fetch` is the same-origin `fetch` with the CSRF header the web shell uses (N-CA2); `navigate`, `onRouteChange`, `setTitle`, `setBadge`, `open` and `theme` go through a `JavaScriptChannel` named `StubeBridge` as JSON messages `{id, method, args}` answered by `window.__stubeBridgeReply(id, result|error)`. Theme values come from `stube_ui` tokens so native chrome and web content match; dark-mode changes are pushed. Background surfaces (the music mini-player) are kept alive by not disposing that module's webview while the surface is registered, one at a time.
4. Isolation: the webview allows navigation only to `<public_url>`; other origins open in the platform browser; `/login`, `/oauth/*`, `/account/*` open in the platform browser (D2). File inputs use the platform picker. Camera, microphone and location requests from a module are denied unless the person grants them for that module in a per-module prompt (guideline 4.7.3). No native API beyond the `ModuleContext` members is exposed (4.7.2).
5. Contract check: the manifest entry's contract version is compared with the bridge's supported range; a different major shows "This module needs a newer app" with "Open in browser".

### D10. General app navigation, module index and deep links

- Navigation: `GET /api/v1/household/modules` (cached, refreshed on foreground and on `dev.stube.core.module.*` state events) gives enabled modules with `surface`. Modules with `surface.nav` become destinations: a bottom navigation bar with up to 4 entries plus "More" on phones, a navigation rail on wide screens, ordered by the household's order if the server provides one (N-CA5) else by name. Icons come from the `stube_ui` icon set by name; an unknown name falls back to a generic module icon.
- Module index (guideline 4.7.4): "Modules" lists every enabled module with name, icon, version, how it runs (native or web), and its deep-link base, and is reachable from Settings.
- URL scheme: the canonical link to anything is the web URL `<public_url><route>`, where `<route>` matches a `ClientSurface.routes` pattern (e.g. `/photos/asset/{id}`). The app accepts it in three forms: (a) universal links / App Links for builds whose associated domains are configured at build time (`STUBE_APP_LINK_DOMAINS`), with the server serving association files (amendment A2); (b) the private-use scheme `dev.stube.general:/open?url=<percent-encoded web URL>`, which the web shell's "Open in app" action produces (N-CA3); (c) pasted or scanned web URLs. Store builds cannot pre-declare a self-hosted family's domain, so (b) and (c) are the default path; (a) is for self-built apps.
- Resolution: origin → signed-in server account (else offer to add the server); path → the module whose route pattern matches (most specific first); unknown path → open the URL in the platform browser. The module receives the route through `navigate`. A route naming a global id that the household cannot see renders the module's own not-found state (the module's API answers 404 `not-found`).
- Share targets (Android): `ACTION_SEND` / `ACTION_SEND_MULTIPLE` intents with MIME types from the union of `surface.share_targets`; the app shows the matching modules and opens the chosen route with the shared items available through the bridge's share handoff (N-CA6). Files go through the resumable upload client before the module sees them as upload claims.

### D11. Photos library UI (`stube_photos`)

- Timeline: month sections from the photos module's timeline API (N-P1), virtualised grid (`SliverGrid` with fixed extents per section), pinch to change columns (3, 5, 7), thumbnails from the `thumb` rendition with `ETag` caching in `media_cache`. Synced through `SyncEngine` on collection `photos/asset`.
- Viewer: horizontal pager, pinch zoom, `preview` rendition first then original on zoom beyond 2×, video playback from the streaming endpoint with HTTP Range (`video_player`), info sheet (date, camera, location text, album membership, the backing file's path in Files through object resolution).
- Albums: list, create, rename, add and remove assets (multi-select from the timeline), delete album; all through the photos module API with `Idempotency-Key` (the generated client sends it).
- Search: the core search endpoint filtered to `photos/asset` (semantic results appear when photo-intelligence provides the space).
- Share: (1) create a share link through the photos module's sharing operation (N-P4) and pass the URL to the system share sheet; (2) "Send copy" downloads the original (or preview, chosen by the person) to a temp file and opens the system share sheet with it.
- Backup state on items: thumbnails of assets whose backing file is in the local ledger show a "from this phone" marker; local assets not yet backed up appear in a "Not backed up" filter of the Photos app (not in the General app).

### D12. Design system (`stube_ui`)

- Tokens: client-architecture's pipeline generates `lib/src/tokens/tokens.g.dart` (N-CA7). `stube_ui` maps roles to `ThemeData` (`ColorScheme` from colour roles, `TextTheme` from the type scale) and exposes everything else through a `ThemeExtension<StubeTokens>` (spacing, radius, elevation, motion durations and curves, media grid gaps). Until the pipeline lands, a fixture token file in DTCG format and a checked-in generated file with neutral values keep the package buildable; the generated file is replaced, never edited.
- Components (first set): `StubeScaffold` (adaptive bottom bar / rail), `StubeMediaGrid` (sectioned, virtualised, selection), `StubeEmptyState`, `StubeLoading`, `StubeOfflineBanner`, `StubeProblemView` (keyed by problem `type`, showing `title` and `detail`), `StubeProgressRow`, `StubeSheet`, `StubeSettingsTile` set (switch, choice, info). Every interactive widget has a semantics label, minimum 48×48 dp touch targets, and respects text scaling up to 200%, reduce motion and high contrast.
- Icons: the shared icon set's names (N-CA7) as a Dart `StubeIcons` map, used for `NavEntry.icon`.

### D13. App Store and Play constraints

| rule                             | what it requires                                                                                                                                                                                                                                          | how the apps comply                                                                                                                                                                                                                       |
| -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Apple 4.7 (HTML5 mini apps)      | software not embedded in the binary must be HTML5/JS in WebKit; 4.7.2 no native API access beyond what is approved; 4.7.3 no sharing data or permissions without consent; 4.7.4 an index of the software offered; 4.7.5 age-restricted content identified | bundles run only in WKWebView; bridge exposes only `ModuleContext` (D9.3); per-module permission prompts (D9.4); module index screen (D10); modules come from the person's own server, are first-party in the MVP, and offer no purchases |
| Apple 2.5.2                      | no downloaded code that changes the app's features                                                                                                                                                                                                        | only 4.7-compliant HTML5 modules are downloaded; native packages are compiled in                                                                                                                                                          |
| Apple 2.5.4                      | background modes only for their intended purpose                                                                                                                                                                                                          | background `URLSession`, `BGTaskScheduler` and `BGContinuedProcessingTask` only; `UIBackgroundModes` limited to `fetch` and `processing`                                                                                                  |
| Apple 5.1.1                      | purpose strings, privacy manifest, account deletion                                                                                                                                                                                                       | purpose strings for photo library; `PrivacyInfo.xcprivacy` with required-reason APIs (file timestamps, user defaults, disk space); account deletion links to the server's account page (identity's `/account/security`)                   |
| Apple 2.1                        | reviewers can use the app                                                                                                                                                                                                                                 | review notes with a demo server and account (maintainer task, documented in `clients/apps/*/STORE.md`)                                                                                                                                    |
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
- Background scheduling cannot be triggered reliably in CI: the engine's entry points are invoked directly in integration tests, WorkManager is tested with `WorkManagerTestInitHelper` in an Android instrumented test, and iOS `BGTaskScheduler` registration is checked by a launch test plus the manual `_simulateLaunchForTaskWithIdentifier` checklist step.

### D15. SDK surface and contract versions

- Dart SDK packages: `stube_core` gains APIs (additive); `stube_ui`, `stube_module` and `stube_photos` are new. Nothing existing in `stube_core` is removed.
- Web module contract: unchanged. The bridge implements the `ModuleContext` version that client-architecture defines and declares the supported range; a module needing a newer major is shown as "needs a newer app" (D9.5).
- `Module` trait and `ModuleCtx`: unchanged, so no WIT impact.
- OpenAPI: this change adds no operation. Amendments A1 to A3 belong to their owning changes, which regenerate the client.

### D16. Owned data, events and portability

- Server schema and tables: none. CloudEvents emitted: none directly; Files and Photos emit theirs for the backed-up files (`dev.stube.files.file.created`, then photos' asset events). Consumed through the SSE stream: `state` messages for `files/*`, `photos/*` and module-list changes; no CloudEvents opt-in.
- On the phone: the two SQLite databases (D5, D6), the media cache, temp files during backup, and the keystore entry. All are caches or rebuildable from the server except the keystore entry, which is re-created by signing in.
- On the server: backed-up photos and videos land as ordinary Files entries, byte-identical to the originals (HEIC, JPEG, DNG, MOV, MP4 as the phone stores them) with their original names, under `Photos/<device name>/<yyyy>/<mm>/`. They stay readable without Stube and leave the server through the Files export. No sidecar or proprietary metadata is written by the app; EXIF and XMP stay inside the files.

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

## Amends

These changes to other changes are needed; this change does not edit their folders.

- **A1 (identity, oidc-provider "Preregistered first-party clients").** Register `dev.stube.photos:/oauth/callback` and `dev.stube.general:/oauth/callback` as redirect URIs of `stube-app`, in addition to (or replacing) `dev.stube.app:/oauth/callback`. Reason: D2. The scenario "Loopback redirect for stube-app" stays. Lands with identity group 10 ("Client registry and dynamic registration").
- **A2 (core-foundation, discovery; optional).** When `[server.app_links]` is configured (`apple_app_ids = ["TEAMID.dev.stube.general", …]`, `android_packages = [{ package, sha256_cert_fingerprints }]`), serve `/.well-known/apple-app-site-association` and `/.well-known/assetlinks.json` with paths matching every enabled module's `ClientSurface.routes`; otherwise 404. Only self-built apps benefit (D10).
- **A3 (client-architecture, browser session auth).** A handoff from a first-party bearer token to a browser session for the webview: `POST` with the bearer token returns a single-use code valid ≤ 60 s; `GET /auth/handoff?code=…&next=<same-origin path>` sets the session cookie and redirects. The session is bound to the token's refresh family (`sid`), so revoking the family ends it. Listed as N-CA2.

## Cross-change needs

**files**

- N-F1: create a file in a folder from an upload claim (blob hash), with `Idempotency-Key`, folder creation on demand (`mkdir -p` semantics for `Photos/<device>/<yyyy>/<mm>`), and a conflict policy that returns the existing file when the name and content match, or renames with ` (n)` when only the name matches; rename a folder by id.
- N-F2: list a folder tree (paginated) with each file's content BLAKE3, so a reinstalled app can rebuild its ledger.
- N-F3: a small per-folder metadata field (or another way) to mark a folder as a device backup root (`dev.stube.photos.device`), and a way to find the uploader's home space root.
- N-F4: confirmation that the home space of the uploading account is private by default and that Files emits `dev.stube.files.file.created` for these files like any other.

**photos**

- N-P1: timeline listing (newest first, grouped by month of capture time, cursor-paginated), with `state` and `/changes` for collection `photos/asset`.
- N-P2: renditions: thumbnail (square, ~256 px) and preview (~1440 px long edge) URLs with `ETag`, original download through the blob `via=` the photo asset grants, video streaming with Range.
- N-P3: albums: list, create, rename, delete, add and remove assets (with `Idempotency-Key`), `state` and `/changes` for `photos/album`.
- N-P4: share an asset or album as a link (returning a URL), and revoke it.
- N-P5: asset detail including the backing file's global id (for the "from this phone" marker and the Files link), capture time, dimensions, camera and location text; pairing of Live Photo still and video by `ContentIdentifier` or basename.
- N-P6: expected delay from file creation to the asset appearing (for the UI message "Processing on the server").

**client-architecture**

- N-CA1: the module manifest endpoint and the import map for the shared runtime, usable from a page that is not the shell; the `ModuleContext` interface and its version; which members are optional on mobile.
- N-CA2: amendment A3, and the CSRF header the shell uses for same-origin API calls.
- N-CA3: "Open in app" action in the shell's mobile collapse producing `dev.stube.general:/open?url=…` on phones where the app is installed (or always, with a fallback).
- N-CA4: the server URL QR code in Settings.
- N-CA5: household ordering of module navigation entries, if the shell has one.
- N-CA6: how a module receives shared items (files as upload claims, text, URLs) through `ModuleContext`, if the web shell supports drops from outside.
- N-CA7: the token pipeline's Dart output (`clients/packages/stube_ui/lib/src/tokens/tokens.g.dart`: colour roles for light and dark, type scale, spacing, radius, elevation, motion) and the icon set's names and source format.

**distribution**

- N-D1: documentation and TrueNAS defaults that give the server a publicly trusted HTTPS certificate (or a documented way to install a private CA on phones), since the apps and passkeys require HTTPS.

**notifications-and-outbound**

- None. The apps do not use push in the MVP.

## Risks / Trade-offs

- [iOS delays background relaunches for rarely opened apps, so backup can lag by hours] → one request per remaining file, `BGProcessingTask` overnight while charging, `BGContinuedProcessingTask` for explicit runs, and an honest "Last backed up" time and queue size on the home screen.
- [Strict refresh rotation logs out a phone when a rotation response is lost] → file lock and fsync before use (D3); backup pauses visibly with "Sign in again" instead of failing silently; revisit with identity if field reports show it.
- [Two isolates hold the lock while the OS kills one] → OS file locks are released by the kernel when the process dies; the lock covers only the token request (bounded by a 30 s timeout).
- [Hashing large libraries on the phone is slow and uses battery] → hashing happens once per asset and resource; pure-Dart BLAKE3 from blob-storage's client is measured in group 10 (goal: 100 MB in under 3 s on a mid-range 2023 phone); if it misses, an FFI binding of the BLAKE3 C implementation replaces it behind the same interface.
- [Temp copies double storage for large videos during upload] → one file at a time per transfer slot, skipped when free space is below 2× the file size plus 1 GiB, with a "Not enough space on this phone" item state.
- [Webview bridge drifts from the web `ModuleContext`] → the bridge's member list is generated from client-architecture's TypeScript declaration in a test (`bridge_covers_module_context_members`), so a new member fails CI until it is implemented or marked unsupported.
- [Background audio in a webview is unreliable on iOS] → music in the General app is best-effort while the app is in the foreground; a native music package is a follow-up.
- [Guideline 4.7 interpretation by App Review] → modules are first-party, served by the person's own server, with no purchases, and the index screen exists; if review still objects, the fallback is opening web modules in `SFSafariViewController` and keeping only native modules in-app, which needs no other change.
- [Universal links are impossible for arbitrary self-hosted domains in store builds] → private-use scheme plus "Open in app" from the web shell; build-time associated domains for self-builders (A2).
- [CI cost of simulator and emulator jobs] → integration jobs run on pull requests touching `clients/` and nightly, not on every server-only change.

## Migration Plan

- No server schema changes. Clients have no previous version: the first release creates the local databases at schema version 1.
- Later local schema changes use drift migrations, forward-only; an unknown newer schema is deleted and rebuilt (D5), the backup ledger is rebuilt from Files (D6, N-F2).
- `stube_core` API additions are additive; the existing `ServerInfo` callers (core-foundation group 13) keep working.
- Rollback: an app release cannot be rolled back on installed phones (stores only move forward); a bad release is fixed by a new release, and server-side state written by the apps (Files entries, albums) is ordinary module data that the web desktop can correct.

## Open Questions

- Whether App Review accepts webview-hosted module bundles from a self-hosted server under 4.7 without a per-module listing in App Store Connect; answered only by submitting.
- Whether `background_downloader`'s iOS upload tasks support `PATCH` with custom headers on every iOS version in range; group 11 starts with a spike test, and the fallback is a small Swift plugin around `URLSession` upload tasks.
- Final names of the photos and files operations (N-F1 to N-P6) once those changes are written.

# Proposal

## Why

The MVP gives families two mobile apps for phones and tablets: a Photos app that backs up the camera roll in the background, and a General app that hosts the household's other modules (Files, Music and whatever the household enables later). Today `clients/` holds one pure-Dart package, `stube_core`, with a discovery parser. The core changes give the apps everything they need on the server side: an OIDC provider with passkeys and federation (identity), a generated Dart client (api-gateway), JMAP-style `/changes` and an SSE event stream (api-gateway, jobs-and-events), resumable uploads with a dedupe check (blob-storage) and household module surfaces (core-foundation). Without a client change, every app would re-implement sign-in, token refresh, sync cursors and upload resumption, and the General app would need its own UI per module, which contradicts the "module ships its UI once" principle of the web desktop.

## What Changes

- **Shared Dart packages** in the `clients/` workspace:
  - `stube_ui` (new, Flutter): theme built from client-architecture's generated `stube_tokens` package (light and dark), the shared icon set, and the components both apps use (adaptive navigation scaffold, media grid, empty, loading, offline and problem states, progress rows, sheets). Apps never hard-code colours, type, spacing or icons.
  - `stube_core` (extended, pure Dart plus a thin Flutter plugin layer): server registry and discovery; sign-in with OAuth 2.1 authorization code + PKCE through the platform browser (`ASWebAuthenticationSession` on iOS, Auth Tab or Custom Tabs on Android) and identity's claimed `https` app callback, so passkeys, password + TOTP and upstream OIDC federation all work through the server's own login pages; secure token storage; refresh serialised across isolates and background tasks; household switching by token exchange; sign-out with revocation; a `SyncEngine` that keeps JMAP-style `/changes` states and per-resource ETags (Photos' timeline buckets and albums) per account and household and is driven by the event stream; an offline-aware local store and media cache.
  - `stube_module` (new, Flutter): the mobile half of the module UI contract. A `NativeModule` interface for modules that ship a Flutter package, and `ModuleWebView`, which hosts a module's web bundle in a platform webview through a bridge that implements every member of the web `ModuleContext` (contract `1.0.0`), with a webview session from client-architecture's handoff and a CSP equal to the shell's.
  - `stube_photos` (new, Flutter): the photo library UI (timeline, albums, viewer, search, share) on the photos module API. It implements `NativeModule` for module id `photos`, so the Photos app and the General app share one implementation.
- **Photos app** (`clients/apps/photos`): onboarding (server, sign-in, library permission, device name, backup policy), camera-roll backup on iOS and Android into Files (`Photos/<device name>/` in the uploader's home space) through the resumable upload API, with local and server-side dedupe by BLAKE3, battery and network policies, progress and errors; the `stube_photos` library screens.
- **General app** (`clients/apps/general`): signs in like the Photos app, builds its navigation from the household's `ClientSurface`s, opens each module natively when its package is compiled in and otherwise in the webview bridge, handles deep links in the web URL scheme (`<public_url>/app/<module>/<route>`), receives Android share intents for declared share targets, and lists every hosted module with its metadata (App Store guideline 4.7).
- **iPad-first layouts** adapt to the available window width. In General, Files presents a folder browser with details and operations, and Music presents its library and Now Playing. The shared Photos UI presents a grid and viewer in either app. Wide layouts use the extra space for related panes. Compact windows use the same routes, selection, and playback state. Touch, keyboard, pointer, and VoiceOver cover the primary workflows.
- **Store constraints** made explicit: guideline 4.7 rules for HTML5 module bundles, Play's photo and video permission policy and foreground-service declarations, iOS background execution (background `URLSession`, `BGTaskScheduler`, `BGContinuedProcessingTask`) and Android background limits (WorkManager, user-initiated data transfer jobs).
- **Testing**: widget tests for every screen state, golden tests for `stube_ui`, and `integration_test` suites on iPad and iPhone simulators and the Android Emulator in CI against a throwaway server. The iPad suite covers compact and wide layouts and live resize.

- **Identity amendments implemented here** (two small groups in `stube-identity`): per-app claimed `https` callback paths for `stube-app` and several apps in `[identity.app_links]` (A1), and optional `/app/*` deep-link paths in the Apple association file (A2).

REST endpoints and MCP tools: this change adds none. It consumes the core endpoints, client-architecture's UI manifest and webview handoff, and the Photos, Files, and Music module APIs. A1 and A2 change only seeded client data and `/.well-known` files outside `/api`.

## Standards

- RFC 8252 (OAuth 2.0 for Native Apps: external user agent, claimed `https` redirects), RFC 7636 (PKCE S256), RFC 8707 (resource indicators), RFC 9207 (`iss` in authorization responses), RFC 8693 (token exchange for household switching), RFC 7009 (revocation), OpenID Connect Core 1.0 and Discovery 1.0, RFC 9700 (OAuth security BCP).
- W3C WebAuthn Level 3, used only through the platform browser; the app itself never handles credentials.
- draft-ietf-httpbis-resumable-upload (interop version 11, as implemented by blob-storage); BLAKE3 (`Stube-Blake3`) is the only content digest.
- RFC 8620 §5.2 (JMAP `/changes` semantics), RFC 9110 entity tags with `If-None-Match` for ETag revalidation, and the W3C Server-Sent Events specification for sync.
- W3C Design Tokens Community Group format as the token source (pipeline and `stube_tokens` owned by client-architecture).
- Apple Universal Links and Android App Links association files for the claimed redirect.
- Apple App Store Review Guidelines 2.5.4, 4.7 and 5.1.1; Google Play Developer Program policies (Photo and Video Permissions, foreground service types, Device and Network Abuse).

## Non-Goals

- Push notifications through APNs or FCM: they would route household data through Apple or Google. The apps sync on open and in background windows, and backup does not need push.
- "Free up space" (deleting backed-up originals from the phone), shared-library backup, and background backup of the iCloud Shared Library or other people's shared albums.
- A map view in the Photos app: map tiles need a tile source, and choosing one (self-hosted or third-party, with location leakage) belongs to the photos module and client-architecture. The map stays available in the web desktop and in the General app's photos webview if the photos web bundle offers it.
- Dedicated native Files or Music clients are separate changes. General hosts their web bundles and keeps the Music player alive during foreground use. OpenSubsonic apps cover mobile music listening outside General.
- An iOS share extension, other than the Photos app's for photos and videos (change `photos-share-import`); Android share intents only.
- Offline edits: mutations need a connection, except the backup queue, which is inherently deferred.
- Desktop Flutter targets.
- App signing and store release (reconciliation F36): builds come from CI artifacts. The store-compliance work (privacy manifest, permission declarations, guideline 4.7 checklist) is in scope so that a later release needs no code change.
- "Open in app" from the web desktop, a server URL QR code, and household ordering of navigation entries (reconciliation F29).
- `instance:admin` in the apps: identity refuses it for `stube-app`; instance administration stays in the web desktop.
- Self-signed or plain-HTTP servers in release builds: passkeys and the OAuth BCP need HTTPS with a trusted certificate.

## Capabilities

### New Capabilities

- `mobile-auth`: server discovery and registry, sign-in through the platform browser with PKCE, token storage and refresh, household switching, sign-out.
- `mobile-sync`: persisted `/changes` states and bucket ETags, event-stream-driven sync, full resync on 410, offline state and media cache.
- `mobile-design-system`: `stube_ui` theme from generated tokens, shared components, width-based layout, accessibility and problem display.
- `photo-backup`: camera-roll backup into Files with dedupe, policies, background scheduling on both platforms, progress and errors.
- `photos-app`: onboarding, adaptive timeline and viewer, albums, search and share in the Photos app and the `stube_photos` package.
- `mobile-module-hosting`: the `NativeModule` contract, the webview bridge implementing `ModuleContext`, contract-version checks, resize-safe Files and Music workflows, and guideline 4.7 rules.
- `general-app`: navigation from `ClientSurface`, module index, deep links and share targets.

### Modified Capabilities

None (no main specs exist yet). Amendments to identity, core-foundation and client-architecture are listed in design.md.

## Dependencies

Uses core-foundation (discovery, household modules, object resolution), api-gateway (Dart client, `/changes`), identity (OIDC provider, token exchange, revocation), jobs-and-events (event stream and its Dart client), blob-storage (resumable uploads, check, the Dart upload client) and search-and-activity (search). Among the MVP changes it relies on `files` (create a file from an upload claim), `photos` (library API), `client-architecture` (tokens pipeline, web `ModuleContext`, webview session handoff) and `distribution` (HTTPS guidance). tasks.md carries checked `Requires:` lines for core and MVP changes.

## Impact

- Clients, plus two small core amendments in identity (A1, A2). The core addition serves a cross-cutting concern: native sign-in and deep links for both first-party apps. No module crate changes.
- New packages `clients/packages/stube_ui`, `stube_module`, `stube_photos`; new apps `clients/apps/photos`, `clients/apps/general`; `stube_core` grows. The Dart SDK packages change additively.
- `make check` gains `flutter analyze` and `flutter test` for the Flutter packages and apps; CI gains iOS Simulator and Android Emulator integration jobs.
- The `stube-ui` skill and the `verify` skill are updated.

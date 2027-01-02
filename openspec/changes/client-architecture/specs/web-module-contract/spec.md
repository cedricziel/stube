# Spec Delta

## Purpose

Defines how a module ships web UI that both the web desktop and the mobile General app host: the bundle and `mount` contract, the window-aware module context, contract and runtime versioning, the shared import map, the `WebBundle` contribution, bundle serving and the per-household UI manifest.

## ADDED Requirements

### Requirement: A bundle exports mount

A module's web bundle SHALL be an ES module exporting `mount(el, ctx)`, which renders into `el` and returns a handle with `unmount()`. The host SHALL call `mount` once per window and `unmount` when the window closes, then abort the context's signal.

#### Scenario: Two windows of one module

- **WHEN** a member opens two Files windows
- **THEN** Files' `mount` is called twice with different window ids and the bundle module is imported once

#### Scenario: Close a window

- **WHEN** the member closes one Files window
- **THEN** that mount's `unmount` runs, its `ctx.signal` is aborted, and the other window keeps running

### Requirement: Module failures stay inside their window

A failed import, a throw or rejection from `mount`, or an `unmount` that does not finish within 5 s SHALL replace that window's content with an error panel offering retry and close, without affecting the shell or other windows.

#### Scenario: Mount throws

- **WHEN** a module's `mount` throws
- **THEN** its window shows an error panel and the other windows and the dock keep working

### Requirement: Windows render in isolated style scopes

Each window's module content SHALL render inside its own shadow root with the bundle's stylesheets attached, so module styles do not affect the shell or other windows; design tokens SHALL be available inside as CSS custom properties.

#### Scenario: Global selector in a module

- **WHEN** a module's stylesheet sets `button { color: red }`
- **THEN** buttons in the dock and in other modules' windows keep their colours

### Requirement: The module context is window-aware

`ModuleContext` SHALL provide the contract version as a string, module id and version, base path, session information with its kind, API access, theme state, route and route changes, navigation within the window, the window handle (id, presentation, state, title and badge setters, focus, close, close guard), object opening, drag and drop, background control, progress reporting, event subscriptions, toasts and an abort signal.

#### Scenario: Set the title

- **WHEN** a Files window calls `ctx.window.setTitle("Holidays")`
- **THEN** the title bar and, while focused, the document title show "Holidays"

#### Scenario: Close guard

- **WHEN** a Notes window with unsaved text returns `false` from its `onBeforeClose` handler and the person closes it
- **THEN** the window stays open

#### Scenario: Navigate inside the window

- **WHEN** a Files window calls `ctx.navigate("/folder/<id>")`
- **THEN** its route changes, its `onRouteChange` handlers run, and the deep link of the focused window becomes `/app/files/folder/<id>`

### Requirement: Client routes are module-qualified

`ClientSurface` routes, `open_with` routes and object deep links SHALL be `/<module id>` or start with `/<module id>/`, and the web URL of a deep link SHALL be `<public_url>/app<deep_link>`. Inside a window, `ctx.route.path` and `ctx.navigate` SHALL be module-relative, with the host removing and adding the module prefix.

#### Scenario: Route without the module prefix

- **WHEN** Files declares the client route `/folder/{id}`
- **THEN** startup fails naming the module and the route

#### Scenario: Module root route

- **WHEN** Music declares the client route `/music` and a member opens `/app/music`
- **THEN** startup succeeds and the Music window's `ctx.route.path` is `/`

#### Scenario: Prefix of another word

- **WHEN** Files declares the client route `/filesx/{id}`
- **THEN** startup fails naming the module and the route

#### Scenario: Route handed to the module

- **WHEN** a member opens `/app/files/folder/<id>`
- **THEN** the Files window's `ctx.route.path` is `/folder/<id>`

### Requirement: Every host implements the whole context

The web shell, the share page and the mobile General app SHALL implement every `ModuleContext` member of the contract version they report. A host MAY answer only `dnd.draggable` and `dnd.dropTarget` as unsupported, with `ctx.dnd.pointerDrag` false; `dnd.offer` SHALL work in every host with more than one window.

#### Scenario: Host without pointer dragging

- **WHEN** a Files window in the General app calls `ctx.dnd.draggable`
- **THEN** the call returns a no-op handle, `ctx.dnd.pointerDrag` is false, and `ctx.dnd.offer` still opens "Send to…"

#### Scenario: Host conformance

- **WHEN** a host's context answers `ctx.events.subscribe` as unsupported or reports a numeric `contractVersion`
- **THEN** the host conformance suite of `@stube/sdk/testing` fails

#### Scenario: Host with a no-op Send to…

- **WHEN** a host with more than one window has a `ctx.dnd.offer` that throws or reaches no "Send to…" surface of a controlled host fixture
- **THEN** the host behavior check of `@stube/sdk/testing` fails

### Requirement: Objects open in the module that owns them

`ctx.objects.open(id)` SHALL resolve the object through the core object resolution API and open its deep link; with a MIME type, the host SHALL prefer the enabled module whose `open_with` matches most specifically. An object the caller cannot see SHALL open nothing.

#### Scenario: Open a photo's file

- **WHEN** Files calls `ctx.objects.open("stube:files:file:<id>", { mime: "image/jpeg" })` and Photos declares `open_with` for `image/*`
- **THEN** a Photos window opens at its `open_with` route for that id

#### Scenario: Invisible object

- **WHEN** a module opens the id of a file the member may not view
- **THEN** no window opens and a toast says the item was not found

### Requirement: A host may offer a playable address

`ctx.api.streamUrl(path)` MAY be present from contract 1.5.0, for a host whose media elements cannot send the session's credential themselves. It SHALL answer a URL a media element can play that same-origin path from in ranges, or `undefined` where it has none. A host whose `mediaUrl` already authorizes SHALL leave it out, and a bundle SHALL keep working without it.

#### Scenario: A host without the member

- **WHEN** a bundle plays a file in a host without `ctx.api.streamUrl`
- **THEN** it behaves as it did before 1.5.0

### Requirement: A host may offer to save an object's file

`ctx.objects.save(idOrRef)` MAY be present from contract 1.2.0. A host with it SHALL take only the object's global id, read the bytes itself with the person's session, let the person choose where to save them, and resolve `{ saved: boolean }`, false on cancel. A host without a place to save SHALL leave it out. From 1.4.0 a host that can save folder ZIPs MAY set `ctx.objects.folderArchives` to true. A bundle SHALL pass a folder ID to save only when this flag is true.

#### Scenario: Desktop keeps its own download

- **WHEN** the web shell hosts Files and the person chooses Download
- **THEN** `ctx.objects.save` is absent and the browser downloads the file as before

#### Scenario: Cancel is not a result

- **WHEN** a host that has `ctx.objects.save` shows its save dialog and the person dismisses it
- **THEN** the call resolves `{ saved: false }`, and the bundle shows neither a success nor an error

### Requirement: A host may show what a window plays

`ctx.window.setPlaying(playing)` MAY be present from 1.7.0. A host with it SHALL show the last song set outside its window: title, artist, cover, pause and, while there is one, the next song. A full-screen host SHALL do so only while that window is not in front. It SHALL take the song back on `null`, when the window or mount ends and when the module is turned off, and SHALL load a cover only from its own origin. A host without a place for it SHALL leave the member out.

#### Scenario: The window goes without a word

- **WHEN** a window that plays a song is closed, or its module ends or is turned off, and never calls `setPlaying(null)`
- **THEN** the host shows the song no longer, and focus that was on it moves to the next control of the dock

#### Scenario: A cover from elsewhere

- **WHEN** a module sets a cover with an address of another server
- **THEN** the host shows a placeholder and requests nothing from that server

#### Scenario: Back to the song

- **WHEN** the person chooses the song's title or cover
- **THEN** the host brings the window to the front and calls `show`

### Requirement: A host may save text a page made

`ctx.objects.saveText({ name, type: "text/csv", text })` MAY be present from 1.6.0, separate from ID-only `ctx.objects.save`. A host with it SHALL check the recent tap when called, then await `text()`, accept only `text/csv` up to 1 MiB of UTF-8, save it as a `.csv` in its own dialog, and resolve `{ saved: boolean }`, false on cancel quietly. The page SHALL NOT supply a path. A host without that dialog SHALL leave the member out; presence is the member, never the version.

#### Scenario: A browser or older Hub keeps the hint

- **WHEN** Files runs in a host without `ctx.objects.saveText`
- **THEN** it keeps the browser download or its hint, even when the host reports a newer contract version

#### Scenario: Too large never leaves the page

- **WHEN** the awaited text exceeds 1 MiB of UTF-8
- **THEN** `saveText` rejects with code `too-large` without sending a message or opening a dialog

#### Scenario: Cancel is quiet

- **WHEN** the person dismisses the save dialog
- **THEN** the call resolves `{ saved: false }` and the bundle shows neither a success nor an error

### Requirement: A host may hand over completed uploads

A `share` intent MAY carry `uploads` from contract 1.3.0: a readonly list of claims `{ name, type, blake3, size, claimExpiresAt }` for files the host already uploaded, which a module consumes without sending the bytes again. A claim SHALL NOT carry an upload id, a path or a URI. `files` stays valid, and a host with no uploads SHALL leave `uploads` out.

#### Scenario: Browser hosts keep files

- **WHEN** the web shell opens a module with files dropped from the operating system
- **THEN** the intent is `{ kind: "share", files }` and has no `uploads`

#### Scenario: A claim names nothing of the device

- **WHEN** a host hands `uploads` to a module
- **THEN** each entry has exactly `name` (no path separator or control character), `type`, `blake3` (64 lowercase hexadecimal characters), `size` (whole bytes) and `claimExpiresAt` (an ISO 8601 UTC instant), and no upload id, path, URI or byte

#### Scenario: A module that needs claims declares 1.3

- **WHEN** a bundle reads `intent.uploads`
- **THEN** it declares a contract range that starts at `^1.3`, so a host can tell before it uploads anything

### Requirement: API access is same-origin and carries protections

`ctx.api.fetch` SHALL send requests to the same origin with the host's credentials, add the CSRF header for unsafe methods on the web, add a fresh `Idempotency-Key` to every unsafe request, and retry a network failure of such a request at most twice with the same key.

#### Scenario: Retried upload creation

- **WHEN** a `POST` sent through `ctx.api.fetch` fails with a network error and is retried
- **THEN** both attempts carry the same `Idempotency-Key` and the server creates one resource

#### Scenario: No credentials in module code

- **WHEN** a module inspects `document.cookie` or the context
- **THEN** it finds neither an access token nor a refresh token

### Requirement: Contract versions are checked

A bundle SHALL declare the web contract range it supports. The server SHALL refuse to start with a bundle whose range does not include the server's web contract version, and the host SHALL refuse to import one at runtime.

#### Scenario: Bundle for a future contract

- **WHEN** a module's bundle declares contract `^2` and the server implements 1.0.0
- **THEN** startup fails naming the module, its range and the implemented version

### Requirement: Shared-runtime bundles match the shell's Svelte version

A bundle in `shared` runtime mode SHALL record the Svelte version it was compiled with, and the server SHALL refuse to start when it differs from the shell's. A bundle in `bundled` mode SHALL import only `@stube/sdk` from the shared runtime.

#### Scenario: Version mismatch

- **WHEN** the shell is built with Svelte 5.40.0 and a shared bundle records 5.39.2
- **THEN** startup fails naming the module, both versions, and the fixes of rebuilding or switching to `bundled`

#### Scenario: Bundled runtime

- **WHEN** a module built with `runtime: "bundled"` and its own framework is mounted
- **THEN** it renders without importing `svelte` from the import map

### Requirement: The import map shares the runtime

The shell document SHALL contain one import map that maps `svelte`, every `svelte/*` subpath the pinned Svelte exports, `@stube/sdk` and `@stube/ui` to content-hashed files, and nothing that resolves to shell code.

#### Scenario: Import of the shell

- **WHEN** a module build imports a file from the shell's sources
- **THEN** the build fails naming the import

### Requirement: Modules contribute web bundles

A module SHALL contribute at most one `WebBundle` with its files and metadata (contract range, runtime, entry, stylesheets, window defaults, background surfaces, accepted object types). The server SHALL validate it at startup and refuse invalid bundles.

#### Scenario: Path escape

- **WHEN** a bundle lists a file `../secrets.js`
- **THEN** startup fails naming the module and the path

#### Scenario: Entry missing

- **WHEN** a bundle's metadata names an entry that is not among its files
- **THEN** startup fails naming the module

#### Scenario: Bundle of another module

- **WHEN** module `photos` contributes a bundle whose metadata says `files`
- **THEN** startup fails naming both ids

### Requirement: A missing build is visible but not fatal by default

A module compiled without its built UI SHALL start with an unbuilt bundle that the UI manifest lists with `bundle: null` and reason `not-built`; a build with `STUBE_WEB_REQUIRED=1` SHALL fail to compile instead.

#### Scenario: Rust-only build

- **WHEN** the server is built without running the web build and a member opens the UI manifest
- **THEN** Files is listed with `bundle: null` and reason `not-built`

### Requirement: Bundle files are served immutably

The server SHALL serve each bundle file at `/ui/modules/<id>/<file>` without authentication, with its content type from an allow-list, `X-Content-Type-Options: nosniff`, and `Cache-Control: public, max-age=31536000, immutable` for content-hashed file names (`no-cache` for the rest, which can change in place), and SHALL answer 404 for unknown files and instance-disabled modules.

#### Scenario: Entry file

- **WHEN** a browser requests the Files entry named in the manifest
- **THEN** the response is 200 `text/javascript` with the immutable cache header

#### Scenario: Unknown file

- **WHEN** a browser requests `/ui/modules/files/missing.js`
- **THEN** the response is 404

### Requirement: The UI manifest lists the household's web apps

`GET /api/v1/ui/manifest` SHALL return, for a `User` principal, the build id, contract and runtime versions, the shell's import map, the household, each module enabled for the household with its client surface, bundle, declared content reads and whether the token holds its read scope, the permitted system apps, and feature flags.

#### Scenario: Member's manifest

- **WHEN** a `member` of a household with Files and Photos enabled and Music disabled requests the manifest
- **THEN** it lists Files and Photos with their bundles, omits Music, and lists the `search` and `settings` system apps but not `admin`

#### Scenario: Import map for other hosts

- **WHEN** the General app reads the manifest
- **THEN** its `import_map` is identical to the import map in the shell document of the same build

#### Scenario: Content reads listed

- **WHEN** Photos declares `content_reads: ["files/file"]` and a member requests the manifest
- **THEN** the Photos entry lists `content_reads` `["files/file"]`

#### Scenario: Owner sees Admin

- **WHEN** an `owner` requests the manifest
- **THEN** `system_apps` contains `admin`

#### Scenario: Missing module scope

- **WHEN** the token lacks `music:read` while Music is enabled
- **THEN** Music is listed with `authorized: false`

#### Scenario: Share-link principal

- **WHEN** a share-link token requests the manifest
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: No household

- **WHEN** a token with only `instance:admin` requests the manifest
- **THEN** the response is 403 with problem type `urn:stube:problem:household-required`

#### Scenario: Unauthenticated

- **WHEN** a request without credentials asks for the manifest
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

### Requirement: The UI manifest supports conditional requests

The manifest SHALL carry an `ETag` and `Cache-Control: private, no-cache` and SHALL answer 304 to a matching `If-None-Match`.

#### Scenario: Unchanged manifest

- **WHEN** the shell refreshes the manifest with the `ETag` it holds and nothing changed
- **THEN** the response is 304 without a body

### Requirement: The UI manifest and desktop state are REST-only

The UI manifest and desktop state SHALL NOT be exposed as MCP tools or resources; agents get the module list from `core_list_modules`.

#### Scenario: Tool list

- **WHEN** an agent calls `tools/list`
- **THEN** no tool for the UI manifest or desktop state is listed, and `core_list_modules` lists the same enabled modules as the UI manifest for the same user

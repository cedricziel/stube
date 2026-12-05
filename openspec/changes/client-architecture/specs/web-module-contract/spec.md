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

`ModuleContext` SHALL provide the contract version, module id and version, base path, session information, API access, theme state, route and route changes, navigation within the window, the window handle (id, presentation, state, title and badge setters, focus, close, close guard), object opening, drag and drop, background control, event subscriptions, toasts and an abort signal.

#### Scenario: Set the title

- **WHEN** a Files window calls `ctx.window.setTitle("Holidays")`
- **THEN** the title bar and, while focused, the document title show "Holidays"

#### Scenario: Close guard

- **WHEN** a Notes window with unsaved text returns `false` from its `onBeforeClose` handler and the person closes it
- **THEN** the window stays open

#### Scenario: Navigate inside the window

- **WHEN** a Files window calls `ctx.navigate("/folder/<id>")`
- **THEN** its route changes, its `onRouteChange` handlers run, and the deep link of the focused window becomes `/app/files/folder/<id>`

### Requirement: Objects open in the module that owns them

`ctx.objects.open(id)` SHALL resolve the object through the core object resolution API and open its deep link; with a MIME type, the host SHALL prefer the enabled module whose `open_with` matches most specifically. An object the caller cannot see SHALL open nothing.

#### Scenario: Open a photo's file

- **WHEN** Files calls `ctx.objects.open("stube:files:file:<id>", { mime: "image/jpeg" })` and Photos declares `open_with` for `image/*`
- **THEN** a Photos window opens at its `open_with` route for that id

#### Scenario: Invisible object

- **WHEN** a module opens the id of a file the member may not view
- **THEN** no window opens and a toast says the item was not found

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

The server SHALL serve each bundle file at `/ui/modules/<id>/<file>` without authentication, with its content type from an allow-list, `X-Content-Type-Options: nosniff` and `Cache-Control: public, max-age=31536000, immutable`, and SHALL answer 404 for unknown files and instance-disabled modules.

#### Scenario: Entry file

- **WHEN** a browser requests the Files entry named in the manifest
- **THEN** the response is 200 `text/javascript` with the immutable cache header

#### Scenario: Unknown file

- **WHEN** a browser requests `/ui/modules/files/missing.js`
- **THEN** the response is 404

### Requirement: The UI manifest lists the household's web apps

`GET /api/v1/ui/manifest` SHALL return, for a `User` principal, the build id, contract and runtime versions, the household, each module enabled for the household with its client surface, bundle and whether the token holds its read scope, the permitted system apps, and feature flags.

#### Scenario: Member's manifest

- **WHEN** a `member` of a household with Files and Photos enabled and Music disabled requests the manifest
- **THEN** it lists Files and Photos with their bundles, omits Music, and lists the `search` and `settings` system apps but not `admin`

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

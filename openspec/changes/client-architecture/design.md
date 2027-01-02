# Design

## Context

See proposal.md for motivation. This change builds on the eight core changes, none of which ships a web client:

- core-foundation: `Module`, typed `Contributions` with validators (D3), `CoreModule`, `ClientSurface` (nav entry, route patterns, `open_with`, `share_targets`) and `GET /api/v1/household/modules` (D14), `ObjectSummary.deep_link` (D15), `SettingsSchema` and settings REST/MCP (D16), exports (D17), the `Sealer` (D10), reserved ids (D3).
- api-gateway: the route table and pipeline; `Authenticate` accepts only `Bearer` on REST and `Basic` app passwords on `/dav/` (section 5); CORS with credentials off; idempotency; the OpenAPI document `server/openapi.json`.
- identity: the OpenID Provider with first-party clients `stube-app` and `stube-cli`, login pages with the `__Host-stube_session` cookie that "never authenticates `/api`", step-up through `max_age` (RFC 9470), token exchange for household switching, `instance:admin` tokens without a household, `/api/v1/me/*`, `/api/v1/household/*` and `/api/v1/admin/*`, and `Identity::protocol_router()` that the binary merges outside the route table.
- jobs-and-events: `GET /api/v1/events` (SSE, `StateChange`, at most 4 streams per account and client).
- search-and-activity: `GET /api/v1/search` returning `ObjectSummary` items with snippets; search settings and reindex REST.
- blob-storage: quotas and usage; resumable uploads (Files drives them).

Prior evidence: a prototype loaded Svelte 5 + Vite module bundles at runtime through an import map (shell + svelte + files ≈ 63 KB gzip). Compiled Svelte components import `svelte/internal/*`, whose API changes between Svelte releases, so a module that shares the shell's runtime must be compiled against the same Svelte version.

The repository has no web tooling yet. `clients/` holds the Dart workspace with `stube_core`; `stube_ui` is owned by `mobile-apps`.

## Goals / Non-Goals

**Goals:**

- One framework-neutral module UI contract that the web desktop and the `mobile-apps` General app both host, so a module ships one bundle.
- No access or refresh token ever reaches browser JavaScript.
- A module author needs only `@stube/sdk`, `@stube/vite-plugin` and optionally `@stube/ui`; everything else is declared, not coded.
- Shell, tokens and system apps meet WCAG 2.2 AA, checked by automated tests.

**Non-Goals:**

- Isolating untrusted module UI (iframes, WASM). Modules run in the shell's realm and are trusted first-party code; the contract avoids anything that would block a sandboxed host later (no shell imports, all shell access through `ctx`).
- Multi-process deployments: the BFF's in-memory access-token cache assumes one server process, as identity does.
- Hot-swapping module code in a running page.

## Decisions

### D1. Crates, packages and layout

| path                                | kind                 | owns                                                                                                                                                                                                                                                                                |
| ----------------------------------- | -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `server/crates/stube-web`           | core                 | shell and bundle serving, `index.html` with import map and CSP, PWA manifest, service worker, `GET /api/v1/ui/manifest`, desktop state store and REST, BFF (`/bff/*`, `core.web_sessions`), `WebSessionAuthenticator` implementation, `WebBundle` validator, `[web]` config section |
| `server/crates/stube-web-embed`     | helper               | proc macro `bundle!("web/dist")` that embeds a Vite build into a `WebBundle`; `track()` for `build.rs`                                                                                                                                                                              |
| `server/crates/stube-sdk`           | sdk                  | `WebBundle`, `WebBundleMeta`, `WEB_CONTRACT_VERSION`, generated `icons::NAMES`                                                                                                                                                                                                      |
| `design/tokens/`, `design/icons/`   | source               | DTCG token files, contrast pairs, SVG icons                                                                                                                                                                                                                                         |
| `web/shell`                         | app                  | the shell and the three system apps (lazy chunks)                                                                                                                                                                                                                                   |
| `web/packages/sdk`                  | `@stube/sdk`         | contract types, runtime helpers, generated OpenAPI types and client                                                                                                                                                                                                                 |
| `web/packages/ui`                   | `@stube/ui`          | shared Svelte components                                                                                                                                                                                                                                                            |
| `web/packages/tokens`               | `@stube/tokens`      | generated CSS, TypeScript, icon sprite                                                                                                                                                                                                                                              |
| `web/packages/vite-plugin`          | `@stube/vite-plugin` | build plugin for module UIs                                                                                                                                                                                                                                                         |
| `web/tools/tokens`                  | tool                 | token importer and generator (CSS, TypeScript, Dart), contrast and icon checks                                                                                                                                                                                                      |
| `web/e2e`                           | tests                | Playwright suites against a throwaway server                                                                                                                                                                                                                                        |
| `server/crates/stube-<module>/web/` | module UI            | one Vite project per module, built into `web/dist/`                                                                                                                                                                                                                                 |
| `clients/packages/stube_tokens`     | Dart                 | generated constants (no Flutter dependency); `stube_ui` depends on it                                                                                                                                                                                                               |

`pnpm-workspace.yaml` at the repository root lists `web/*`, `web/packages/*`, `web/tools/*` and `server/crates/*/web`. Its `catalog:` pins `svelte`, `vite`, `typescript` and `@sveltejs/vite-plugin-svelte` to exact versions that every package uses, so one bump moves the shell and all first-party modules together. `package.json` sets `packageManager` (pnpm via Corepack) and `engines.node`; `.nvmrc` pins Node for CI.

`stube-web` depends on `stube-sdk`, `stube-db`, `stube-gateway` (for `WebSessionAuthenticator`) and `stube-identity` (for `WebTokenService`), all core-to-core edges that the architecture check allows. Modules depend on `stube-sdk` and `stube-web-embed` only.

Alternatives: putting module UIs in `web/modules/<id>` keeps the web tree in one place but splits a module across two roots, and a third-party module could not ship UI in its own crate; rejected. Committing built bundles avoids Node in `cargo build` but puts generated JavaScript in review; rejected in favour of D5's opt-in embedding.

### D2. Serving the shell

`Web::router()` is merged by the binary next to identity's `protocol_router()` (same precedent: page routes outside the `/api` route table). It serves:

| route                         | response                                                                                                              |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `GET /`, `GET /app/{*path}`   | `index.html`, `Cache-Control: no-cache`, security headers below; `/app` and `/app/` too                               |
| `GET /assets/{*file}`         | shell build output (the runtime under `assets/rt/`), `immutable` for content-hashed names, `no-cache` for the rest   |
| `GET /ui/modules/{id}/{file}` | files of `id`'s `WebBundle`, same caching; 404 with an empty body for unknown files and for instance-disabled modules |
| `GET /manifest.webmanifest`   | Web App Manifest (`start_url` `/`, `scope` `/`, `display` `standalone`, icons and theme colour from tokens)           |
| `GET /sw.js`                  | push service worker (D11), `Cache-Control: no-cache`                                                                  |
| `GET /s/`                     | public share page (D27): `share.html`, same headers as `index.html` except `Referrer-Policy: no-referrer`             |
| `GET /ui/link-entry/{id}`     | bundle metadata of module `id` for the share page (D27), no authentication, `Cache-Control: no-cache`                 |
| `/bff/*`                      | D16, D28                                                                                                              |

Shell and bundle files need no authentication: they are code, not data, and the module list per household comes only from the authenticated manifest. Responses set `X-Content-Type-Options: nosniff`, the content type from the extension (allow-list: `js`, `css`, `svg`, `woff2`, `png`, `webp`, `json`, `wasm`), and `Cross-Origin-Resource-Policy: same-origin`.

`index.html` headers:

```
Content-Security-Policy: default-src 'none'; script-src 'self' 'sha256-<import map>'; style-src 'self';
  style-src-attr 'unsafe-inline'; img-src 'self' blob: data:; media-src 'self' blob:; font-src 'self';
  connect-src 'self'; worker-src 'self'; manifest-src 'self'; frame-src 'none'; frame-ancestors 'none';
  base-uri 'none'; form-action 'self'; object-src 'none'
Cross-Origin-Opener-Policy: same-origin
Referrer-Policy: same-origin
Permissions-Policy: camera=(), microphone=(), geolocation=(), payment=(), usb=()
```

The share page and the General app's host page have the same rules, and no document frames anything. Files draws PDFs itself (`files-open-known-types` design D8).

The import map is the only inline script; its SHA-256 is computed when `stube-web` starts. `style-src-attr 'unsafe-inline'` admits Svelte `style=` attributes; style elements and inline `<style>` stay blocked because bundles emit CSS files (D18). Modules that need remote resources (map tiles) fetch them through their own server routes, so no third party sees the viewer's address. In development, `[web] dev_origins` (refused unless both `public_url` and `server.listen` are loopback) adds Vite dev-server origins to `script-src` and `connect-src`.

Deep links: `/app<route>` opens the module that owns the module-qualified `<route>` (`/app/files/folder/<id>` opens Files at `/files/folder/<id>`); `/app/system/<app>/<route>` opens a system app. Using a prefix keeps module ids from colliding with identity's pages (`/login`, `/invite`, …). Two root query forms come from notification links (notifications-and-outbound): `/?open=<global id>` resolves the object through `POST /api/v1/objects/resolve` and opens its deep link (an object the caller cannot see opens nothing and shows a "not found" toast), and `/?notifications=<notification id>` opens the tray with that notification focused. The shell then replaces the URL with the resulting deep link (or `/`), so a reload does not repeat the action.

Route conventions (core-foundation `ClientSurface`, amendment C3): `ClientSurface.routes`, `open_with[].route` and `ObjectSummary.deep_link` are module-qualified (`/files/folder/{id}`); `deep_link` is one of those routes with its parameters filled in; `web_url` is `<public_url>/app<deep_link>`. Inside a window, `ctx.route.path` and `ctx.navigate` are module-relative: the shell strips the `/<module>` prefix before handing a route to the module and adds it back on `navigate`, so `basePath + route.path` is the URL.

### D3. Module bundle and `ModuleContext` (web contract 1.0.0)

A bundle's entry is an ES module:

```ts
export function mount(el: HTMLElement, ctx: ModuleContext): MountHandle | Promise<MountHandle>;
export const backgrounds?: Record<string, (el: HTMLElement, ctx: BackgroundContext) => MountHandle | Promise<MountHandle>>;
export interface MountHandle { unmount(): void | Promise<void> }
```

The shell imports each bundle once per page, so every window and background surface of a module shares module scope (a player store, a cache). `mount` runs once per window.

```ts
interface BaseContext {
  readonly contractVersion: string; // "1.0.0"
  readonly module: { readonly id: string; readonly version: string };
  readonly basePath: string; // "/app/files"
  readonly session: SessionInfo; // kind: "user" | "link", accountId, householdId, role, displayName, locale, timeZone, scopes
  readonly api: ApiAccess; // fetch(path, init); client<Paths>() (D17)
  readonly theme: ThemeState; // scheme, contrast, reducedMotion, onChange(cb)
  readonly events: EventAccess; // subscribe(collections, cb) -> unsubscribe (D10)
  readonly objects: ObjectAccess; // open(idOrRef, opts), resolve(ids), optional save(idOrRef) from 1.2.0 and folderArchives from 1.4.0, optional saveText({ name, type: "text/csv", text }) from 1.6.0 for a page-made table; `{ saved }`, false on cancel
  readonly dnd: DragAndDrop; // D13
  readonly background: BackgroundControl; // start(surfaceId, input?), stop(surfaceId), running(surfaceId)
  progress(
    taskId: string,
    state: { label: string; done: number; total: number | null } | null,
  ): void; // D11; null ends the task
  toast(message: string, opts?: ToastOptions): void;
  openModule(
    moduleId: string,
    path?: string,
    opts?: { newWindow?: boolean },
  ): Promise<void>;
  readonly signal: AbortSignal; // aborted when this mount ends
}
interface ModuleContext extends BaseContext {
  readonly window: WindowHandle;
  readonly route: { readonly path: string; readonly query: URLSearchParams };
  onRouteChange(cb: (route) => void): Unsubscribe;
  navigate(path: string, opts?: { replace?: boolean }): void;
  readonly intent: Intent | null; // { kind: "open", objects } | { kind: "share", objects?, files?, uploads? } (uploads from 1.3.0: completed-upload claims {name, type, blake3, size, claimExpiresAt}, no upload id, path or URI)
}
interface WindowHandle {
  readonly id: string; // "w_<uuidv7>", stable across reloads
  readonly presentation: "window" | "fullscreen"; // fullscreen in compact mode and the General app
  readonly focused: boolean;
  readonly state: "normal" | "maximized" | "minimized";
  setTitle(title: string): void;
  setBadge(count: number | null): void;
  setPlaying?(playing: Playing | null): void; // from 1.7.0: { title, by, cover, paused, toggle(), next?(), show() }
  focus(): void;
  close(): void;
  onStateChange(cb): Unsubscribe;
  onBeforeClose(cb: () => boolean | Promise<boolean>): Unsubscribe; // false keeps the window open
}
interface BackgroundContext extends BaseContext {
  readonly surface: {
    readonly id: string;
    readonly slot: "mini-player";
    close(): void;
    onInput(cb): Unsubscribe;
  };
}
```

The spike's members (`contractVersion`, `basePath`, `navigate`, `api.fetch`, `theme`, `onRouteChange`) keep their meaning. `ctx.route.path` and `navigate` are module-relative (`/folder/<id>`); the module-qualified route is `/<module>` plus that path, and `basePath + route.path` is the URL (D2, route conventions).

Hosts: the web shell, the share page (D27) and the mobile General app's webview all implement every member above; `contractVersion` is always a string. A host may answer "unsupported" only for `dnd.draggable` and `dnd.dropTarget`: they then return a no-op handle and `ctx.dnd.pointerDrag` is `false`. `dnd.offer` ("Send to…") must work in every host except the share page, which has a single window and makes it a no-op. Every other member works as specified, with link-session limits listed in D27. The host conformance suite in `@stube/sdk/testing` (`checkHostConformance`, `assertHostConformance`) checks every member's presence and kind, a `major.minor.patch` string `contractVersion` and effect-free probes; the shape check cannot tell a no-op stub from an implementation. `checkHostBehavior` and `assertHostBehavior` can for `dnd.offer`: they call it against a controlled host fixture (`HostProbes`) that stands in for the dialog and records the items, and fail when it throws or reaches nothing (a single-window host may be a no-op). Neither check says the shell works: its events, `dnd.offer` and background surfaces are stubs until groups 22, 24 and 25 land, and each host proves the rest in its own tests (task 39.6).

Long-running work (uploads) runs in module scope, which outlives a window because the bundle is imported once per page. It reports through `ctx.progress(taskId, {label, done, total})`: the shell shows one tray entry per `(module, taskId)` with the label and a progress bar (`total: null` is indeterminate), keeps the entry after the window closes, and removes it on `progress(taskId, null)` or when the page unloads. The `mini-player` slot stays exclusive to playback.

Lifecycle: the shell creates a host element per window, attaches an open shadow root, adds the bundle's CSS `<link>`s and a container to it, and calls `mount(container, ctx)`. Closing calls `onBeforeClose` handlers, then `unmount()`, then aborts `ctx.signal`. A throw or rejection from `mount`, a failed import or an `unmount` taking longer than 5 s replaces the window body with an error panel (retry, close); the shell and other windows keep running. Shadow roots isolate module CSS from the shell and from each other; tokens arrive as inherited custom properties; the `popover` attribute and `<dialog>` put menus and dialogs in the top layer above window clipping.

`openObject` resolution: the shell resolves the ID through `POST /api/v1/objects/resolve` (unless the caller passes an `ObjectRef` with `deep_link`), then opens `/app` + `deep_link`. With `opts.mime` or for `files/file` objects, it first looks for an enabled module whose `open_with` matches the MIME type (exact type before `type/*` before `*/*`; ties by dock order) and opens that module's route with `{id}` filled in.

### D4. Versioning and the shared runtime

- Web contract version `WEB_CONTRACT_VERSION = 1.0.0`, exported by `@stube/sdk` and mirrored as a Rust constant in `stube-sdk` (a test asserts equality). New optional `ctx` members or bundle metadata fields bump the minor; removing or changing a member bumps the major. The `@stube/sdk` package major equals the contract major.
- Each bundle declares a `contract` range (`^1`). Startup refuses a bundle whose range does not match; the shell checks again before import.
- `WebBundle` is a new contribution type in `stube-sdk` and additive. It landed before the first release, so it is part of module contract 1.0.0 (`MODULE_CONTRACT_VERSION` documents that pre-release additions bump nothing), and module crates keep requiring `^1`. An addition after the first release ships in the next minor, and modules require the minor that contains it.
- Runtime mode, recorded by the Vite plugin in the bundle metadata:
  - `shared` (first-party default): the bundle imports `svelte`, every `svelte/*` export the shell maps, `@stube/sdk` and `@stube/ui` as bare specifiers resolved by the import map. The metadata records the exact Svelte version the bundle was compiled with; startup refuses a `shared` bundle whose Svelte version differs from the shell's, naming both versions and the two fixes (rebuild against the workspace catalog, or switch to `bundled`).
  - `bundled`: the bundle carries its own framework runtime (another Svelte version, or any other framework) and may import only `@stube/sdk` from the import map. `@stube/sdk` has no framework dependency, so it is safe to share. `@stube/ui` is then bundled privately.
- Import map (generated by the shell build from Svelte's `exports` map, so every public subpath is covered): `svelte`, `svelte/internal/client`, `svelte/internal/disclose-version`, `svelte/internal/flags/legacy`, `svelte/store`, `svelte/motion`, `svelte/transition`, `svelte/animate`, `svelte/easing`, `svelte/reactivity`, `svelte/events`, `svelte/attachments`, `@stube/sdk`, `@stube/ui`, each pointing at a content-hashed file under `/assets/rt/`. The exact subpath list is whatever the pinned Svelte exports; the build fails if a bundle imports a `svelte/*` path the map lacks.

Alternatives: a semver-range check on Svelte (`5.x`) would admit bundles compiled against internals that changed in a minor; rejected. Always bundling Svelte per module costs about 15–25 KB gzip per module and breaks shared `@stube/ui` instances; kept only as the fallback mode.

### D5. `WebBundle` contribution and embedding

```rust
#[non_exhaustive]
pub struct WebBundle { pub module: &'static str, pub meta: WebBundleMeta, pub files: &'static [WebFile] }
pub struct WebFile { pub path: &'static str, pub bytes: &'static [u8] }
#[non_exhaustive]
pub struct WebBundleMeta {                    // parsed from dist/stube-bundle.json at compile time
    pub contract: &'static str,               // "^1"
    pub runtime: Runtime,                     // Shared { svelte: &'static str } | Bundled
    pub entry: &'static str, pub css: &'static [&'static str],
    pub windows: WindowDefaults,              // multi, default_size, min_size
    pub backgrounds: &'static [BackgroundDecl],   // { id, slot: "mini-player", title, autostart: bool }
    pub accepts: &'static [&'static str],     // object types any window may accept (documentation for "Send to")
    pub built: bool,                          // false when dist/ was missing at compile time
}
impl Contribution for WebBundle { const KIND: &str = "web-bundle"; fn key(&self) -> Option<String> { Some(self.module.into()) } }
```

A module writes `c.add(stube_web_embed::bundle!("web/dist"))` in `contribute()` and `stube_web_embed::track("web/dist")` in `build.rs`. The macro reads `stube-bundle.json` (written by the Vite plugin) and expands to `include_bytes!` for every listed file. When `web/dist` is missing it expands to an unbuilt bundle (`built: false`, no files, and `<crate package name>/<build directory>` as `module`, because the metadata that names the module is missing; the validator checks `module` only for built bundles), unless `STUBE_WEB_REQUIRED=1` is set, in which case compilation fails. `make web` builds every UI; the release pipeline (`distribution`) sets `STUBE_WEB_REQUIRED=1`, so `cargo check` and Rust-only CI jobs stay Node-free.

The validator owned by `stube-web` refuses at startup: a bundle whose `module` is not the contributing module; a second bundle for a module; a `contract` range that does not match; a `shared` runtime whose Svelte version differs from the shell's; an `entry` or `css` path not in `files`; file paths that are not relative, contain `..` or use an extension outside D2's allow-list; total size over 16 MiB; duplicate background ids; a background slot other than `mini-player`. An unbuilt bundle logs a warning and appears in the manifest with `bundle: null` and `reason: "not-built"`.

The size limit covers everything a module ships, also what a page loads only when it is used: text recognition data, PDF decoders and character maps make up most of Files. It guards the size of the image and the memory of the server, which embeds every bundle. How fast a page opens is guarded by the gzip budget of the entry (D18), which this limit does not change. It was 8 MiB until Files came within 60 KB of it.

WIT note: the contribution is plain data. A WASM module returns it as `contribution { kind: "web-bundle", key, payload-json }` with the metadata as JSON and exports `web-file: func(path: string) -> option<list<u8>>` for the bytes; no callback into Rust types is needed.

### D6. UI manifest

`GET /api/v1/ui/manifest` (`RouteSpec`, scope `core:read`, principal kind `User`; REST-only, see proposal):

```json
{
  "build": "sha256:…", // hash over the shell's index.html and every listed module's entry
  "contract": "1.0.0",
  "runtime": { "svelte": "5.x.y" },
  "import_map": {
    "imports": {
      "svelte": "/assets/rt/svelte-9c1d.js",
      "@stube/sdk": "/assets/rt/sdk-41aa.js"
    }
  }, // the full map of D4, byte-identical to the one in index.html
  "household": { "id": "stube:core:household:…", "name": "Ziel" },
  "modules": [
    {
      "id": "files",
      "version": "0.1.0",
      "authorized": true,
      "surface": {
        "nav": { "name": "Files", "icon": "files" },
        "routes": ["/files/folder/{id}", "/files/file/{id}"],
        "open_with": [{ "mime": "*/*", "route": "/files/file/{id}" }],
        "share_targets": []
      },
      "bundle": {
        "entry": "/ui/modules/files/index-3f9a.js",
        "css": ["/ui/modules/files/index-77c1.css"],
        "contract": "^1",
        "runtime": "shared",
        "windows": {
          "multi": true,
          "default_size": [880, 600],
          "min_size": [360, 280]
        },
        "backgrounds": [],
        "accepts": ["files/file", "files/folder"]
      },
      "content_reads": []
    }
  ],
  "system_apps": ["search", "settings", "admin"],
  "features": {
    "notifications": true,
    "web_push": true,
    "semantic_search": false
  }
}
```

- `modules` lists the modules enabled for the household (core-foundation's `HouseholdModules`), in dock order (nav entries sorted by `name`), with the surface from `GET /api/v1/household/modules` and the bundle. Modules without a nav entry are still listed (they can be opened through `open_with` or deep links).
- `authorized` is false when the principal lacks `<module>:read` (the shell offers "Allow access", D16).
- `import_map` is the shell's import map (D4), so a host that builds its own page (the General app's webview, mobile-apps) loads shared bundles against the same files. It changes only with `build`.
- `content_reads` repeats the module manifest's declaration of object types whose content it may read (files; for example Photos lists `["files/file"]`), so the household Apps admin can show it (D21).
- `system_apps` contains `admin` when the role is `owner` or `admin`, or the account is an instance admin.
- `features` comes from discovery: notifications when a `notify` provider is present, `web_push` when it advertises a VAPID key, `semantic_search` when `search.semantic_spaces` is non-empty.
- `ETag` = `"<build>-<hash of the body>"`, `Cache-Control: private, no-cache`; `If-None-Match` answers 304.

Bundle entries in the manifest are absolute paths because module code is loaded with `import(entry)`, never through the import map.

### D7. Window manager

State lives in the shell (Svelte 5 runes) and is serialised into the desktop state (D8).

- Desktop area: the viewport minus the dock and the mini-player host. Geometry is CSS pixels relative to the desktop area.
- Opening: a new window gets the bundle's `default_size` (fallback 800×560), clamped to the area, placed at the last opened window's position plus 32 px (cascade), wrapping to the top-left when it would overflow. `multi: false` modules focus their existing window instead.
- Z-order and focus: windows keep a most-recently-used order; focusing raises to the top, sets focused styling (title bar `surface-raised` with `shadow.window` when active, `surface-sunken` with `shadow.window-inactive` otherwise) and moves keyboard focus to the window's last focused element. `document.title` is the focused window's title followed by "· Stube".
- Move: pointer down on the title bar with `setPointerCapture`; the title bar must stay fully inside the area vertically and at least 64 px of it horizontally.
- Resize: invisible edges `size.resize-edge` (8 px) wide on all sides and a corner grip on hover; never below `min_size` (fallback `size.window-min-width` × `size.window-min-height`).
- Snap: releasing a move with the pointer within `size.snap-threshold` (8 px) of the left or right edge snaps to that half, of a corner to that quarter, of the top edge to maximised; a translucent preview (role `color.snap-preview`) shows while hovering. Moving a snapped or maximised window restores its previous size under the pointer.
- Maximise fills the area; double-clicking the title bar toggles. Minimise hides the window (`inert`, not rendered visible) and leaves a dock indicator; restoring returns its geometry and raises it.
- Viewport changes re-clamp every window. At most 24 windows are open; the 25th shows a toast instead of opening.
- Dock item click: no window → open; one → focus or restore; several → a popover listing them. `Mod`+click or middle click opens a new window when `multi` is true.

The window state machine is a pure TypeScript module (`web/shell/src/wm/`) with unit tests; Svelte components only render it.

### D8. Desktop preferences and tab-scoped windows

```sql
-- core/web migration 2
CREATE TABLE core.web_desktops (
  household_id uuid NOT NULL,
  account_id   uuid NOT NULL,
  state        jsonb NOT NULL CHECK (octet_length(state::text) <= 131072),  -- backstop: jsonb's spaced text exceeds the 64 KiB body, never 2×
  version      bigint NOT NULL DEFAULT 1,
  updated_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, account_id));
SELECT core.enable_tenant_isolation('core.web_desktops');
SELECT core.enable_instance_scope('core.web_desktops', ARRAY['SELECT','DELETE']);   -- household purge
```

Account-persistent state document (JSON Schema checked by the server, `v` = 1):

```json
{
  "v": 1,
  "windows": [],
  "order": [],
  "focused": null,
  "dock": { "pinned": ["files", "photos", "music"], "position": "bottom" },
  "preferences": { "theme": "system", "contrast": "system", "motion": "system" }
}
```

Version 1 still accepts the legacy `windows`, `order` and `focused` fields so existing rows remain readable and old clients can be retired without a migration. The shell ignores legacy window fields and writes them empty. Open windows use this tab-session document instead:

```json
{
  "v": 1,
  "account": "<account id>",
  "household": "<household id>",
  "windows": [
    {
      "id": "w_0190…",
      "app": "files",
      "route": "/files/folder/stube:files:folder:0190…",
      "x": 40,
      "y": 32,
      "w": 880,
      "h": 600,
      "state": "normal",
      "snap": null
    }
  ],
  "order": ["w_0190…"],
  "focused": "w_0190…"
}
```

`app` is a module id or `system:<app>`; `route` is module-qualified (D2). At most 24 windows, routes at most 2,048 characters. `x`, `y`, `w`, `h` are the window's geometry when it is neither snapped nor maximised; `state` is `normal` or `minimized`, and `snap` is where the window is snapped or maximised, also while minimised (`left`, `right`, `top-left`, `top-right`, `bottom-left`, `bottom-right`, `maximized`), or null; the shell recomputes those rectangles from the current area.

- `GET /api/v1/ui/desktop`: `core:read`, `User` principals; 200 with the stored state and `ETag: "<version>"`, or 200 with the default state (pinned = enabled modules with nav entries) and no row written.
- `PUT /api/v1/ui/desktop`: `core:write`, `User`; replaces the state and answers 204 with the new `ETag`; optional `If-Match`; `RouteMeta.idempotency = Replay`; body limit 64 KiB (413 `payload-too-large`); schema violations 400 `validation` with pointers.
- REST-only (proposal). Per (household, account) because the module set differs per household.
- Dock and appearance preferences save to `/api/v1/ui/desktop` 2 s after the last change and on `visibilitychange` to hidden, with `fetch(..., { keepalive: true })`; the server document always writes empty `windows` and `order` and a null `focused` value. These preferences remain per account and household.
- The shell stores open windows in `sessionStorage` under a versioned key that includes the signed-in account and household. The browser's tab boundary scopes the layout; a same-tab reload restores it, while a new tab starts empty. A sign-out or missing session clears the tab-scoped layout. A household switch or a different account starts empty for that identity. The shell drops windows of apps no longer in the manifest.
- When the server state cannot be read (an error, or no answer within 5 s), the shell uses defaults and does not save preferences for the rest of the page's life. An unreadable or inaccessible session layout starts empty without blocking preference loading or saving.
- Viewport-only clamps are temporary: the shell keeps the pre-shrink geometry in the tab's session state and restores it when the same tab grows wide enough again. Compact mode leaves desktop geometry untouched; windows opened there receive their default geometry when the tab returns to desktop width.
- Purge: subscriber on `dev.stube.core.household.deleted` deletes the household's rows (`InstanceTx`); subscriber on `dev.stube.core.membership.removed` deletes the departed account's row in that household (`HouseholdTx`).

### D9. Dock, launcher and global search

- Dock (`nav`, toolbar pattern): launcher button, pinned apps, running apps not pinned, then the tray button with the unread count, the mini-player host (desktop), and the account menu (household switcher, Settings, sign out). Position from preferences: bottom, left or right.
- Launcher (`Mod+K` or the launcher button) is a dialog with one search field and two sections. "Apps" filters enabled modules with nav entries and the system apps by name (prefix and substring, case-insensitive). "Results" runs `GET /api/v1/search?query=<q>&limit=8` once the query has two characters, debounced by 200 ms, aborting the previous request. Arrow keys move through both sections; Enter opens the selection (apps open or focus; results open through `ctx.objects.open` with the summary's `deep_link`); "Show all results" opens the Search app with the query (until that app exists, the launcher lists no Search app and shows results itself). Snippets are rendered as text; highlight markers are the only markup interpreted.
- When search answers with a problem, the Results section shows its `title`; Apps keep working.

### D10. Shared event stream and update detection

`jobs-and-events` allows 4 streams per account and client, and every tab of the shell is the same client (`stube-web`). The shell therefore elects one tab with the Web Locks API (`navigator.locks.request("stube-events")`); the holder opens one `EventSource("/api/v1/events?types=dev.stube.core.notification.*")` (cookie-authenticated, D16; `StateChange` entries are always delivered, and the `types` filter adds the notification CloudEvents of notifications-and-outbound) and relays every message over `BroadcastChannel("stube-events")` together with its id. When the holder closes, another tab takes the lock and reconnects with the last relayed id as `Last-Event-ID`. Without Web Locks each tab opens its own stream. `ctx.events.subscribe(["files/file"], cb)` delivers `StateChange` entries for those collections; on `reset` every subscriber is told to resync. CloudEvents go only to the shell's tray, not to modules.

Update detection: the shell refetches the manifest with `If-None-Match` when the stream reconnects, when a tab becomes visible after 5 minutes hidden, and every 30 minutes. A changed `build` shows a persistent notice "Stube was updated" with a Reload action; it never reloads by itself. A module removed from the manifest marks its windows "This app was turned off" and closes them on the next interaction.

### D11. Notifications tray and Web Push

The tray is a popover from the dock listing the household's in-app notifications newest first, paged, with unread state, "Mark all as read", and each entry opening its object or deep link. It reads and updates them through the `notifications-and-outbound` API (Cross-change needs) and updates on the `dev.stube.core.notification.created|read|dismissed` CloudEvents from the shared stream (D10), taking `unread_count` from their data; a new unread notification while the tray is closed shows a toast. The tray also lists the running `ctx.progress` tasks (D3) above the notifications. Without the `notify` provider (`features.notifications` false) the tray button is shown only while a progress task runs, and then lists only tasks.

Web Push: Settings → Notifications → "Notify me on this device" asks for permission inside the click handler, subscribes with the VAPID public key from discovery (`userVisibleOnly: true`) and registers the subscription with the notifications API. `/sw.js` (scope `/`) handles only `push` (show title, body, `tag`, icon) and `notificationclick` (focus an existing shell tab and post the deep link to it, else `clients.openWindow`). The worker opens only same-origin URLs whose path starts with `/app/` or that are exactly `/?open=<global id>` or `/?notifications=<id>` (D2); anything else opens `/`. It caches nothing.

### D12. Background surfaces and the mini-player host

A bundle declares background surfaces (`backgrounds: [{ id: "player", slot: "mini-player", title: "Music player" }]`) and exports their mount functions under `backgrounds`. `ctx.background.start("player", input)` from any window of the module mounts the surface in the shell's mini-player host if it is not running, or passes `input` to `surface.onInput` if it is. The surface keeps running after every window of its module closes, until it calls `surface.close()`, the module's `ctx.background.stop`, or the person dismisses it. One surface occupies the slot; a start from another module replaces the current surface (its `signal` aborts, `unmount` runs). A declaration with `autostart: true` is mounted by the shell at boot, without input and without a window, after the manifest loads; the surface decides whether to show anything (Music restores a saved queue, or closes itself when there is none). At most one bundle per household may declare `autostart` on the `mini-player` slot; when several enabled modules do, the first in dock order wins and the others are logged. The slot is for playback only. The host sits in the dock on `glow-soft` while anything plays (height `size.dock`) on the desktop and above the bottom bar in compact mode, is an F6 region with the surface's `title` as its label, and survives window changes but not a full reload (household switch, update).

Until that host exists, a window that plays tells the shell with `ctx.window.setPlaying` (1.7.0) what it plays, and the shell draws the small player itself: in the dock on the desktop, above the bottom bar in compact mode while another app or Home is in front. The sound stays in the window and ends with it. The background surface stays planned and replaces this for Music when it lands.

### D13. Drag and drop

- Payload MIME type `application/x-stube-object`, JSON:
  `{"v":1,"items":[{"id":"stube:files:file:0190…","type":"files/file","title":"IMG_0001.jpg","mime":"image/jpeg"}],"source":{"module":"files","window":"w_…"}}`.
  The same drag also sets `text/uri-list` (absolute `/app` URLs from each item's deep link when known) and `text/plain` (titles, one per line) for drops outside Stube.
- `ctx.dnd.pointerDrag` is `true` where pointer dragging works (the desktop) and `false` in compact mode, the share page and hosts that answer `draggable` and `dropTarget` as unsupported (D3); modules hide drag affordances then.
- `ctx.dnd.draggable(el, getPayload, { label })` sets `draggable`, fills `dataTransfer` on `dragstart` and sets `effectAllowed` from the source's allowed effects (`copy`, `move`, `link`).
- `ctx.dnd.dropTarget(el, { label, accept: ["files/file", "photos/*"], effects, onDrop(payload, effect) })` highlights (role `drop-target`) only while a drag with an accepted type is over it. The shell parses and validates the payload before `onDrop`: version 1, 1 to 1,000 items, at most 256 KiB, every `id` a syntactically valid global id whose `<module>/<type>` equals `type`. Invalid payloads are dropped silently.
- The payload is a hint, never authority: the target module performs the action through its own API, which checks authorization on the IDs.
- Keyboard and single-pointer alternative (WCAG 2.5.7): `ctx.dnd.offer(payload)` (for example from a selection's context menu, or `Mod+Shift+S`) opens the shell's "Send to…" dialog listing the labels of drop targets currently registered in other open windows that accept every item's type, with the effect choices; choosing one calls that target's `onDrop`.
- Files dropped from the operating system onto the desktop background open a picker of enabled modules whose `share_targets` match their MIME types; the chosen module opens a window with `intent = { kind: "share", files }`. Dropping elsewhere outside a drop target is ignored, and the browser never navigates to a dropped file.

### D14. Keyboard model and accessibility

Shell shortcuts (`Mod` = Ctrl, ⌘ on Apple platforms); modules cannot override them, and the shell ignores them while focus is in a text field except `Mod+K`, `F6`, `Shift+F6` and `Escape`:

| keys                          | action                                                                                                                                                 |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `Mod+K`                       | open launcher (search)                                                                                                                                 |
| `F6` / `Shift+F6`             | next / previous region: dock, focused window, mini-player, tray (when open)                                                                            |
| ``Alt+` `` / ``Alt+Shift+` `` | next / previous window in MRU order                                                                                                                    |
| `Alt+1` … `Alt+9`             | open or focus the n-th dock app                                                                                                                        |
| `Alt+Shift+↑` / `↓`           | maximise / restore, then minimise                                                                                                                      |
| `Alt+Shift+←` / `→`           | snap left / right half                                                                                                                                 |
| `Alt+Shift+W`                 | close the focused window                                                                                                                               |
| `Alt+Shift+Space`             | window menu (Move, Resize, Snap, Minimise, Maximise, Close); Move and Resize then use arrow keys (10 px, `Shift` 1 px), Enter confirms, Escape cancels |
| `Mod+Shift+S`                 | "Send to…" for the current selection (modules that support it)                                                                                         |
| `Mod+/`                       | keyboard shortcuts overview                                                                                                                            |
| `Escape`                      | close the topmost popover, menu or dialog                                                                                                              |

Semantics: each window is a `section` with `role="region"` and `aria-labelledby` its title; the dock is `nav` with `aria-label="Dock"` using the toolbar pattern (roving `tabindex`, arrows); the tray and launcher are dialogs; a polite live region announces window open, close, focus, snap and new notifications; minimised windows are `inert`. Closing a window moves focus to the next window in MRU order, else to Home's heading (change `web-home`), else to the dock. Tab follows DOM order inside a window and does not wrap; F6 leaves it, so no keyboard trap exists. Focus rings use `--focus-ring` (D20) and are always visible for keyboard focus (`:focus-visible`). `prefers-reduced-motion` or the preference turns every window and popover movement into a fade of at most `duration.fast` and stops skeleton shimmer; `prefers-contrast: more` or the preference selects the high-contrast token set; touch targets are at least `size.touch-target` (44 px) in compact mode and `size.target-min` (24 px) otherwise.

Checks: `vitest-axe` on every shared component and system-app view; Playwright runs axe-core on the desktop, the launcher, the tray and each system app with zero violations of WCAG 2.2 A and AA rules, and drives every shortcut in the table.

### D15. Compact mode

When the viewport is narrower than `size.breakpoint-compact` (720 px), checked with `matchMedia` and live:

- One app is shown full screen (`window.presentation = "fullscreen"`); a bottom bar holds Home (the launcher as a full page), an app switcher listing open windows (several windows of one module are listed separately), the tray and the account menu; the mini-player host sits above the bottom bar.
- Each app navigation pushes a history entry, so the browser and system back gestures go back inside the app and then to the switcher. On the desktop the URL reflects the focused window with `replaceState`.
- Drag and drop between windows is unavailable; "Send to…" (D13) is the path.
- The server-persistent window layout is never read or written in compact mode; dock and preference changes from Settings still save. The tab-scoped layout remains available as the switcher list in MRU order, and the phone's screen does not clamp its geometry. Switching from compact to desktop width restores the saved geometry plus windows opened in compact mode at default geometry, then saves the resulting tab layout.
- Touch targets use `size.touch-target`.

### D16. Browser sessions (BFF)

Following the IETF browser-based-apps BCP's backend-for-frontend pattern:

**Client.** Identity preregisters `stube-web` (amendment I1): first-party, confidential, redirect URI exactly `<public_url>/bff/callback`, grants `authorization_code`, `refresh_token`, token exchange. Its client authentication is in-process only: `stube-web` reaches identity's grant code through `WebTokenService` (amendment I2), and `/oauth/token`, `/oauth/revoke` and `/oauth/introspect` answer `invalid_client` for it, so an intercepted code or refresh token is useless over HTTP.

**Login** (`GET /bff/login?return_to=<path>&mode=redirect|popup&purpose=household|step_up|scope|admin`):

1. Validate `return_to` with `validate_return_to`, which every BFF redirect (login, callback, handoff) uses; anything it refuses becomes `/`:
   - at most 2,048 bytes of printable ASCII: no control characters, spaces or `\`;
   - split at the first `?` or `#`; the path part must start with a single `/`, must not contain `//`, and must not contain a percent-encoded `.`, `/` or `\` (`%2e`, `%2f`, `%5c` in any case), so encoded dot-segments and separators never reach the check;
   - no path segment may be `.` or `..`; as a second guard, RFC 3986 §5.2.4 `remove_dot_segments` applied to the path must return it unchanged;
   - the path must then be exactly `/` or `/app`, or start with `/app/` (the handoff also allows exactly `/bff/handoff/done`).
   The 303 `Location` is the validated string itself; it is never decoded or rebuilt afterwards, so what the browser resolves is what was checked.
2. Generate `state` (32 bytes), PKCE verifier, `nonce`; seal `{state, verifier, nonce, purpose, mode, return_to, exp}` (plus, for every purpose but `household`, the SHA-256 of the `__Host-stube_web` cookie the login request carried, because the callback may arrive without that `SameSite=Strict` cookie) with `Sealer::derive("stube/web-flow/v1", …)` into cookie `__Host-stube_web_flow_<first 8 chars of state>` (HttpOnly, Secure, SameSite=Lax because the callback may arrive through a cross-site redirect chain from an upstream identity provider, Path=/, Max-Age 600). No database row before authentication. At most 3 flow cookies; older ones are cleared.
3. Redirect to `/oauth/authorize` with `client_id=stube-web`, `response_type=code`, PKCE S256, `resource=<public_url>/api`, scopes: `openid profile email offline_access core:read core:write core:admin` plus `<m>:read <m>:write` for every instance-enabled module (household purposes) or `openid instance:admin` (admin); `max_age=0` for `step_up` and `admin`.

**Callback** (`GET /bff/callback`): match the flow cookie by `state`, exchange the code through `WebTokenService` with the verifier, validate the ID token `nonce` and `sub`, then:

- `household`: create a web session row and set `__Host-stube_web` (256 random bits, HttpOnly, Secure, SameSite=Strict, Path=/, Max-Age = absolute lifetime); only the SHA-256 is stored.
- `step_up`, `scope`: replace the household token family of the session the flow names (revoking the old family).
- `admin`: store the admin family next to the household family, replacing and revoking an earlier admin family.
- The grant must be of the session's account and, for `step_up` and `scope`, bound to its household, or for `admin` carry `instance:admin` without one; a grant that does not fit, or is not stored, is revoked. The exchange and the store run to their end even if the request is dropped. Cached access tokens carry their family's `sid`, so a family replaced through another process is not served from a stale cache.
- `mode=redirect`: 303 to `return_to`. `mode=popup`: a minimal page whose static script posts `{type: "stube-bff", purpose, ok}` on `BroadcastChannel("stube-bff")` and closes the popup.
- Errors (missing or expired flow cookie, `state` mismatch, OAuth error such as `access_denied` for an account without a household) render a generic page with "Try again" and, for `access_denied`, the reason that no household membership exists.

```sql
-- core/web migration 1
CREATE TABLE core.web_sessions (
  id uuid PRIMARY KEY,                                  -- UUIDv7
  token_hash bytea NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
  account_id uuid NOT NULL REFERENCES core.accounts ON DELETE CASCADE,
  household_id uuid,                                    -- bound household of the household family
  refresh_sealed bytea, sid uuid, scopes text[] NOT NULL DEFAULT '{}', auth_time timestamptz,
  admin_refresh_sealed bytea, admin_sid uuid, admin_auth_time timestamptz,
  csrf_secret bytea NOT NULL CHECK (octet_length(csrf_secret) = 32),
  created_at timestamptz NOT NULL, last_seen_at timestamptz NOT NULL,
  idle_expires_at timestamptz NOT NULL, absolute_expires_at timestamptz NOT NULL,
  user_agent text, ip inet);
CREATE INDEX web_sessions_expiry ON core.web_sessions (idle_expires_at);
SELECT core.enable_instance_scope('core.web_sessions', ARRAY['SELECT','INSERT','UPDATE','DELETE']);
```

Refresh tokens are sealed with `Sealer::seal("stube/web-session/v1", id, …)`, those of the admin family with purpose `stube/web-session/admin/v1`, so neither column's token opens as the other's. Access tokens are cached only in process memory per session and family, refreshed 60 s before expiry. Lifetimes: idle 14 days (`last_seen_at` written at most every 5 minutes), absolute 90 days (identity's refresh family bound); a sweeper deletes expired rows hourly in an `InstanceTx`.

**Refresh serialisation.** Identity keeps only the last answer when one refresh token is used concurrently, and revokes the family when an earlier answer is used (identity Decision 5a). Every refresh for a session therefore runs under `SELECT … FOR UPDATE` on its row plus an in-process single-flight per session, re-reads the sealed token after taking the lock, and stores the rotated token before releasing it. `invalid_grant` deletes the family (and the session when it was the household family); the next request answers 401.

**API authentication** (gateway amendment A1): `/api` REST routes accept the cookie when no `Authorization` header is present. `WebSessionAuthenticator::authenticate(cookie, method, path)` returns the cached or refreshed access token of the household family, or of the admin family for paths under `/api/v1/admin/` (a session without one uses its household family, which the route's `instance:admin` scope check refuses with 403), plus the session's CSRF secret; a session past its idle or absolute expiry is deleted and answers 401; the gateway then runs its normal `TokenVerifier` path, so principals, scopes, household binding and step-up checks are unchanged. A request with an `Authorization` header ignores the cookie. `/dav/` protocol routes and `/mcp` never read it.

**CSRF** (gateway amendment A2): for cookie-authenticated requests, a `Sec-Fetch-Site` other than `same-origin` or `none` makes the gateway ignore the cookie (the request is anonymous); `none` is honoured only for `GET` and `HEAD`. Unsafe methods additionally need `X-Stube-CSRF` equal to `base64url(HMAC-SHA256(csrf_secret, "stube-web-csrf"))` (constant-time compare) and, when `Sec-Fetch-Site` is absent, an `Origin` equal to the origin of `public_url`; otherwise 403 `urn:stube:problem:web:csrf-failed`. `SameSite=Strict` stops other sites; the `Sec-Fetch-Site`/`Origin` rule also stops sibling subdomains, which count as same-site.

**Session endpoint.** `GET /bff/session` → 200 `{account_id, household_id, display_name, role, scopes, csrf_token, admin: {active, auth_time} | null, idle_expires_at}` (`role` is the account's role in the bound household, `scopes` those of the household family; the shell hands both to modules as `SessionInfo`, D3), or 401 `unauthenticated`. The shell calls it at boot (the shell document itself needs no cookie, so a cross-site link into `/app/…` still loads, and the same-origin fetch then carries the Strict cookie).

**Household switch.** `POST /bff/household {"household_id"}` (CSRF required) exchanges the refresh token for the target household through `WebTokenService::switch_household` (identity's token exchange), stores the rotated family and answers 200 `{household_id}`; the shell then reloads. Switching to the bound household answers 200 without an exchange, which makes retries safe. A household the account does not belong to answers 404 `not-found` (identity's `invalid_target` is not exposed).

**Step-up, admin and scope.** A `step-up-required` problem, a request needing the admin family without one, or `insufficient_scope` for a module listed in the manifest makes the shell show a dialog ("Confirm it's you", "Sign in as administrator", "Allow access to Music") whose button opens `/bff/login?mode=popup&purpose=…`. When the popup reports success on `BroadcastChannel("stube-bff")`, the shell retries the original request once, with a fresh `Idempotency-Key`: the refused attempt's 4xx response is stored under the old key (api-gateway idempotency) and would be replayed. Until the popup reports, the shell keeps listening. `closed` does not say that the person gave up, because the `Cross-Origin-Opener-Policy` of the shell and of upstream sign-in pages cuts the popup off and makes it look closed. So when the person comes back to the shell's window and the popup looks closed, a dialog says that Stube is waiting and offers Cancel, the only thing besides an answer that ends the wait. On `/api/v1/admin/` a request needs the admin family when it answers 401, or 403 `insufficient_scope` for `instance:admin` (the household family was used). If the popup cannot open, the shell saves the desktop state and uses `mode=redirect` with `return_to` set to the current deep link.

**Sign-out.** `POST /bff/logout` (CSRF required) revokes both families through `WebTokenService::revoke`, ends identity's browser login session (amendment I5), deletes the row, clears `__Host-stube_web` and answers 204; without a valid cookie it answers 204 too, so retries are harmless. Deleting the `stube-web` grant in `GET /api/v1/me/sessions` (identity) ends the web session at its next refresh; access tokens die with the family through identity's revoked-sid check (≤ 30 s).

**Shell client behaviour.** `ctx.api.fetch` sends same-origin requests with `credentials: "same-origin"`, `X-Stube-CSRF`, and a fresh `Idempotency-Key` (`crypto.randomUUID()`) on unsafe methods; it retries network failures of keyed requests twice with the same key. A 401 from the API or `/bff/session` shows a "Signed out" overlay whose button saves nothing and redirects to `/bff/login?return_to=<deep link>`.

### D17. TypeScript SDK

- `@stube/sdk` (framework-neutral, no runtime dependency): contract types (D3), `CONTRACT_VERSION`, `ProblemError` (`type`, `title`, `status`, `detail`, `errors` with JSON pointers), `parseObjectPayload`/`serializeObjectPayload` (D13), `isGlobalId`, and route pattern matching for `ClientSurface` routes.
- `@stube/sdk/client`: `createApiClient<Paths>(ctx.api)`, a small client over the generated types that delegates to `ctx.api.fetch` (CSRF, idempotency) and turns `application/problem+json` into `ProblemError`. It is no shared specifier: each module bundles it, so it takes nothing from the shell's initial budget.
- `@stube/sdk/openapi`: `paths` and `components` types generated by `openapi-typescript` from `server/openapi.json` into `web/packages/sdk/src/generated/openapi.d.ts`. `make api-client` regenerates it next to the Dart client; `make api-check` diffs it. Module authors type their client with `createApiClient<paths>` and use paths under `/api/<module>/v1/…`.
- `stube/generated-client` (ESLint) flags a hand-written `/api/…` path, a use of a constant that holds one, and a helper call that takes an HTTP method. Every one fails, and `scripts/check-api-ratchet.py` refuses an `eslint-suppressions.json` that excuses one. A request that stays hand-written (bytes, uploads, links) disables the rule on its line with the reason.
- Testing kit `@stube/sdk/testing`: `createTestContext(overrides)` returning a fake `ModuleContext` with recorded calls, so module UIs unit-test `mount` without a shell.
- Native Apple apps use `clients/swift/StubeAPI`, which needs only Foundation. The generator of the Dart client emits it, for the operations in `swiftOperations`, so an app does not carry the whole API. Downloads of bytes get a request only: the app runs them with its own ranges and session. Apple's `swift-openapi-generator` was rejected: it adds three runtime packages and a Swift toolchain to `make api-client`. Times and enums stay strings, so a value from a newer server does not fail an answer.
- Alternatives: `openapi-generator` TypeScript targets emit classes and need a JVM; Orval brings a React Query bias. `openapi-typescript` emits types only. `openapi-fetch` was planned on top of it and dropped: it builds a `Request`, whose body is a stream the host cannot send again after a network failure.

### D18. Vite plugin

`stube({ id, contract: "^1", runtime: "shared" | "bundled", windows, backgrounds, accepts, budget })` configures a library build of `src/index.ts`:

- `shared`: externalises the shared specifiers (list shipped in `@stube/sdk/shared-specifiers.json`, generated by the shell build) and records the resolved Svelte version; fails when it differs from the version in that list.
- `bundled`: externalises only `@stube/sdk`.
- Import allow-list: fails on imports of `web/shell` sources, of `/assets/` or `/ui/` URLs, and of bare `svelte/*` subpaths the shell does not map.
- Sets Svelte `compilerOptions.css = "external"`, content-hashed file names, ES2022 target.
- Writes `dist/stube-bundle.json` (D5 metadata plus the file list).
- Budget: gzip size of the entry chunk plus its static imports; default 60 KB for modules, 80 KB for the shell's initial load (prototype: 63 KB for shell + Svelte + Files); exceeding fails the build.
- Dev server: proxies `/api`, `/bff` and `/ui` to `STUBE_DEV_SERVER`, and serves the module from source for a shell started with `[web] dev_origins`.

### D19. Design tokens, fonts and icons

The visual design is the Claude Design handoff in `docs/design/` (branch `design/mvp`): `tokens.json`, one DTCG Format Module 2025.10 file whose `$value` is the Day theme and whose `$extensions["dev.stube.modes"].dark` holds the Evening value, and `README.md` with the decisions (fonts, icons, the mini-player in the dock). `docs/design/tokens.json` is the only place where design values are edited; `design/tokens/` stays the build source and is derived from it.

- Build source, `design/tokens/*.tokens.json`:
  - Imported (generated by `make tokens-import`, never edited by hand): `base.tokens.json` holds every token without a dark value (font families, typography, space, radius, size, durations, easings, layers, opacity, `on-media`, the `app-*` tiles, `shadow.focus-ring`); `semantic.light.tokens.json` holds the Day `$value` of every token with a dark value; `semantic.dark.tokens.json` holds its Evening value. Names, `$type`, `$description` and the 2025.10 object forms (`{colorSpace, components, hex, alpha?}`, `{value, unit}`) are copied unchanged; aliases such as `{color.surface}` in `shadow.focus-ring` stay aliases and resolve per theme.
  - Hand-written, only for what the handoff does not cover, and only as aliases to handoff tokens or plain dimensions: `shell.tokens.json` (`color.snap-preview` → `{color.accent-soft}`, `color.drop-target` → `{color.accent-soft}`, `color.drop-target-line` → `{color.accent}`, `size.touch-target` 44 px, `size.target-min` 24 px, `size.snap-threshold` 8 px, `size.breakpoint-compact` 720 px, `layer.desktop`, `layer.drag`) and `semantic.contrast-more.tokens.json` (overrides for `prefers-contrast: more`, for example `color.ink-muted` → `{color.ink}`, `color.line` → `{color.line-strong}`). A hand-written file may not define a name the handoff defines.
- Roles are the handoff's names; they are the API, and the README lists their use: colours `desktop`, `desktop-tile`, `surface`, `surface-raised`, `surface-sunken`, `surface-hover`, `line`, `line-strong`, `edge`, `ink`, `ink-muted`, `ink-disabled`, `accent`, `accent-hover`, `on-accent`, `accent-soft`, `accent-ink`, `glow`, `on-glow`, `glow-soft`, `glow-ink`, `focus`, `success`/`warning`/`info` with `-soft`, `danger`, `on-danger`, `danger-soft`, `scrim`, `media`, `on-media`, `app-{files,photos,music,search,settings}`; `font.family.{sans,mono}`; `typography.{display,title,heading,body,body-touch,body-strong,label,meta,code}`; `space.{1,2,3,4,5,6,8,10,12,16}`; `radius.{xs,sm,md,lg,xl,full}`; `size.{control-sm,control-md,control-lg,titlebar,dock,icon-sm,icon-md,icon-lg,resize-edge,window-min-width,window-min-height}`; `shadow.{rest,window-inactive,window,overlay,focus-ring}`; `duration.{fast,base,slow}`; `easing.{standard,enter,exit}`; `layer.{window,dock,menu,modal,toast}`; `opacity.disabled`; plus the shell roles above. Shell use: active title bar `surface-raised`, inactive `surface-sunken`; windows and overlays draw a 1 px `edge` outline; `glow*` is reserved for what is alive now (the mini-player, now-playing marks, unread dots, the active app's dock mark).
- Generation (`make tokens`, a small TypeScript generator in `web/tools/tokens`; Style Dictionary was dropped because every 2025.10 value form (colour, dimension, duration, shadow, typography objects) needed a custom transform, which left it little to do), with the README's names:
  - CSS `web/packages/tokens/dist/tokens.css`: `color.<name>` → `--<name>`, `space.<n>` → `--space-<n>`, `radius.<n>` → `--radius-<n>`, `size.<name>` → `--<name>`, `shadow.<name>` → `--shadow-<name>` (`shadow.focus-ring` → `--focus-ring`), `duration.<n>` → `--duration-<n>`, `easing.<n>` → `--easing-<n>`, `layer.<n>` → `--layer-<n>`, `opacity.<n>` → `--opacity-<n>`, `font.family.*` → `--font-sans`/`--font-mono`; light values on `:root, [data-theme="light"]`, dark on `[data-theme="dark"]` and in `@media (prefers-color-scheme: dark) { :root:not([data-theme="light"]) }`, the contrast set under `[data-contrast="more"]` and `@media (prefers-contrast: more)`. Typography tokens become classes (`.display`, `.body`, …) in `typography.css`, which the shell also adopts into every window's shadow root because classes do not inherit. Each text style is also a `--type-<name>` `font` shorthand plus `--type-<name>-tracking` (letter-spacing, which `font` cannot carry) in `tokens.css`, because custom properties do inherit into shadow roots; `@stube/ui` components use these. The names match the design system artifact's `tokens.css`, so its reference CSS works unchanged.
  - TypeScript `web/packages/tokens/dist/tokens.ts` (names and resolved values per theme).
  - Dart `clients/packages/stube_tokens/lib/src/tokens.g.dart`, pure Dart: `StubeColors.light`/`StubeColors.dark` with camelCase fields (`surfaceRaised`, `int` ARGB), `StubeText` (`TextStyle` data as plain values), dimensions as `double`, `Duration`, cubic control points, so `stube_ui` (mobile-apps) builds `ThemeData` and `ThemeExtension`s without default Material colours.
- Checks (fail `make tokens-check`): a fresh import of `docs/design/tokens.json` equals the committed imported files (sync), naming the first differing token; hand-written files define no handoff name and alias only existing tokens; every role resolves in light, dark and more-contrast; no alias cycles; generated outputs equal the committed ones; contrast pairs from `design/tokens/contrast-pairs.json` per theme, which lists every text and ground pair named in a handoff `$description` (text ≥ 4.5:1; `line-strong`, `focus` on every surface including `accent-soft`, and `glow` marks ≥ 3:1; WCAG 2.x relative luminance).
- Fonts: Atkinson Hyperlegible Next (variable, weights 200–800, latin and latin-ext subsets) for all text and Atkinson Hyperlegible Mono (variable, latin) for paths and codes, SIL Open Font License 1.1. The woff2 files are vendored in `web/packages/tokens/fonts/` with `OFL.txt` and `fonts.lock.json` (source family on Google Fonts, file name, SHA-256); `tokens-check` verifies the hashes and the licence file. The shell serves them as content-hashed `/assets/` files (`font-src 'self'`, no font CDN at runtime), declares `@font-face` with `font-display: swap` and `unicode-range` per subset, and preloads the latin Next file. `stube_tokens` exports the family names, and the Flutter apps bundle the same files (mobile-apps). No size below 13 px exists in the scale.
- Icons: Lucide (ISC licence), from the `lucide-static` package pinned in the pnpm catalog. `design/icons/icons.json` maps each Stube icon name to a Lucide name (for example `files` → `folder`, `photos` → `image`, `admin` → `shield`, `close` → `x`, `minimize` → `minus`); icons Lucide lacks live in `design/icons/custom/<name>.svg`, drawn on Lucide's 24 px grid with round caps and joins. The generator rewrites every icon to `stroke="currentColor"`, `fill="none"` and `stroke-width="1.75"`, and checks it (24×24 `viewBox`, no literal colours, scripts, event attributes or external references). Outputs: an SVG sprite and an `IconName` union in `@stube/tokens`, `stube_sdk::icons::NAMES` (Rust, for the `ClientSurface` and `ObjectSummary.icon` validators, amendment C4) and `icons.g.dart` (name → SVG source) in `stube_tokens`; Lucide's ISC notice ships next to both packages. Icons render at `size.icon-sm|md|lg` (16, 20, 24 px). The initial set covers the system and MVP apps (`files`, `photos`, `music`, `search`, `settings`, `admin`) and shell controls (`close`, `minimize`, `maximize`, `restore`, `menu`, `chevron-*`, `bell`, `household`, `user`, `play`, `pause`, `next`, `previous`, `upload`, `download`, `share`, `trash`, `lock`, `key`, `check`, `info`, `warning`, `error`). No emoji.

### D20. Shared components (`@stube/ui`)

Behaviour and accessibility are specified; looks come from tokens and follow the handoff README and the design system artifact's component pages. Each component covers default, hover, `:focus-visible`, active, disabled and, where relevant, loading and error states, and follows the matching WAI-ARIA Authoring Practices pattern: `Button`, `IconButton` (label required), `Switch`, `Checkbox`, `RadioGroup`, `TextField` (label, description, error text tied by `aria-describedby`; errors mapped from a problem's JSON pointers), `Select` (listbox), `MenuButton`/`Menu`, `Dialog` (modal, focus trap, `Escape`, focus return), `Popover`, `Tooltip`, `Tabs`, `Toolbar` (roving tabindex), `ListView` and `GridView` (virtualised; one tab stop; single and multiple selection with arrows, Home/End, PageUp/PageDown, Shift and `Mod` extension, type-ahead; usable as drag sources), `Breadcrumbs`, `ProgressBar`, `Spinner`, `EmptyState` (one icon in a soft tile), `ProblemView` (renders `title` and `detail`, chosen by problem `type`, never by status alone) and `SchemaForm` (D21).

Shared rules: the focus indicator is `box-shadow: var(--focus-ring)` (a 2 px gap in the surface colour, then 2 px `focus`), so it follows rounded corners and stays ≥ 3:1 on selected rows; text uses the typography classes (or, inside components, the `--type-*` properties), with `body-touch` in compact mode; window chrome uses monochrome icon buttons (Close turns `danger-soft` on hover) and no coloured window dots; status is never shown by colour alone (icon and word with every status colour); `glow*` roles may be used only by the components the reservation in D19 names, which an ESLint rule (`stube/glow-allow-list`) enforces with an allow-list of their directories: `web/shell/src/dock/`, `web/shell/src/mini-player/`, `web/packages/ui/src/now-playing/` and `web/packages/ui/src/unread/`; motion uses `duration-*` and `easing-*`, and under `prefers-reduced-motion` every movement becomes a fade of at most `duration.fast`.

### D21. System apps

System apps live in the shell build as lazy chunks, implement the same `mount(el, ctx)` contract with ids `system:settings`, `system:admin`, `system:search`, and call only public REST endpoints. Two exceptions, both added by the shell to the context of `system:settings` windows only. First, Appearance changes the desktop state the shell owns and saves, so the shell adds `appearance` (current choices, `set`, and whether the desktop is saved). A change applies at once and is saved with the next desktop save (D8); a separate `PUT /api/v1/ui/desktop` from Settings would be overwritten by the shell's own saves. As with the layout, the last tab to save wins, so another open tab can restore the choices it loaded. Second, switching households and leaving the current one reload or leave the page, so Households uses the account menu's actions (`account`: `switchTo`, `signOut`); they ask the open windows' close guards first, as the account menu does.

`SchemaForm` renders JSON Schema 2020-12 for settings: `object` with `properties` (fieldsets), `string` (text; `enum` → select; `format` `email`/`uri`/`date`), `boolean` (switch), `integer`/`number` (with `minimum`/`maximum`), arrays of `enum` (checkbox group), `title`/`description`/`default`. Anything else is shown read-only as JSON with a note. Changes are sent as a JSON Merge Patch of changed keys; `validation` problems map back to fields by pointer.

| app                             | section                      | endpoints                                                                                                                                                                          |
| ------------------------------- | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Settings                        | Profile                      | `GET/PATCH /api/v1/me`                                                                                                                                                             |
|                                 | Security                     | `/me/passkeys` (+ registration), `/me/password`, `/me/recovery-codes`, `/me/federated-identities`, `/account/link/{provider}` page                                                 |
|                                 | Sessions and devices         | `GET/DELETE /me/sessions`                                                                                                                                                          |
|                                 | App passwords and tokens     | `/me/app-passwords`, `/me/tokens` (secrets shown once; client URLs from discovery `protocols`)                                                                                     |
|                                 | Households                   | `GET /me/households`, `POST /bff/household`, leave via `DELETE /household/members/{own id}`, `POST /households` when allowed                                                       |
|                                 | Appearance                   | desktop state `preferences`                                                                                                                                                        |
|                                 | Notifications                | Web Push on this device (D11); preferences from notifications-and-outbound                                                                                                         |
|                                 | Apps                         | per enabled module with a `SettingsSchema`: `GET /settings/{m}?include=schema`, `PATCH /settings/{m}/account`, `/household` (editable with manage permission, read-only otherwise) |
|                                 | My data                      | `POST /exports` (account), `GET /exports/{id}`; delete account `DELETE /me`                                                                                                        |
|                                 | Storage                      | `GET /storage/usage`: the caller's used bytes, reserved bytes and quota as a meter; household totals only when the response carries them (manage permission)                       |
| Admin (household; owner, admin) | Overview                     | `GET/PATCH /household`, `GET /storage/usage`; delete household (owner)                                                                                                             |
|                                 | Members                      | `GET /household/members`, `PATCH`/`DELETE /household/members/{id}`                                                                                                                 |
|                                 | Invitations                  | `GET/POST/DELETE /household/invitations` (link; optional email field, notifications-and-outbound group 14: `email: "queued"`, or 503 `mail:not-configured`)                     |
|                                 | Apps                         | `GET /household/modules`, `PUT /household/modules/{id}`, `DELETE /household/modules/{id}/data` (owner, typed confirmation); each app's `content_reads` ("Can read: Files")       |
|                                 | Storage                      | `GET /storage/quotas`, `PUT/DELETE /storage/quotas/accounts/{id}`                                                                                                                  |
|                                 | Search                       | `GET/PUT /search/settings`, `POST /search/reindex`, `GET /search/reindex/{id}`                                                                                                     |
|                                 | Sign-in rules, audit, export | `/household/join-rules`, `GET /household/audit/recoveries`, `POST /exports` (household, owner)                                                                                     |
| Admin (instance; admin family)  | Accounts                     | `GET /admin/accounts`, `PATCH /admin/accounts/{id}`, `POST /admin/accounts/{id}/recovery-link`                                                                                     |
|                                 | Households                   | `GET/POST /admin/households`, `PATCH /admin/households/{id}`, `PUT/DELETE /admin/households/{id}/quota`, `GET /admin/storage`                                                      |
|                                 | Identity providers, clients  | `/admin/identity-providers`, `GET/PATCH /admin/join-rules`, `GET/DELETE /admin/clients`                                                                                            |
|                                 | System                       | `GET /admin/system` (status, key-backup banner, `rollback_window_ends_at`), `POST /admin/system/key-backup-acknowledgement` (step-up) (distribution)                               |
|                                 | Mail                         | `GET /admin/mail` (status, 24-hour counts), `POST /admin/mail/test` (step-up) (notifications-and-outbound)                                                                         |
|                                 | External storage             | `GET /admin/files/mounts`, `PUT /admin/files/mounts/{id}/households` (files); shown when Files is instance-enabled                                                                 |
| Search                          |                              | `GET /api/v1/search` with `query`, `type`, `facet.*`, `mode`, `updated_after`, `updated_before`, `cursor`; URL `/app/system/search?q=…`                                            |

Admin sections are hidden when the role or flag does not allow them, but the server's answer decides: a `forbidden` problem renders `ProblemView` in place. A section whose endpoint answers 404 (the providing crate is absent, such as Files for External storage) is hidden.

Instance Admin details:

- **System.** A banner stays at the top of every instance Admin section while `key.backup.acknowledged` is false, linking to System. System shows the status fields from distribution's `GET /api/v1/admin/system` (version, database, migrations, backups and `rollback_window_ends_at` as a local date) and an "I have stored the key backup" action that sends the newest key fingerprint shown as `{"fingerprint"}` to `POST …/key-backup-acknowledgement`; a 401 `step-up-required` problem runs the step-up popup (D16) and retries once with the same `Idempotency-Key`; 409 `conflict` (key rotated meanwhile) reloads the status.
- **Mail.** Shows `GET /api/v1/admin/mail` (`configured`, host, port, security, sender, 24-hour counts, `last_error_code`; never credentials) and "Send test email", which posts `POST /api/v1/admin/mail/test` (step-up, sent to the admin's own verified address) and shows "Sent" or the problem's title, for example 502 `urn:stube:problem:mail:delivery-failed` with its `reason` or 503 `urn:stube:problem:mail:not-configured`.
- **External storage.** Lists Files' mounts (`id`, label, read-only flag, status, allowed households) and edits the allowed households with a multi-select of `GET /admin/households`, sent as `PUT …/households {"households": [...]}` with an `Idempotency-Key`. Host paths are never shown; mount ids match `^[a-z0-9][a-z0-9-]{0,23}$`. Households configured in the server file are shown locked, because the stored list is unioned with them.

Settings → Storage is the member-facing usage indicator: a meter of used and reserved bytes against the account quota (or "No limit"), refreshed when the section opens; a 429 or 5xx problem shows its title instead.

### D22. Problem types

| type                                       | status | where                                                            |
| ------------------------------------------ | ------ | ---------------------------------------------------------------- |
| `urn:stube:problem:web:csrf-failed`        | 403    | gateway CSRF layer (A2), `/bff` mutations                        |
| `urn:stube:problem:unauthenticated`        | 401    | `/bff/session`, cookie requests without a valid session          |
| `urn:stube:problem:forbidden`              | 403    | non-`User` principals on ui endpoints, missing scope             |
| `urn:stube:problem:household-required`     | 403    | ui endpoints with an instance-admin token                        |
| `urn:stube:problem:not-found`              | 404    | `POST /bff/household` for a foreign household                    |
| `urn:stube:problem:validation`             | 400    | desktop state schema violations, malformed `/bff/household` body |
| `urn:stube:problem:precondition-failed`    | 412    | `PUT /ui/desktop` with a stale `If-Match`                        |
| `urn:stube:problem:payload-too-large`      | 413    | desktop state over 64 KiB                                        |
| `urn:stube:problem:idempotency-key-reused` | 422    | `PUT /ui/desktop` with a reused key and a different body         |
| `urn:stube:problem:unauthenticated`        | 401    | `POST /bff/handoff` without a valid bearer token (D28)           |
| `urn:stube:problem:forbidden`              | 403    | `POST /bff/handoff` from a client other than `stube-app`, without `core:read`, or by a link principal |
| `urn:stube:problem:rate-limited`           | 429    | `POST /bff/handoff` over 10 codes per account per minute         |

`GET /bff/handoff` and the share page are browser navigations: their failures render pages, not problem documents.

The `web` namespace needs `web` to be a reserved module id (amendment C1).

### D23. Data, events and portability

- Owned: `core.web_sessions` (instance scope, credentials), `core.web_desktops` (tenant), `core.web_handoffs` (instance scope, D28). Migrations `core/web` 1 to 4, forward-only and schema-only.
- CloudEvents emitted: none. Consumed: `dev.stube.core.household.deleted` (delete desktops of the household), `dev.stube.core.membership.removed` (delete the account's desktop in that household). Web sessions need no subscriber: a revoked family fails at its next refresh, and identity's verifier rejects its access tokens.
- Portability: desktop state is presentation state, excluded from exports like idempotency records; web sessions and handoff codes hold credentials and are never exported. Nothing new lands on disk; bundles are embedded in the binary.
- SDK surface: `WebBundle` is additive and part of Rust module contract 1.0.0, because it landed before the first release (D4); the web contract starts at 1.0.0; `stube_tokens` is a new Dart package.

### D24. Amendments to core changes

Implemented by task groups of this change; the owning changes' folders are not edited.

- **core-foundation**
  - C1: reserved ids gain `web` (problem namespace `urn:stube:problem:web:`) and `system` (deep links `/app/system/…`).
  - C2: `GET /api/v1/settings/{module}?include=schema` and `core_get_settings { include_schema: true }` add `schema: {household, account}` (the compiled JSON Schemas) to the response; parity as before.
  - C3: `ClientSurface.routes` and `open_with[].route` are module-qualified (`/files/folder/{id}`), and the `ClientSurface` validator accepts a route that is exactly `/<module id>` (the module's root) or starts with `/<module id>/`, and refuses any other (`/filesx`, `/folder/{id}`). The root route maps to the module-relative path `/`. `ObjectSummary.deep_link` is one of those routes with its parameters filled in (`/files/folder/stube:files:folder:…`); `web_url` is `<public_url>/app<deep_link>`. `stube-sdk` gains a test helper that checks a resolver's summaries against the module's surface.
  - C4: `NavEntry.icon` and `ObjectSummary.icon` must name an icon in `stube_sdk::icons::NAMES`; the `ClientSurface` validator checks the nav icon at startup.
- **api-gateway**
  - A1: `AuthMethods::BearerOrWebSession` (bearer tokens, or the cookie on a request without `Authorization`), the default for REST routes, never allowed on protocol routes; the `Authenticate` layer resolves the `__Host-stube_web` cookie through a `WebSessionAuthenticator` (trait in `stube-gateway`; until `stube-web` registers one, every session is rejected) into a bearer token before `TokenVerifier`.
  - A2: a CSRF check inside `Authenticate`, after the cookie resolves and before `TokenVerifier`, for cookie-authenticated requests (D16), answering `urn:stube:problem:web:csrf-failed`.
  - CORS stays credentials-off and unchanged.
- **identity**
  - I1: preregistered client `stube-web` (D16), first-party ("Continue as <name>", no scope list), not deletable.
  - I2: `Identity::web_token_service() -> Arc<dyn WebTokenService>` with `exchange_code`, `refresh`, `switch_household`, `revoke`, running the same grant code paths, reuse detection and events as `/oauth/token` and `/oauth/revoke`.
  - I3: for `stube-web`, requested scopes the role or the household's enabled modules do not allow are left out of the grant (RFC 6749 §3.3, granted set in `scope`) instead of failing with `invalid_scope`.
  - I4: `GET /api/v1/me/sessions` lists a web session as its `stube-web` grant; deleting it revokes the family.
  - I5: `WebTokenService::end_browser_session(cookie_value)` (on the service the BFF holds, beside `revoke`) so `/bff/logout` also ends the `__Host-stube_session` login session.
  - I7: `WebTokenService::exchange_handoff(parent_sid, account, household, scopes, token_answered_at)` creates a new `stube-web` refresh family whose `parent_sid` is the app family's `sid`; revoking a family revokes its linked children, and the child never sees the parent's refresh token (D28). Refresh families gain a nullable `parent_sid` (identity migration 13, `refresh_family_parent`; a deleted parent deletes its children). The parent must be a live `stube-app` family of that account bound to that household, otherwise `invalid_grant`. The child inherits the parent's `auth_time`, `amr` and absolute expiry, always gets a refresh token, and gets the requested scopes: any scope outside the parent's is `invalid_grant`, `instance:admin` is dropped, and `core:admin` follows the live role. Every revocation of a family cascades to its children: `/oauth/revoke`, refresh-token reuse, `DELETE /me/sessions/{id}` and a household removal (which also reaches a child since switched to another household). A refresh-token exchange that rebinds a family to another household revokes its linked children in the same transaction, since a child is valid only in the household its parent was handed off from; the parent, its refresh token and families it is not the parent of are untouched. A refresh or an exchange that keeps the household leaves the children alone.
  - The "Cookie on API" scenario stays true: `__Host-stube_session` never authenticates `/api`; only `__Host-stube_web` does, through the gateway.
- **authorization**
  - Z1: the response of `POST /api/v1/share-links/redeem` is `{access_token, token_type: "Bearer", expires_in, object, role}`, where `object` is the linked object's global id, so the share page knows which module to mount (D27).
- **blob-storage**
  - B1: `GET /api/v1/admin/storage` (`instance:admin`, paginated with sealed cursors): per household `{household_id, name, limit_bytes, used_bytes, reserved_bytes}`. Read-only, so no step-up; no MCP tool because instance administration is REST-only.

### D25. Cross-change needs

| from                         | need                                                                                                                                                                                                                                                                                                                               |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `notifications-and-outbound` | REST for the caller's in-app notifications (list, mark read, dismiss, unread count); client-visible CloudEvents `dev.stube.core.notification.created\|read\|dismissed` on the event stream (no `StateChange` collection needed); Web Push subscription endpoints; VAPID key in discovery; preferences endpoint; invitation email (group 14); admin mail REST (group 13). |
| `mobile-apps`                | The General app implements every `ModuleContext` 1.0.0 member with a string `contractVersion` (D3; may answer only `dnd.draggable`/`dropTarget` as unsupported), gets its webview cookie through the handoff (D28) instead of a bearer token in JavaScript, loads shared bundles with the manifest's `import_map`, adds a CSP `<meta>` equal to `index.html`'s, and maps `/app<route>` URLs. `stube_ui` depends on `stube_tokens`. |
| `files`                      | A `WebBundle` with drag sources and drop targets, `open_with` `*/*`, `share_targets`; module-qualified routes (C3); uploads in module scope reporting through `ctx.progress`; a link mode for the share page (D27); `GET /api/v1/admin/files/mounts` and `PUT …/mounts/{id}/households` (`instance:admin`, REST-only); the `content_reads` manifest declaration and its listing in `GET /household/modules`. |
| `photos`                     | A `WebBundle`; drop targets that accept `files/file` images; module-qualified routes; a link mode for shared albums and assets (D27); map tiles and workers same-origin under D2's CSP.                                                                                                                                             |
| `music`                      | A `WebBundle` declaring background surface `player` in slot `mini-player` with `autostart: true` to restore a saved queue; Media Session inside the surface; app passwords come from the Settings app.                                                                                                                             |
| `distribution`               | `make web` before the release `cargo build` with `STUBE_WEB_REQUIRED=1`; pinned Node and pnpm in the build image; `GET /api/v1/admin/system` and the key-backup acknowledgement (group 10).                                                                                                                                         |

### D26. Testing and CI

- Unit: Vitest for the window-manager state machine, DnD codec, route matching, launcher ranking, event relay (with fake `BroadcastChannel` and locks), the API client middleware; Testing Library + `vitest-axe` for components and system-app views.
- Rust: `stube-web` tests for serving, CSP, manifest, desktop state, BFF flows (with identity's test harness), gateway cookie and CSRF layers, validators.
- End to end: Playwright (Chromium, Firefox, WebKit) against a throwaway server started like the `verify` skill (temporary Postgres, free port, test accounts), covering sign-in, windows, snapping, keyboard model, DnD between two test modules, mini-player persistence, compact mode at 390×844, step-up popup, sign-out, and axe-core scans.
- `make web-check`: `pnpm install --frozen-lockfile`, Prettier, ESLint (strict TypeScript and Svelte rules), `svelte-check`, `tsc --noEmit`, Vitest, budgets. `make check` runs it with `tokens-check`. CI: `web` job (unit) and `e2e` job (Playwright); actions pinned to commit SHAs.
- Browser baseline: current and previous major of Chrome, Edge, Firefox, Safari 17+ (import maps, `popover`, `inert`, Web Locks). The shell shows an "unsupported browser" page when import maps are not supported.

### D27. Public share page

`GET /s/` serves `share.html`, a second document of the shell with no dock, launcher or window manager (budget 40 KB gzip). It is built on its own into the same output, so it carries only the Svelte and UI code it uses: the shell's shared runtime chunks hold everything a module may import and alone exceed the budget. It is served under the same CSP and import map as `index.html`, plus `Referrer-Policy: no-referrer` and `X-Robots-Tag: noindex`. A share URL is `<public_url>/s/#<token>` (authorization D13); the fragment never reaches the server.

1. The page reads the token from `location.hash` and posts `{token}` to `POST /api/v1/share-links/redeem` with `credentials: "omit"`, so a signed-in visitor's web session is never used.
2. 401 `unauthenticated` with `password_required: true` shows a password form; a wrong password shows the problem's title and keeps the form. 429 `rate-limited` disables the form and says when to try again from `Retry-After`. 404 `not-found` shows "This link does not work" and to ask the sender for a new one (expired, revoked and unknown are not distinguished). A wrong password says "That password is not right". A page without a token, as after a reload, says to open the link again from the message and redeems nothing.
3. On success (`{access_token, expires_in, object, role}`, amendment Z1) the page holds the access token, the link token and the password in JavaScript memory only: never in a cookie, `localStorage`, `sessionStorage`, IndexedDB or the URL. It redeems again 60 s before `expires_in` runs out, and at once, at most every 10 s, when a module request answers 401. A renewal that failed for another reason than the link (offline, rate limit, server error) is tried again while the token works; otherwise the page shows "This link does not work" and unmounts the module.
4. It derives the module from `object` (`stube:<module>:…`), fetches `GET /ui/link-entry/<module>` (public; the same `bundle` object as in the UI manifest, plus the build id; 404 for unknown, instance-disabled or unbuilt modules) and mounts the entry with a link context.

The link context implements every member (D3) with these limits: `session.kind = "link"`, `accountId` null, `role` from the redeem response, `scopes` from the token; `window.presentation = "fullscreen"`, `setTitle` sets `document.title` and, for the shared object itself, the page's header, `close` shows "You can close this tab"; `route.path` starts at `/`, the route is kept in the history entry (the address stays `/s/`) and `intent = {kind: "open", objects: [{id: object}]}`; `api.fetch` sends `Authorization: Bearer <link token>` and no CSRF header (bearer requests are not cookie requests, D16); `objects.open(id)` accepts only ids of the link's module and delivers them to the same window as a new `open` intent through `onRouteChange`, so the module loads them with the link token and anything outside the shared subtree answers 404; `openModule` and `background.start` reject; `dnd.pointerDrag` is false and `offer` is a no-op; `events.subscribe` never fires; `progress` renders in a status strip at the bottom of the page; `toast` works. Modules check `session.kind` to show their link mode.

**Large recordings (task 38.6).** A media element cannot send the link token, so without help the page reads a whole recording before it plays, and stops at 16 MiB. The page registers `/s/media-worker.js`, scoped to `/s/`, and gives the media element an address `/s/media/<page nonce>/<file id>`. The worker answers only a same-origin GET of that pattern, without a query. For each such request it asks the window that owns the nonce for the link's current token, then requests `/api/files/v1/files/<file id>/content?disposition=inline` with that bearer token, the request's `Range` and its abort signal, and returns a **new** `Response` with that answer's status, headers and body. Returning the fetched response itself would let Firefox, and possibly others, send later ranges to its URL without the token. Because it asks every time, the worker holds no token or other state, stores nothing, and a restart or a renewed token needs nothing special; with no page answering it returns 503 and requests nothing. A refused request (401, 404, 429) is reported to the owning page, which shows its usual message. A module asks for such an address with the optional `ctx.api.streamUrl(path)`, which resolves to `undefined` where the host has none (web contract minor version), and falls back to today's behaviour then.

The app's worker (`/sw.js`, scope `/`) is left alone: `/s/` is the more specific scope. The page keeps one registration for as long as it lives, whichever links it shows: each link gets its own address and only the open link is answered. It unregisters when it goes (`pagehide`, not into the back/forward cache). A share page that finds a leftover unregisters it at once, unless that worker controls the page; then it goes when the page does. A page never unregisters the worker under itself: in Safari, switching links in one tab while doing so sometimes left the page on "Opening your link…". That this was the cause is not proven; it did not reproduce in Playwright's WebKit or Chromium. Tabs share one registration: a browser keeps an unregistered worker for the pages it already controls, so another tab goes on playing, and a page that registers afterwards takes the worker up again and asks it for control (`stube-claim`, the only message the worker reads). Measured in Chromium, with the worker stopped and started in between. Unregistering is not guaranteed, so a registration can outlive the visit; it holds nothing.

No wait behind "Opening your link…" is open-ended: the redeem request has 20 s, the module entry request 15 s, mounting 20 s, and a mount waits at most 5 s for its stylesheets. Each ends in the usual message with a way to try again.

A video is asked for its first picture (`#t=0.001`, which is not sent to the server) and plays on the page (`playsinline`); full screen stays in the player's controls.

Opening never depends on the worker: everything the page waits for before it shows the app (registering, finding a leftover, taking control) has one limit of 1.5 s. A worker that arrives later is used for files opened from then on, and one that arrives after the page was left is unregistered. Where the page has no token to give, it says so and the worker answers 503 at once. When the network is lost during playback, the player shows its spinner while the browser keeps trying, about 30 s in Chromium, and then Files shows "This preview could not be loaded" with a retry and the download.

Ranges are not capped: a cap breaks playback in WebKit. Firefox gets no worker, because there it roughly doubles the memory playback uses, growing with the file; elsewhere the extra does not grow with file size. Memory was measured with Playwright's engines. Playback, seeking and `request.destination` (`"video"` on every range) with Apple's media stack were checked in Safari on the iOS 27.2 Simulator, not on a physical iPhone.

Rate limit: a link's requests share one bucket for all its viewers (2400 at once, 6000 a minute). A viewing takes one to three requests to start and about one per seek, so 20 seeks take about 25, near 1% of the burst.

Alternatives: MediaSource needs fragmented files, which phone recordings are not; a ticket in the URL or a cookie would break the guest page's rules. Saving a file is task 38.9, below.

**Saving files and folders (task 38.9).** A guest saves through an HTML form that posts the access token to a route of its own, `POST /api/files/v1/files/{id}/link-download` or `…/folders/{id}/link-download`, and the browser writes the answer to disk as any download. The page holds none of the file. The routes use the new route credential `AuthMethods::LinkForm` (module contract 1.30), and the gateway, not the module, enforces its rules:

- The token is the `access_token` field of an `application/x-www-form-urlencoded` body of at most 8 KiB (RFC 6750 §2.2), the only field. A request with an `Authorization` header is refused, cookies are not read, and only a share link's principal is accepted. No other route reads a token from a body.
- The token is then checked and rate limited exactly as a bearer token is, and the download runs the same handler and permission checks as its `GET`.
- A success is always an attachment with `nosniff`, a sandbox policy and `no-store`. Every refusal, rate limits included, is a small page that says why in fixed words, in German or English by `Accept-Language`: the link does not work (403; every fault of the token reads the same), the file is not here any more (404, also for a file outside the link and a missing permission), too many requests (429), storage is not available (503), or it could not be saved. It holds no name, ID or problem text. It replaces the link's page, which forgets its link when it is left, so it says to open the link again. A post from another site gets an empty `204`. The page replaced an empty `204` for every refusal, after which a guest saw nothing at all. Known limit: a ZIP is sent while it is made, so storage that goes away leaves an unfinished download, not a page.
- The share page offers this as `ctx.objects.save` (with `folderArchives`) to the Files module, so Files has no download code of its own for guests. The page first reads the node with the link token, so that an ended link or a missing file is said on the page, then submits a form that it removes at once. The same object pressed again within five seconds starts nothing. The page cannot know when the download ends.
- `Sec-Fetch-Site`, when sent, must be `same-origin`, and no answer allows another origin to read it. The share page's CSP already limits `form-action` to `'self'`.

Rejected, measured in Safari (iOS 27.2 Simulator):

- The `/s/` worker answering a navigation with the attachment. It worked at 500 MB, but Safari read the whole file before the person tapped Download, with no back pressure, and 2 GB failed in two runs of two: the content process reached 1.2 GB, crashed once, and left a file of 0 bytes. The form saved 2 GB (2147483648 bytes), holding the server back until the tap.
- `showSaveFilePicker`: no Safari or Firefox, so it would not serve a phone.
- A ticket in the URL or a cookie: both break the guest page's rules.

The finished page in that Safari: a 2 GB file and a ZIP of 524288214 bytes arrived complete, two presses made one post, and a server stopping half way left an unfinished `.download`, not a complete-looking file. A ZIP with the app in the background finished too, in about twice the time. After the tap Safari also sends one `GET` without a token to the same address; a refusal of it does not disturb the download.

Not measured: a physical iPhone, a locked screen, Android.

### D28. Webview session handoff

The mobile General app hosts module bundles in a webview whose JavaScript must never see a token (mobile-apps). It turns its bearer token into a web-session cookie in the webview's own cookie store:

1. `POST /bff/handoff` with `Authorization: Bearer <app access token>` and no cookie. The token must verify as a `User` principal from client `stube-app` with `core:read`; otherwise 401 `unauthenticated` or 403 `forbidden`. At most 10 codes per account per minute (429 `rate-limited`, counted in identity's `core.rate_limits` as bucket `web_handoff:account`; every code counts, used or not). The BFF verifies the bearer token with identity's `/api` token verifier. The server creates 32 random bytes as the code, stores only its SHA-256 in `core.web_handoffs` with the account, household, the token's `sid`, scopes and answer time (`exp` less 600 s), and `expires_at = now() + 60 s`, and answers 201 `{code, expires_in: 60}` with `Cache-Control: no-store`. `Idempotency-Key` is ignored: a retry mints another code and the unused one expires.
2. The app loads `GET /bff/handoff?return_to=<path>` in the webview with the code in the request header `Stube-Handoff-Code: <code>` (the header name is part of the contract; the code is never in the URL, so it reaches no history, access log or `Referer`). The header is proof that the app itself started the navigation: a link, a bookmark, the address bar or an OS-opened `https` URL cannot add a custom header, and a script cannot send one cross-origin without a CORS preflight that the BFF never answers. `Sec-Fetch-Site: none` or an absent `Sec-Fetch-Site` is not proof (a link someone sends a victim arrives like that), so the server honours the request only when all of these hold, and checks them before it reads the database: `Stube-Handoff-Code` appears exactly once, with a value of 1 to 128 URL-safe base64 characters; `Sec-Fetch-Site` is `none` or absent, at most once; and the query has no `code` parameter (no query fallback: a code in the URL is refused and stays unspent). Then it consumes the code with `DELETE … WHERE code_hash = $1 AND expires_at > now() RETURNING …` (single use), and calls `WebTokenService::exchange_handoff` (amendment I7) for a new `stube-web` refresh family linked to the app's `sid`, with the stored scopes minus `instance:admin`. It creates a web session row as a `household` callback does (D16), then deletes the session the request's `__Host-stube_web` cookie names, if any, sets `__Host-stube_web`, and answers 303 to `return_to`, validated like `/bff/login` with one addition: the literal `/bff/handoff/done`, a static page with no script that the app watches for. A request without the header, with a duplicate or malformed one, with a wrong or duplicate `Sec-Fetch-Site`, or with a `code` in the query, an unknown, used or expired code, renders a generic "Sign-in link expired" page (400) and sets nothing: it spends no code and leaves the cookie, the session row and the refresh family it names as they were, so a link cannot sign someone out or into another account. A code is spent only by a request that passed those checks, even when identity then refuses it (for example after the app signed out) or fails, which renders the expired page or, for a failure, a 503 "Sign-in unavailable" page; the previous session is replaced only once the new one is stored. The redirect is always to a validated same-origin path and its response, like every BFF page, has `Cache-Control: no-store` and `Referrer-Policy: no-referrer`; the code is spent before the redirect, so a platform that repeats the header on the same-origin follow-up request gains nothing.

   The contract for the app: load only the exact URL `<public_url>/bff/handoff?return_to=<path>` with the header, in a fresh request (`WebViewController.loadRequest(uri, headers: {'Stube-Handoff-Code': code})` in `webview_flutter`, which passes the headers to `WebView.loadUrl(url, headers)` on Android and to the `URLRequest` that `WKWebView.load` takes on iOS); never put the code in the query, never send the header to another origin or from JavaScript, never log it, and request a new code for every attempt, since a retry after a lost response finds the code spent.

The app's refresh token never reaches the BFF, so app and web session never race on one token. Revoking the app family (sign-out, `DELETE /me/sessions/…`) revokes the linked web family; the web session then fails at its next refresh and identity's revoked-sid check stops its access tokens within 30 s.

```sql
-- core/web migration 3
CREATE TABLE core.web_handoffs (
  code_hash bytea PRIMARY KEY CHECK (octet_length(code_hash) = 32),
  account_id uuid NOT NULL REFERENCES core.accounts ON DELETE CASCADE,
  household_id uuid NOT NULL, parent_sid uuid NOT NULL, scopes text[] NOT NULL,
  expires_at timestamptz NOT NULL);
SELECT core.enable_instance_scope('core.web_handoffs', ARRAY['SELECT','INSERT','DELETE']);
-- core/web migration 4
ALTER TABLE core.web_handoffs ADD COLUMN token_answered_at timestamptz NOT NULL DEFAULT 'epoch';
```

Identity refuses a code whose access token was answered before the app's last refresh retry (identity Decision 5a). A code from before migration 4 counts as older than any retry. Rolling back migration 4 means restoring the backup taken before the upgrade.

The hourly web-session sweeper also deletes expired codes. Requests from the webview's host page carry the cookie and pass the CSRF rule (D16) because the page runs at the server origin and its `fetch` calls are same-origin; mobile-apps adds a test for that on both platforms.

## Risks / Trade-offs

- [Trusted modules share the page] → a buggy module can break the DOM or read other windows; accepted for first-party modules; the contract keeps all shell access in `ctx` so a sandboxed host can be added later without breaking bundles.
- [Exact Svelte version match] → every Svelte bump rebuilds all shared bundles; first-party modules share one catalog pin, and third-party modules can choose `bundled`.
- [Refresh-token reuse detection versus several tabs and requests] → per-session row lock plus single-flight; the access token is shared by all requests of the session, so refreshes happen once per expiry, not per request.
- [In-memory access-token cache] → a restart costs one refresh per active session; multi-process deployments would need a shared cache (non-goal).
- [Path-based choice of the admin family (`/api/v1/admin/`)] → simple and auditable; a future instance-admin route outside that prefix would get the household token and fail with 403, which is safe.
- [SameSite=Strict] → a link from another site loads the shell without the cookie on the document request; the shell's same-origin fetch then carries it, so the person stays signed in.
- [Flow cookie is SameSite=Lax] → needed for callbacks after upstream identity providers; it holds only sealed, single-use, 10-minute PKCE state.
- [`style-src-attr 'unsafe-inline'`] → allows inline style attributes (not stylesheets or scripts); accepted for Svelte's `style:` and `style=` bindings.
- [SSE limit of 4 streams per account and client] → one leader tab per browser; a person with more than 4 browsers open gets 429 on the extra ones, which then fall back to manifest polling.
- [Desktop state last-writer-wins] → two tabs can overwrite each other's layout; layout is cheap to redo and a merge UI is not worth it.
- [Node toolchain in `make check`] → contributors need Node and pnpm; `.nvmrc` and Corepack pin them, and `cargo build` stays Node-free (D5).
- [Shadow DOM per window] → some third-party libraries assume `document`-level styles; they can be used with `bundled` runtime and their CSS listed in the bundle's `css`.

## Migration Plan

1. Land the toolchain, tokens, SDK packages and Vite plugin (no server change).
2. Land `stube-web` with migrations `core/web` 1, 2 and 3 (forward-only) and the amendments in the order of tasks.md; until `stube-web` registers its `WebSessionAuthenticator`, the gateway rejects every web session (401).
3. Modules add their `WebBundle`s in their own changes; a server without any bundle still serves the shell with the system apps.
4. Rollback: restore the pre-upgrade database backup and start the previous binary. The new tables hold sessions and layouts only; losing them signs browsers out and resets layouts.

## Open Questions

- Account without any household: identity's authorization ends in `access_denied`, so such a person sees the "no household" page and, as an instance admin, can still sign in with `purpose=admin`. Creating a first household from the web when `[identity] household_creation = "anyone"` needs a token without a household for `POST /api/v1/households`; until identity offers one, the page tells the person to ask for an invitation.
- Whether a per-module "open with" preference (choose which module opens `image/*`) is needed beyond dock-order tie-breaking; it can be added to desktop `preferences` without changing the contract.

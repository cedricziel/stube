# Proposal

## Why

The MVP promises one web place for Files, Photos and Music: a windowed desktop where several apps run at once, music keeps playing while files are browsed, and objects can be dragged between windows. The core changes define modules, APIs and tokens, but nothing yet serves a web client, lets a module ship web UI, signs a browser in, or gives people a way to manage households, members and quotas without curl. Every module writer (`files`, `photos`, `music`) and the `mobile-apps` General app need that contract now, before they build UI.

## What Changes

- **Web desktop shell** (Svelte 5, Vite, TypeScript) served by the `stube` binary at `/`: window manager (z-order, focus, move, resize, snap, minimise, maximise, several windows per module), dock and launcher, notifications tray, global search, a host for module background surfaces such as the music mini-player, drag and drop of objects between windows, a keyboard model meeting WCAG 2.2 AA, window layout kept per tab and signed-in identity for that tab's session, dock and appearance preferences persisted per account and household, deep links under `/app/`, and a compact mode that shows one full-screen app at a time on phones.
- **Web module UI contract** (web contract 1.0.0): a module bundle is an ES module exporting `mount(el, ctx)` returning `{ unmount() }`, optionally background surfaces; `ModuleContext` is window-aware (window id, title and badge setters, open other objects, drag and drop with `application/x-stube-object` global IDs, background surfaces with optional autostart, progress reporting, event subscriptions); client routes are module-qualified (`/files/folder/{id}`). Every host implements the whole context; only pointer drag and drop may be unsupported. Svelte, `@stube/sdk` and `@stube/ui` are shared through an import map; a module that shares the Svelte runtime must be compiled against the shell's exact Svelte version, which startup checks, and any other module bundles its own runtime.
- **`WebBundle` contribution kind** in `stube-sdk` (additive, in the next minor of the module contract), embedded in the module crate by a new helper crate `stube-web-embed` and served under `/ui/modules/<id>/<file>`.
- **New core crate `stube-web`**: serves the shell, module bundles, the PWA manifest and the push service worker; the per-household UI manifest; the desktop state store; the backend-for-frontend (BFF) browser sessions.
- **Browser sessions (BFF)** following the IETF OAuth 2.0 for Browser-Based Applications BCP: the server signs the browser in through the built-in OpenID Provider as the confidential first-party client `stube-web`, keeps the tokens, and gives the browser a `__Host-stube_web` cookie (HttpOnly, Secure, SameSite=Strict). Same-origin `/api` calls authenticate with the cookie plus a CSRF header. Step-up and instance-admin sign-in run in a popup so the desktop keeps its state. The mobile General app turns its bearer token into a webview session through a single-use handoff code and a linked token family, so its webview JavaScript never sees a token.
- **Public share page** at `/s/#<token>`: redeems a share link, holds the link token in memory only, and mounts the owning module's bundle in link mode.
- **TypeScript SDK for module authors**: `@stube/sdk` (contract types, framework-neutral runtime helpers, typed API client generated from the OpenAPI document), `@stube/vite-plugin` (shared-runtime externals, import allow-list, bundle manifest, size budgets) and `@stube/ui` (shared Svelte components with specified behaviour and accessibility).
- **Design tokens pipeline**: the Claude Design handoff `docs/design/tokens.json` (DTCG 2025.10, Day and Evening themes) is imported into the build source `design/tokens/` and generated into CSS custom properties with the design system's names, TypeScript constants and a pure Dart package `stube_tokens`; a check keeps the two in sync. Self-hosted Atkinson Hyperlegible Next and Mono fonts; a Lucide-based icon registry in `design/icons/`; contrast checks fail the build.
- **Built-in system apps**: Settings (account, security, sessions, app passwords, households, appearance, notifications, per-module settings rendered from `SettingsSchema`), Admin (household members, invitations with optional email, modules and their content access, quotas, search; instance accounts, households, quotas, identity providers, clients, system status and key backup, mail, external storage) and Search. Settings also shows the member's storage use.
- **Amendments** to `core-foundation`, `api-gateway`, `identity` and `blob-storage` (design.md, "Amendments"): web-session cookie authentication and CSRF in the gateway; the `stube-web` client, an in-process token service and scope narrowing and handoff token exchange in identity; the share-link redeem response in authorization; settings schemas over REST and MCP; module-qualified routes and deep-link format; reserved ids `web` and `system`; an instance storage overview.

Placement: core. The shell, the module UI contract and browser sessions are cross-cutting: Files, Photos and Music all ship web UI through them, and the `mobile-apps` General app hosts the same bundles.

### Endpoints

REST (`/api/v1`, RFC 9457 errors):

- `GET /api/v1/ui/manifest`: household UI manifest (import map, enabled modules, client surfaces, bundle entries, content reads, system apps, features).
- `GET /api/v1/ui/desktop`, `PUT /api/v1/ui/desktop`: the caller's desktop state in the current household.
- Amendments: `GET /api/v1/settings/{module}?include=schema` (core-foundation); `GET /api/v1/admin/storage` (blob-storage); the response of `POST /api/v1/share-links/redeem` (authorization).
- Used, owned by other changes: invitation email (notifications-and-outbound), `GET /api/v1/admin/system` (distribution), `GET /api/v1/admin/mail` (notifications-and-outbound), `GET /api/v1/admin/files/mounts` (files), `GET /api/v1/storage/usage` (blob-storage).

Browser endpoints (not under `/api`, not in the OpenAPI document): `GET /`, `GET /app/{path}`, `GET /assets/{file}`, `GET /ui/modules/{id}/{file}`, `GET /manifest.webmanifest`, `GET /sw.js`, `GET /s/`, `GET /ui/link-entry/{id}`, `GET /bff/login`, `GET /bff/callback`, `GET /bff/session`, `POST /bff/household`, `POST /bff/logout`, `POST /bff/handoff`, `GET /bff/handoff`. The shell also handles `/?open=<global id>` and `/?notifications=<id>` from notification links.

MCP: no new tools or resources. `core_get_settings` gains `include_schema` (amendment). The UI manifest and desktop state are deliberately REST-only: they describe how one web client presents itself, `core_list_modules` already gives agents the module list, and an agent gains nothing from window geometry. `/mcp` never accepts the web-session cookie.

### Standards

IETF draft-ietf-oauth-browser-based-apps (BFF pattern), OAuth 2.1 with PKCE (RFC 7636), RFC 6265bis (`__Host-` prefix, `SameSite`), W3C Fetch Metadata Request Headers, W3C Content Security Policy Level 3, WHATWG HTML (import maps, drag and drop, `popover`, `inert`), ECMAScript modules, W3C Design Tokens Community Group format, WCAG 2.2 AA and WAI-ARIA 1.2, W3C Push API with RFC 8030 and RFC 8292 (VAPID), W3C Web App Manifest, RFC 7396 and JSON Schema 2020-12 for settings forms, OpenAPI 3.1 for the TypeScript client, RFC 9457 for errors.

## Non-goals

- Iframe or WASM sandboxing of module UI: modules are first-party and trusted in the MVP; the contract keeps that option open.
- Offline use: the service worker handles push only and caches nothing.
- Translations: the MVP ships English only. [`interface-language`](../archive/2026-12-31-interface-language/proposal.md) adds German and a choice of language.
- Visual design decisions (colours, type, iconography): they come from the Claude Design handoff in `docs/design/`; this change imports and enforces them but does not make them.
- Service-account management and household join rules beyond approval in the Admin app; they stay REST-only for now.
- Cookie authentication on `/dav/` protocol routes or `/mcp`.
- Server-side rendering of module UI; any compatibility shim for other web desktops.

## Capabilities

### New Capabilities

- `web-desktop`: the desktop shell: windows, z-order and focus, move, resize, snap, minimise and maximise, multiple windows per module, dock, launcher, deep links, desktop state persistence and the compact phone mode.
- `web-shell-services`: shell services shared by all apps: global search in the launcher, the notifications tray and Web Push, the background-surface host (mini-player), drag and drop between windows, update detection and the shared event stream.
- `web-accessibility`: the keyboard model, focus management, screen-reader semantics and motion and contrast preferences of the shell and shared components.
- `web-module-contract`: how a module ships web UI: the bundle format and `mount` contract, `ModuleContext`, contract and runtime versioning, the shared import map, the `WebBundle` contribution, bundle serving and the UI manifest endpoint.
- `web-sdk`: the TypeScript packages for module authors: contract types, the generated API client, the Vite plugin and the shared component library.
- `swift-client`: the generated Swift package for native Apple apps.
- `design-tokens`: the import of the design handoff, token roles, generation into CSS, TypeScript and Dart, self-hosted fonts, the Lucide icon registry and contrast checks.
- `browser-sessions`: BFF sign-in, the session cookie, CSRF protection, token refresh, household switching, step-up and instance-admin tokens, sign-out and the shell's security headers.
- `system-apps`: the built-in Settings, Admin and Search apps.
- `public-share-page`: the share page at `/s/`, link redemption in the browser and the link-mode module context.

### Modified Capabilities

None. The core changes are not archived yet, so their requirements are amended through design.md, "Amendments", and implemented by task groups of this change.

## Impact

- New crates `server/crates/stube-web` (`kind = "core"`) and `server/crates/stube-web-embed` (`kind = "helper"`, proc macro). `stube-sdk` gains `WebBundle`, `WEB_CONTRACT_VERSION` and the generated icon name list. `stube-gateway` gains cookie authentication and a CSRF layer. `stube-identity` gains the `stube-web` client and `WebTokenService` with handoff exchange and linked refresh families. `stube-blobs` gains the instance storage overview. The `stube` binary merges the `stube-web` router.
- Migrations `core/web` 1 (`core.web_sessions`), 2 (`core.web_desktops`) and 3 (`core.web_handoffs`).
- New `pnpm` workspace (`pnpm-workspace.yaml` at the root) with `web/shell`, `web/packages/{sdk,ui,tokens,vite-plugin}`, `web/tools/tokens`, `web/e2e` and module UI projects in `server/crates/stube-<module>/web/`. Node.js and pnpm versions are pinned. New dev dependencies: Svelte 5, Vite, TypeScript, Vitest, Testing Library, Playwright with axe-core, Style Dictionary 4, lucide-static, openapi-typescript, openapi-fetch, ESLint, Prettier.
- New `design/tokens/` (imported from `docs/design/tokens.json` plus hand-written shell tokens) and `design/icons/` (Lucide mapping and custom icons); vendored fonts in `web/packages/tokens/fonts/`; generated `web/packages/tokens/dist/` and `clients/packages/stube_tokens`.
- `Makefile`: `web`, `web-check`, `tokens`, `tokens-check`; `check` includes `web-check` and `tokens-check`; `api-check` also diffs the TypeScript API types. CI: new `web` job (SHA-pinned actions) and a Playwright job.
- The OpenAPI document grows (ui endpoints, settings schema, admin storage, redeem response); the Dart and TypeScript clients are regenerated.
- Skills `stube-ui`, `stube-module`, `stube-core-extension` and `verify` are updated.

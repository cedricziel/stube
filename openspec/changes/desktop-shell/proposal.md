# Proposal

## Why

The web desktop already has the hard parts of a windowed environment: a window manager with snap and restore, a dock with pins, running indicators and per-window badges, a launcher with app filtering, deep links, compact mode and persisted layout. What it does not have is the surrounding desktop environment people read as "a computer": there is no clock or date, no calendar, no connection or account indicator, no quick settings, no notification centre, no desktop context menu and no way to choose a background. The notification backend and Web Push are being built by `notifications-and-outbound`, but the shell has only a stub service worker and no client surface to receive them.

The gaps are shell presentation and interaction, not new server capabilities. They can be closed without touching windows, the dock or the launcher, and without a second command or shortcut system: `command-palette` (in flight) replaces the launcher and owns commands, recents and the registry the `Mod+/` overview renders. This change builds the status bar, notification centre, window overview and manual lock that make the desktop feel finished, and reuses those incoming surfaces rather than forking them.

## Inventory

The audit behind this change, at the branch point:

| desktop essential                | status  | evidence                                                                                                                   |
| -------------------------------- | ------- | -------------------------------------------------------------------------------------------------------------------------- |
| Launcher                         | partial | `web/shell/src/launcher/Launcher.svelte` + `apps.ts`: one Apps list, name filter, Arrow/Enter/Escape. No categories, recents, pinned section, grid/list toggle or action commands. `command-palette` (#346) replaces it with the `Mod+K` palette. |
| Dock                             | exists  | `web/shell/src/dock/Dock.svelte`, `dock.ts`, `BottomBar.svelte`: pins, running apps, badges, multi-window list, dock positions, compact bar. Design D9. |
| Desktop surface and context menu | partial | `web/shell/src/desktop/Desktop.svelte` is a real surface below windows, but it has no menu; right-click/Shift+F10 are unhandled. |
| Wallpaper / background           | absent  | `--desktop` and `--desktop-tile` tokens only; no preference, picker or `data-background`. |
| Top/status bar with clock and date | absent | `App.svelte` has only the dock grid area; no status row, clock or date anywhere in `web/shell`. |
| Calendar popover                 | absent  | no calendar component or date popover. |
| Notification centre / tray       | absent  | designed in `client-architecture` D11 and task 35.1–35.3; `App.svelte` passes only the account menu to the dock's `end` slot, and `public/sw.js` is a stub. Window badges exist via `setBadge`, but no notification badge. |
| Quick settings                   | absent  | the account menu offers households, Settings, shortcuts and Sign out; no popover with connection, storage, notifications or lock. |
| System indicators                | absent  | no online/offline, storage, update or sync indicator in the shell. |
| Lock screen                      | absent  | no lock state, overlay or unlock flow. |
| Window overview                  | absent  | `App.svelte`'s `overview` state is the keyboard-shortcut overview, not a window overview. |
| Keyboard shortcut cheat sheet    | partial | `web/shell/src/keys/ShortcutOverview.svelte` + the static `SHORTCUTS` list in `keys.ts`; `Mod+/` works, but it is not derived from a command registry. `command-palette` group 3.3 makes it live. |
| PWA install / open at login      | absent  | `manifest.webmanifest` and `/sw.js` exist, but no install affordance or startup setting; browsers own both. |

So: **the launcher exists** (list-only, and about to be replaced by #346); **the clock, calendar, notification centre, quick settings, status bar, lock screen, window overview and background picker do not exist today**. Only the shortcut overview exists, and it is being converted by #346 rather than duplicated here.

## What Changes

- **A status bar above the desktop area**, in both desktop and compact layouts: localized clock and date, a calendar popover, connection/offline state, unread notifications, storage pressure and an account/quick-settings entry. The desktop area shrinks; window geometry behaviour is unchanged.
- **A calendar popover** for the current month: keyboard-navigable, localized, time-zone correct, and deliberately without events or a calendar backend.
- **Quick settings** with the current connection state, the caller's storage use from `GET /api/v1/storage/usage`, the account and household, sign-out, Settings, notification preferences and the keyboard overview. Actions that need the server are disabled offline and say why.
- **A notification centre** fed by the `notifications-and-outbound` REST API and the shared event stream, with unread badges, category and date grouping, mark-one/mark-all read, dismissal, opening the subject, a preferences entry point and Web Push registration through the existing service worker. It is one store and one panel, reachable from the status bar and from the dock's tray slot.
- **Web Push and notification-click handling** in `/sw.js`: permission is requested only from an explicit Settings action, payload preview honours `push_preview`, and a click opens only same-origin `/app/…`, `/?open=…` or `/?notifications=…` targets.
- **A desktop context menu and background setting**: right-click or the keyboard menu key on the desktop surface offers the command palette, wallpaper, Appearance settings and the keyboard overview; wallpaper is a small token-based choice (glazed, plain, sunken) persisted in the existing desktop state, with no uploads in the MVP.
- **A window overview**: a modal grid of open windows with title, app and state, reachable from the status bar and quick settings, with keyboard navigation, focusing and restoring; it shows cards rather than live thumbnails.
- **A lock screen**: a manual privacy lock that hides every window, makes the shell inert and requires the existing step-up sign-in to unlock. It is not a server session revocation and does not add an auto-lock policy.
- **Help entry points reuse `command-palette`**: quick settings and the desktop context menu open the palette's `Mod+/` overview. This change keeps no second shortcut table and adds no second registry.

Launcher categories, recents, pinned launcher entries and shortcut remapping are **not** specified here. The audit found the current launcher list-only, but `command-palette` replaces that surface and owns those affordances; re-specifying them would create two launchers. Windows, the dock and existing launcher behaviour are referenced, not restated.

Placement: the shell (`web/shell`) and the system Settings app. The only server change is the existing `stube-web` desktop-state validator accepting one optional preference; there is no new core capability and no SDK change.

Dependencies: `notifications-and-outbound` supplies the notification and Web Push backend; `command-palette` (PR #346, branch `specs/command-palette`, not merged) replaces the launcher with the `Mod+K` palette, owns the command registry and derives the `Mod+/` overview from it. This change treats the palette as the launcher, never adds a second palette or registry, and only adds entry points to that overview.

### Endpoints

No new REST endpoints, MCP tools or resources. Consumed, owned by other changes:

- `GET /api/v1/notifications`, `GET /api/v1/notifications/{id}`, `POST /api/v1/notifications/read`, `DELETE /api/v1/notifications/{id}` (`notifications-and-outbound`, groups 17 and 18).
- `GET|PATCH /api/v1/notifications/preferences` and the push subscription routes (`notifications-and-outbound`, groups 19 and 24).
- `GET /api/v1/storage/usage` (`blob-storage`, group 14).
- `GET /api/v1/events` with the notification CloudEvents (`jobs-and-events`; relayed by `client-architecture` group 22).
- `GET`/`PUT /api/v1/ui/desktop` (`client-architecture` group 11), whose state document gains the optional `preferences.background` enum. The existing 400 `validation`, 412 `precondition-failed`, 413 `payload-too-large` and 422 `idempotency-key-reused` answers apply unchanged.

The notification and push routes are REST-only by their owning change. This change adds no MCP parity obligation because it adds no capability; the shell only reads what a person's own browser session may read.

### Standards

WCAG 2.2 AA and WAI-ARIA 1.2 (status-bar toolbar, dialog/popover, calendar grid, live regions, focus return, 200 % text); WHATWG HTML `dialog` and `popover`; ECMA-402 `Intl.DateTimeFormat` and `Intl.NumberFormat`; RFC 9457 problem details; the W3C Push API, RFC 8030, RFC 8291 and RFC 8292 as implemented by `notifications-and-outbound`; the W3C Web App Manifest already served by `stube-web`. Only `intl`-backed `Date` is used for the calendar; no date library is added.

## Capabilities

### New Capabilities

- `desktop-status-bar`: the status bar, clock and date, calendar popover, connection and account indicators, quick settings, storage indicator and help entry points.
- `desktop-notifications`: the notification centre, unread badges, grouping, dismissal, preferences entry, Web Push registration and click handling.
- `desktop-surface`: the desktop context menu and the wallpaper/background preference.
- `desktop-overview`: the open-window overview and its keyboard and focus behaviour.
- `desktop-lock`: the manual lock screen and step-up unlock.

### Modified Capabilities

None in `openspec/specs/` (it is empty while the base changes are unarchived). This change refines the unarchived `client-architecture` capabilities `web-desktop` (status bar layout, desktop background) and `web-shell-services` (notification tray, progress tray unaffected), and depends on `command-palette` for the command registry and keyboard overview. It does not restate their existing requirements.

## Non-goals

- A lock screen, session revoke or auto-lock policy beyond the manual privacy lock. The lock requires the existing step-up sign-in but does not end the server session, add an idle timer or replace the OS lock.
- Live window thumbnails, tabbed workspaces or a workspace switcher. The overview shows window cards; workspaces would need a second persistence model.
- PWA install prompts, an install button, `beforeinstallprompt` handling or "open at login". Browsers own installation and startup; an in-app affordance would promise control the platform does not give.
- A launcher, palette, command registry, recents, keybinding remapping or a second shortcut table. `command-palette` owns all of it; this change only links to its overview.
- Calendar events, CalDAV, ICS subscriptions or reminders. The popover is a date picker and month view, with no server data.
- Wallpaper uploads, per-room backgrounds or image storage. Backgrounds are a small set of token-derived choices.
- Module-contributed status-bar or tray items. The MVP shell owns every indicator; module badges already exist through `WindowHandle.setBadge`, and module notices already travel as notifications.
- Notification digests, quiet hours, per-category grouping preferences, server-side grouping or new notification kinds.
- Native mobile parity. The Flutter General app may adopt the same API later; this change is the web shell only.
- Any change to window management, docking, compact-mode navigation or existing launcher behaviour.

## Impact

- `web/shell/src`: new `status/` (clock, calendar, connectivity, storage, status bar, quick settings), `notifications/` (store, centre, push, grouping), `desktop/menu.svelte`, `desktop/overview.svelte`, `desktop/lock.svelte`, `desktop/background.ts`; edits to `App.svelte`, `desktop/persist.ts`, `desktop/appearance.ts`, `context/shell.ts`, `context/services.ts`, `context/reauth.ts` (a lock unlock purpose only if the existing step-up flow needs it), `keys/keys.ts` (F6 regions only), `keys/ShortcutOverview.svelte` (registry source only, owned by `command-palette`), `public/sw.js`.
- `web/system/src/settings/Appearance.svelte` and `appearance.ts`: background choice through the existing `appearance` access; a Notifications section if `command-palette` has not already added the Settings → Keyboard/Notifications routes.
- `server/crates/stube-web/src/desktop.rs` and its tests: accept and validate optional `preferences.background`; no migration and no new table.
- Tests: Vitest (jsdom and browser mode), Playwright end-to-end for keyboard, offline, 200 % text, golden screenshots for the status bar and notification centre, and axe-core. `make check` and the `verify` skill change only if the verify script gains a shell/manifest assertion; no new server endpoint.
- Skills `stube-ui`, `ui-components`, `verify` and `stube-feature` only where the new shell surfaces, test recipe or pre-PR check change.

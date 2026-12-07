# Design

## Context

The audit behind this change is recorded in the proposal and summarised here: the window manager, dock, launcher shell, deep links, persistence and compact mode exist; the status bar, calendar, notification centre, quick settings, desktop context menu and background choice do not. `notifications-and-outbound` supplies the notification and Web Push backend; `client-architecture` design D9, D10, D11 and task group 35 describe the tray and the shared event stream; `command-palette` (in flight) replaces the launcher with a command surface and owns the command registry, recents and the `Mod+/` keyboard overview.

This change therefore builds the missing *environment* around the existing desktop, not another desktop. It adds no window, dock or launcher behaviour and no server capability.

## Goals / Non-Goals

**Goals:**

- A desktop that tells the time, the date, whether it is connected, whether anything needs attention and who is signed in.
- One notification centre that a person can understand at a glance: unread count, what happened, what is still unread, what can be dismissed, and where to change preferences.
- A desktop surface that can be personalised without turning Stube into an image host.
- A way to see every open window at once and to hide the desktop behind a re-authenticated lock.
- Every new surface keyboard complete, screen-reader legible, usable at 200 % text and honest when offline.
- No second command, shortcut or notification store. The shell reuses the command palette's registry and the notification backend.

**Non-Goals:** the proposal's non-goals, in particular live thumbnails, workspaces, an auto-lock policy, PWA install affordances, calendar events, launcher replacement and module-contributed status or tray items.

## Decisions

### D1. Ownership: shell-local, no new SDK surface

| surface                                   | owner                                                       | SDK contribution?                     |
| ----------------------------------------- | ----------------------------------------------------------- | ------------------------------------- |
| status bar chrome, clock, date, calendar   | `web/shell` (`status/`)                                     | no                                    |
| connection, account and storage indicators | `web/shell`; storage reads `GET /storage/usage`             | no                                    |
| quick settings                            | `web/shell` (`status/quick-settings.svelte`)                | no                                    |
| notification centre, unread badge, grouping | `web/shell` (`notifications/`)                            | no                                    |
| notification data and delivery             | `stube-notify`, consumed over REST and the event stream     | existing core capability; no new one  |
| app badges on dock items                   | existing `WindowHandle.setBadge` / `ctx.window.setBadge`    | existing web contract                 |
| desktop context menu, wallpaper choice     | `web/shell`; preference in `core.web_desktops`              | no                                    |
| window overview                           | `web/shell` (`desktop/overview.svelte`)                     | no                                    |
| manual lock screen                        | `web/shell`; unlock uses the existing BFF step-up           | no                                    |
| keyboard overview                          | `command-palette` command registry; shell only links to it  | existing incoming change              |

There is **no web-contract change** and no `WEB_CONTRACT_VERSION` bump. Modules cannot add status-bar items or tray entries in the MVP. A module that wants attention uses a notification kind, an app badge or a toast, all of which already exist. This keeps the shell layout predictable and avoids a second extension mechanism while the command contract is still landing.

If a later change adds module status items, it should be a contribution in the same shape as `command-palette`'s commands, not an ad-hoc `ctx.status` callback.

### D2. Shell layout and the status bar

The shell grid gains a status row above the desktop area:

```
desktop, dock bottom:          compact:
┌────────────────────────┐     ┌────────────────────────┐
│ status bar             │     │ status bar             │
├────────────────────────┤     ├────────────────────────┤
│ desktop area           │     │ full-screen app        │
│                        │     │                        │
├────────────────────────┤     ├────────────────────────┤
│ dock                   │     │ bottom bar             │
└────────────────────────┘     └────────────────────────┘
```

A dock on the left or right keeps the status bar across the full width, above it. The status bar is `header` with a labelled `toolbar` of items; its height comes from a shell token (`--statusbar`, default 32 px desktop and 40 px compact so touch targets fit). The desktop area is measured by the existing `ResizeObserver` in `Desktop.svelte`, so no window-manager code changes: re-clamping already follows the smaller area.

On compact mode the status bar is slimmer but retains clock, connection, notifications, windows, storage warning and account; the bottom bar keeps Home, the app switcher and the account menu. Items that do not fit collapse into the quick-settings popover, never into an unlabelled overflow.

Status-bar items are reached with `F6`/`Shift+F6`, which extends the existing region cycle to `status bar → dock → focused window` (and the notification centre or quick-settings dialog when either is open). Within the status bar, Left/Right move between items, Enter or Space activates, Home/End jump to the ends. The clock is a button; the date is read from the same `<time>` element.

### D3. Clock and date

- One `Clock` service in `web/shell/src/status/clock.ts`, injected with `now()` and `timeZone`/`locale` from the shell environment. It emits at the next whole minute, not every second, and re-syncs on `visibilitychange` and on `online`, so a sleeping laptop does not show a stale minute.
- Formatting uses `Intl.DateTimeFormat`:
  - time: `{ hour: "numeric", minute: "2-digit" }`, 12- or 24-hour per locale;
  - date: `{ weekday: "short", day: "numeric", month: "short" }`;
  - accessible name: `{ weekday: "long", day: "numeric", month: "long", year: "numeric" }` plus the time and the action ("Open calendar").
- The visible clock is `<time datetime="…">`; the full date is in the accessible name and a tooltip, not in a live region. It is **not** announced every minute.
- The clock uses the session's time zone (`Intl.DateTimeFormat().resolvedOptions().timeZone` at boot), not the server's.
- Tests inject a fixed `now` and a fixed time zone; a DST transition test changes the zone offset at a minute boundary.

### D4. Calendar popover

`status/calendar.svelte` opens from the clock in a `<dialog>`/popover anchored to it.

- Month grid for the displayed month, Monday or Sunday first according to `Intl.Locale#weekInfo` where available, Monday otherwise; six rows maximum, adjacent-month days dimmed and still selectable.
- Keyboard: Arrow keys move by day, PageUp/PageDown by month, Home/End to week start/end, `T` selects today, Enter/Escape closes and returns focus to the clock. A roving `tabindex` gives the grid one tab stop.
- Semantics: `grid` with `row`/`gridcell`, each cell's accessible name includes the full date and whether it is today/selected. A month heading is `aria-live="polite"` only after keyboard month navigation.
- Selecting a date is **local only**: it highlights the date and closes the popover. There are no events, no event dots, no reminders and no network call. The MVP's calendar is a date reference, not a calendar app.
- No date is persisted; reopening shows today's month and today selected.

### D5. Connection, account and storage indicators

`status/connectivity.ts` keeps a small state machine:

| state         | trigger                                                                                   | UI                                     |
| ------------- | ----------------------------------------------------------------------------------------- | -------------------------------------- |
| `online`      | `navigator.onLine` true and the last shell request succeeded, or the browser fires `online` | normal                                 |
| `offline`     | `navigator.onLine` false, or two consecutive shell requests fail with a network error      | "Offline" with an offline icon          |
| `reconnecting`| the browser fires `online`, or a retry starts                                               | "Reconnecting…", then `online`/`offline` |

`createApi` gains an optional shell-only observer (`onSettled(ok: boolean)`) so the status is driven by real requests without a polling endpoint. No `/healthz` probe is added; a probe would be unauthenticated noise and would still not prove the session. A successful response of any shell request resets the failure count; a 4xx/5xx response means the server was reached and counts as connected.

The account item shows the display name, household name and role from the session already in the boot payload. It never shows an email, other households or another member's name; those come from the existing account menu only when opened. Activating it opens quick settings, not the account menu; quick settings links to the account menu's existing household switcher and Settings.

Storage pressure is an indicator, not a meter in the bar: a small warning icon appears when the last storage reading is at or above 90 % of the quota, with an accessible name "Storage almost full". The full used/reserved/limit meter lives in quick settings. Without a quota (`limit_bytes: null`) no warning appears.

### D6. Quick settings

A non-modal popover anchored to the account item (modal on compact/touch), with four labelled groups:

1. **Connection** — online/offline/reconnecting, the current household, and "Retry" when offline. The retry re-runs the last shell request that failed (notification refresh or storage read); it does not reload the page.
2. **Storage** — `GET /api/v1/storage/usage` requested lazily when the popover first opens and refreshed by an explicit button. Shows the caller's used, reserved and limit bytes with `Intl.NumberFormat`, or "No limit"; household totals only when the response carries them (the API decides by role). A warning colour when ≥ 90 %.
3. **Notifications** — unread count, "Open notification centre", "Notification preferences" (Settings → Notifications), and "Notify me on this device" when Web Push is available. The device toggle is the only place permission is requested.
4. **Account** — display name, role, household, "Settings", "Keyboard shortcuts" (opens the command palette's overview), "Switch household" (the existing account menu action, when the account has several), and "Sign out" (existing `account.signOut`, including window close guards).

The popover closes on Escape, outside press or focus loss; focus returns to the account item. It refreshes storage when opened after more than 60 s and never polls.

Errors are rendered inline in the group, with the problem title and an action, never as a toast that hides the context:

| call / answer                                                | UI                                                                                                |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
| `GET /storage/usage` 401 `unauthenticated`                    | the shell's re-authentication flow runs once; a second 401 says "Sign in again" and disables Retry |
| 403 `forbidden`                                               | "Storage information isn't available for this account" and no meter                              |
| 404 `not-found` (Files/blob provider absent)                  | the Storage group is hidden                                                       |
| 429 `rate-limited`                                            | problem title, Retry disabled until `Retry-After`                                                  |
| 5xx or network failure                                        | "Can't reach Stube" / "Storage is unavailable", with Retry                                        |
| offline                                                       | "Offline" and the last known meter, visibly marked as last known; actions disabled                 |

### D7. Notification centre

**One store, one panel.** `notifications/store.ts` owns the list, unread count, cursor, loading/error/offline state and subscription to the shared event stream. `notifications/centre.svelte` is the only panel. The status-bar bell and the dock's tray slot (when `client-architecture` group 35 provides it) open the same panel; neither keeps its own list.

**Reads and writes** use the existing endpoints (D1 in `notifications-and-outbound` design):

- list newest first, `limit=20`, cursor paging; the unread filter is a toggle, not a second store;
- mark one on open, mark all, dismiss one;
- detail is not fetched separately: the list item already carries title, body, category, read state and an optional subject id. Detail fetch is used only for a notification opened from `/?notifications=<id>` that is not in the first page.

**Events.** The shared stream relays `dev.stube.core.notification.created|read|dismissed` (client-architecture D10). The store:

- takes `unread_count` from the event data;
- on `created` refetches the first page after a 250 ms debounce, because event data deliberately carries no title or body;
- on `read`/`dismissed` updates the matching rows and removes dismissed ones;
- ignores events while the household switch is in progress, and clears everything before the new household's first fetch.

**Grouping.** Fixed, local and predictable: by category (category title from the preferences response, falling back to the category id), then inside a category by date bucket `Today`, `Yesterday`, `Earlier`. Within a bucket newest first. A category with more than five items collapses with "Show N more". Search/filtering by text is out of scope; the unread filter and category grouping are enough for the MVP. Grouping is presentation only and never changes server order within a bucket.

**Badge.** The status-bar bell and the dock tray show the same unread count: `1…99`, then `99+`. The count is also the accessible name ("Notifications, 3 unread"). It is not written to `document.title`, favicon, URL or `localStorage`.

**Dismissal** calls `DELETE /api/v1/notifications/{id}`. There is no undo because the backend deletion is not reversible; the row is removed optimistically only after a successful response, and a 404 removes it as already gone. A failure keeps the row and shows a toast.

**Preferences entry** opens Settings → Notifications (the existing system app section, extended by `notifications-and-outbound` group 19 or by this change if absent) and the push subscription list. The centre itself does not edit preferences.

**Progress tasks** from `client-architecture` group 25 remain a separate tray section defined by D11 there. This change does not move or restyle them; if both are present, the centre's notification groups follow the task section.

### D8. Web Push and service-worker clicks

The existing `/sw.js` stub becomes the notification worker. It caches nothing and handles only `push` and `notificationclick`.

- Registration happens only from quick settings or Settings → Notifications, inside the click handler: `Notification.requestPermission()`, then `pushManager.subscribe({ userVisibleOnly: true, applicationServerKey })` with the VAPID key from discovery (`features.web_push` in the manifest / discovery's `notifications.web_push`). The subscription is POSTed to `/api/v1/notifications/push/subscriptions` with a label from the platform. Re-registering the same endpoint is idempotent on the server.
- Permission denied, dismissed, unsupported or `web_push` absent shows a plain explanation and no retry loop. 409 `urn:stube:problem:notify:subscription-limit` tells the person to remove a device in Settings; 503 `urn:stube:problem:notify:web-push-not-configured` hides the toggle.
- A push payload is `{id, kind, title, body, url, ts}`. The worker shows `title`/`body` exactly as received; `push_preview: false` has already replaced them with "New notification" and an empty body on the server. The worker never fetches or enriches the payload.
- `notificationclick` focuses an existing shell tab and posts the notification id/url to it, or opens a window. It accepts only same-origin URLs whose path is `/app/…`, or exactly `/?open=<global id>` or `/?notifications=<id>`; everything else opens `/`. The same validation runs in the page before acting on a posted URL.
- Offline push delivery is the push service's business; the worker does not queue clicks. A click while offline opens the shell, which shows its offline status and the last in-memory list (none after a reload).

### D9. Desktop surface, context menu and wallpaper

- The desktop background is a real focusable surface (`tabindex="-1"`, focused on pointer press or `F6` when it is the region). Right-click or `Shift+F10`/the context-menu key opens a menu at the pointer or the surface's centre.
- Menu items: "Search or run a command" (opens the command palette), "Change wallpaper" (opens the background choices), "Appearance settings" (opens `system:settings` at `/appearance`), "Keyboard shortcuts" (opens the command palette overview). No "show desktop", no new window operations, no desktop icons.
- Keyboard: menu is a `menu` with roving focus; Escape closes and restores focus to the desktop or the invoking control; the menu is also reachable from quick settings so a pointer-only right click is not the only path (WCAG 2.1.1).
- `desktop/background.ts` owns the enum and the CSS selector. Choices use existing token roles only:
  - `glazed` (default): `--desktop` ground plus the decorative `--desktop-tile` pattern;
  - `plain`: `--desktop` solid;
  - `sunken`: `--surface-sunken` ground, no pattern.
  The choice is applied as `data-background` on the desktop area and is reflected in Settings → Appearance. There are no uploads, no image decoding, no blob reads and no per-room backgrounds.
- The preference is saved through the existing `Persistence` debounce and `PUT /api/v1/ui/desktop`; Settings uses the existing `appearance.set` path so there is one writer. An unsaved desktop (load failed) still applies the choice for the session and says so, as Appearance already does.

### D10. Data, preferences and events

- **No new tables and no migration.** `preferences.background` is an optional string enum in the existing `core.web_desktops.state` JSONB. The server validator accepts the three values and rejects anything else with 400 `urn:stube:problem:validation` pointing at `/preferences/background`; a state without the field is valid and means `glazed`.
- **No new events.** The shell consumes `dev.stube.core.notification.created|read|dismissed` and the existing `StateChange`/`reset` stream. It emits none. Push delivery events belong to `notifications-and-outbound`.
- **No new secrets or personal data at rest.** Notification titles and bodies live in the notification backend, never in `localStorage`, IndexedDB, the URL, the document title or a cache. The quick-settings storage meter is a live read, not persisted. Recents and keybindings belong to `command-palette`.
- **Portability.** The desktop state remains presentation state and stays out of exports, as `client-architecture` D23 says. A background choice adds no exportable data.
- **Rollback.** The server change is a validation-only extension; a previous binary ignores the unknown `background` field when reading the stored JSON (reads do not re-validate), and an older shell ignores it too. No data rewrite is needed. If `command-palette` lands first, its desktop-state task adds `preferences.keybindings`; this change's task must extend that validator rather than replace it, and the two optional fields coexist.

### D11. Privacy and household isolation

The notification API already scopes rows to the caller's account and the token's household; the shell must not widen that.

- The store keeps a household/account generation. A household switch (the page reloads in the current implementation) still clears the in-memory store first; a future in-place switch must abort in-flight requests and discard responses from the old generation. No notification is rendered from the previous household.
- The shell never asks for a notification by another account and never sends a recipient parameter. The server's own-row filtering is the authority; the client does not add a second filter that could hide a server bug. The tests assert the request shape (session cookie, no recipient field) and that a response from an earlier household generation is discarded rather than merged.
- `subject` is rendered only when the server returned one. A null subject still shows the stored title/body, but the row is not clickable beyond expanding it; a subject id is resolved through the existing object resolver, which authorizes again and shows a "not found" toast for an object the caller cannot see.
- Push previews honour `push_preview`; the in-app centre does not have a preview setting and shows what the API returns. Screen-reader announcements for a new notification say "New notification", not the title, unless the centre is open; this avoids reading content over an unrelated task.
- Error responses never echo another household's ids. The UI shows the problem `title`/`detail` only.

### D12. Accessibility, text scaling and motion

- Status bar: `header` containing a labelled `toolbar`; each item is a button or a menu button with a programmatic name; the clock's name includes the full date and "Open calendar".
- Calendar: `grid`, one roving tab stop, `aria-selected` on the chosen day, `aria-current="date"` for today; month changes announced once.
- Quick settings: modal dialog on compact, popover on desktop; focus moves to the first control and returns to the account item; `Escape` closes; groups use `fieldset`/`legend` or labelled `section`.
- Notification centre: `dialog` with a labelled heading, list of groups, each row a button with unread state in its name; "Mark all read" and "Dismiss" are real buttons; new unread while closed is announced once as "New notification"; opening the centre does not move focus into a scrolling list unexpectedly.
- 200 % text: the status bar wraps into two lines or collapses secondary labels; all interactive items remain at least 24×24 px desktop and 44×44 px compact; the calendar and centre scroll instead of clipping; no fixed pixel heights for text containers.
- Reduced motion: popovers/dialogs fade only; the wallpaper pattern does not animate; the clock does not pulse.
- Contrast: every wallpaper choice keeps `--ink`/`--ink-muted` contrast against its ground; the checker adds the three pairs to the contrast test set. The decorative tile pattern remains `aria-hidden` and is not the only signal of any state.
- Axe: status bar, calendar, quick settings and centre are scanned in every state (loading, empty, error, offline, long list) at 1280×800 and 390×844.

### D13. Testing and verification

- **Unit (Vitest, jsdom):** clock boundary/DST/locale; calendar grid and keyboard; connectivity state machine; storage formatting and error mapping; notification store event handling, grouping, cursor and household reset; push URL validation; background enum and persistence; overview ordering and empty state; lock state and pending target.
- **Browser (Vitest browser mode):** toolbar roving focus, dialog/popover focus return, overview card focus and activation, lock inertness and focus trap, 200 % text without clipping, service-worker click routing (mock `clients`/`WindowClient`).
- **End-to-end (Playwright, Chromium/Firefox/WebKit):** open/close calendar by keyboard, quick settings storage states (fixture server), notification centre with seeded notifications, mark/dismiss/open, offline toggle, push click to an allowed and a foreign URL, overview focus/restore, lock/unlock with the step-up popup and a cancelled unlock, axe on every surface, and golden screenshots for desktop/compact/high-contrast. Golden images are reviewed as artefacts; a pixel diff fails the job.
- **Rust:** `stube-web` desktop validation accepts the enum, rejects another value with the pointer, accepts a missing field, and keeps the existing round-trip/ETag tests green.
- **No new server endpoint**, so `make api-client` changes only if `command-palette`'s contract lands in the same tree; if it does, regenerate rather than hand-editing.
- `make check` and the `verify` skill run before the PR. `verify` gains one assertion only if the manifest/discovery changes; the shell's status bar is covered by the Playwright suite.

### D14. Window overview

`desktop/overview.svelte` is a modal dialog over the desktop, opened from a status-bar "Windows" item (with the open-window count in its accessible name) and from quick settings. It lists every open window as a card with the app icon, window title, app name and state (normal, minimised, maximised, snapped). It shows cards, not live thumbnails: a window body is a shadow root owned by a module, and snapshotting it would require a canvas, module cooperation and a new privacy surface.

- Grid layout, three columns on desktop and one on compact; arrow keys move by card, Home/End to the ends, Enter or Space focuses and restores the window (which also closes the overview), Escape closes and returns focus to the opener.
- The focused window is marked `aria-current="true"`; minimised windows are labelled "Minimised"; the list uses `role="listbox"`/`option` or a grid of buttons with one roving tab stop. No close button: closing stays in the window menu and the existing shortcut, so the overview cannot destroy work by accident.
- It reads `windows.entries()` and `windows.desktop`; it owns no state. An empty desktop shows "No windows are open" and a button to the command palette.
- It adds no shortcut. `command-palette` may later contribute "Show open windows" through its registry; until then the status-bar item and quick settings are the entry points.

### D15. Manual lock screen

The lock is a shell-local privacy screen, not a server session revoke.

- Trigger: "Lock" in quick settings and the account menu, plus `desktop/lock.svelte` shown over the whole shell. There is no idle timer in the MVP; auto-lock is a separate decision because it interacts with background playback and uploads.
- On lock, the shell wrapper becomes `inert` and `aria-hidden="true"`, the lock overlay is a modal dialog with an "Unlock" button focused, and the desktop is visually covered with an opaque background. Window content stays mounted, so modules keep their state and background audio continues.
- Unlock runs the existing step-up re-authentication (`reauth("step_up")`) in its popup, with the existing confirm dialog. Success closes the overlay and refreshes the session payload; cancel or failure keeps the shell locked. A blocked popup takes the existing redirect path: the desktop is saved and the browser signs in, which reloads the page; a re-authenticated reload is an acceptable unlock, and the desktop returns to its saved layout.
- While locked, notification toasts are hidden with the shell and a push click does not open a window behind the lock. The shell stores the allowed target and opens it after a successful unlock; if the person abandons the unlock, the target is discarded on sign-out or reload.
- The lock screen's "Sign out" is an escape hatch when step-up cannot succeed. It warns that unsaved work in the hidden windows is lost, then calls the existing sign-out request directly instead of asking the hidden windows' close guards, which cannot be answered while the shell is inert.
- No new endpoint, cookie or token. The lock does not claim to revoke the session on the server; another browser with the cookie stays signed in until the person signs out there or the session expires.

## Risks / Trade-offs

- [Status bar takes vertical space] → 32 px desktop, 40 px compact, and it replaces no existing control; windows re-clamp automatically because the desktop area is measured. Users who want more room can use compact mode at narrow widths.
- [Clock timers and sleep] → one minute-aligned timer plus visibility/online resync; no per-second work. A background tab may skip a minute; the next visible tick corrects it.
- [`navigator.onLine` is unreliable] → it is only one input; two consecutive shell network failures also mark the status offline, and any successful response restores it. No polling endpoint is added.
- [Notification events carry no text] → a `created` event triggers a debounced first-page refetch; this is one extra request per new notification, bounded by the debounce.
- [Grouping is local] → category titles come from the preferences response and fall back to ids; no server change and no user-defined grouping, which keeps the MVP small.
- [Push permission is easy to get wrong] → permission is requested only from a click, denial is explained once, and the service worker validates every click target against an allow-list.
- [Wallpaper choices are limited] → three token-derived backgrounds; uploads would need blob storage, quotas and a privacy review. The preference is additive and can grow later without a migration.
- [Overview has no thumbnails] → cards are honest and cheap; live snapshots of shadow roots would need module cooperation and a new privacy boundary. The overview still answers "what is open" without one.
- [Lock depends on step-up] → unlocking uses the existing popup and redirect paths; a popup blocker falls back to a full sign-in redirect. The lock does not revoke the server session, and the UI says "Locked", not "Signed out".
- [Command palette is in flight] → the cheat-sheet link and any shared state extension are sequenced after its registry lands; this change never creates a second list. If it lands first, merge the optional desktop preference fields in one validator change.
- [Notifications backend is in flight] → the centre's tests use fixtures until groups 17/18/24/27 land; the UI must not ship enabled with a feature flag false (`features.notifications`), and the status bar hides the bell then.

## Migration Plan

1. Land the desktop-state preference extension and the shell appearance plumbing (no behaviour change beyond a valid new field).
2. Land the status bar, clock, calendar and connectivity/account indicators.
3. Land quick settings and the storage read.
4. Land the notification store and centre against fixtures; turn it on when `features.notifications` is true.
5. Land Web Push registration and the service-worker click handler when the backend is available.
6. Land the desktop context menu and background choices; extend Settings → Appearance.
7. Land the window overview.
8. Land the manual lock screen against the existing step-up flow.
9. Land the help entry points against `command-palette`'s registry.
10. Roll back by restoring the previous shell build; the server keeps accepting the optional field, and the old shell ignores it. No database migration to undo.

## Open Questions

- Should the status bar show a "Stube was updated" indicator instead of the existing toast? The toast remains for now; an indicator would need the `ManifestWatch` to expose its notice state.
- Should the centre group by category or by source module? Category is the API's stable grouping and matches preferences; module grouping would need a module name lookup not in the notification payload.
- If `command-palette` chooses a different name for its registry, the shell import follows its exported API; this design deliberately does not invent one.

# Spec Delta

## Purpose

Gives the shell one notification centre fed by the `notifications-and-outbound` backend and Web Push: unread badges, category and date grouping, mark-read and dismissal, a preferences entry point, and push registration and click handling. It builds on the notification list/read/dismiss contract and the tray design of `client-architecture`; it does not define a second inbox or deliver notifications itself.

## ADDED Requirements

### Requirement: One notification centre, one store

The shell SHALL keep one in-memory notification store and render one centre. The status-bar bell and the dock's tray slot, when present, SHALL open the same centre and show the same unread count. Opening a notification SHALL mark it read and resolve its subject through the existing object resolver; a notification without a subject SHALL expand in the centre instead of navigating.

#### Scenario: Two entry points, one state

- **WHEN** the member opens the centre from the status bar, marks a notification read, closes it and opens it from the dock tray
- **THEN** the dock's badge and the centre show the same read state and unread count

#### Scenario: Open an object notification

- **WHEN** the member activates a notification whose subject is a Photos album they may view
- **THEN** the notification is marked read and the album opens in a Photos window at its deep link

#### Scenario: Subject no longer visible

- **WHEN** the member activates a notification whose subject is null because the share was revoked
- **THEN** the stored title and body expand in the centre, no window opens and the shell says the item was not found only if a subject was present

#### Scenario: Mark all read

- **WHEN** the member chooses "Mark all read"
- **THEN** the request carries `{"all": true}`, the unread count becomes the response's `unread_count`, and every visible row loses its unread state

### Requirement: The unread badge is a count, never content

The status-bar bell and the dock tray SHALL show the unread count from the latest list or `read`/`dismissed` event data, capped at `99+`, with the count in the accessible name. The count SHALL NOT be written to `document.title`, the favicon, the URL or persistent browser storage.

#### Scenario: Count cap

- **WHEN** the unread count is 143
- **THEN** the badge shows `99+` and the accessible name says "Notifications, 143 unread"

#### Scenario: Reading in another tab

- **WHEN** another tab marks all read and the `dev.stube.core.notification.read` event carries `unread_count: 0`
- **THEN** this tab's badge shows no count without refetching the list

#### Scenario: No content in the title

- **WHEN** a share notification with the title "Holiday album" arrives
- **THEN** `document.title` does not contain "Holiday album" and the badge reveals only a number

### Requirement: Notifications are grouped locally

The centre SHALL group notifications by category, using the category title from the preferences response and falling back to the category id, and inside each category by `Today`, `Yesterday` and `Earlier`. Rows SHALL stay newest first within a bucket. A category with more than five rows SHALL collapse behind "Show N more". The unread filter SHALL show only unread rows without changing the server's order.

#### Scenario: Two categories

- **WHEN** the caller has three sharing notifications and one household notification
- **THEN** the centre shows a "Sharing" group with three rows and a "Household" group with one

#### Scenario: Date buckets

- **WHEN** a notification was created yesterday and another ten days ago
- **THEN** they appear under Yesterday and Earlier respectively, newest first in each bucket

#### Scenario: Collapsed group

- **WHEN** a category has eight notifications
- **THEN** five rows show, followed by "Show 3 more", and expanding reveals the rest without a request

#### Scenario: Preferences unavailable

- **WHEN** the preferences request fails
- **THEN** grouping still works with the category ids as labels and the centre does not fail

### Requirement: Notification writes are explicit and honest

Marking read, marking all read and dismissing SHALL call the existing notification endpoints, SHALL require a successful response before the row's state changes, and SHALL NOT auto-retry a mutating request. A retried request SHALL carry the shell's usual `Idempotency-Key`, so the server applies it once. A failed write SHALL leave the row and the badge unchanged and SHALL show the problem's title.

#### Scenario: Dismiss

- **WHEN** the member dismisses a notification and the server answers 204
- **THEN** the row disappears, the unread count follows the next event or response, and other tabs receive the `dismissed` event

#### Scenario: Dismissed elsewhere

- **WHEN** the member dismisses a notification that another tab already dismissed and the server answers 404 `urn:stube:problem:not-found`
- **THEN** the row disappears as already gone and no error toast is shown

#### Scenario: Dismiss fails

- **WHEN** the dismissal answers 429 `urn:stube:problem:rate-limited`
- **THEN** the row stays, the problem title is shown, and the action is disabled until `Retry-After`

#### Scenario: Read fails

- **WHEN** marking a notification read fails with a network error
- **THEN** the row stays unread, a toast says it could not be marked read, and opening the notification again retries the write

#### Scenario: Retried mutation

- **WHEN** a mark-read request is retried with the same `Idempotency-Key` after a network failure
- **THEN** the server's stored response is returned and the notification is read once

### Requirement: The centre reports loading, empty, error and offline states

The centre SHALL show a loading state before the first page, a distinct empty state, a problem view for a failed list request, and an offline state with the last in-memory list marked "Offline". A failed refresh SHALL keep the previous list only when it is visibly marked stale; a failure for a changed filter SHALL clear the list. Writes SHALL be disabled offline.

#### Scenario: Empty

- **WHEN** the caller has no notifications
- **THEN** the centre says there are no notifications and offers the preferences entry

#### Scenario: Rate limited list

- **WHEN** the list answers 429 `urn:stube:problem:rate-limited` with `Retry-After: 30`
- **THEN** the centre shows the problem title, keeps Retry disabled for 30 seconds, and does not retry by itself

#### Scenario: Forbidden

- **WHEN** the list answers 403 `urn:stube:problem:forbidden`
- **THEN** the centre shows the problem title and does not show a cached list from another session

#### Scenario: Offline

- **WHEN** the browser is offline and the centre was opened before
- **THEN** the last in-memory list is shown with an "Offline" label, mark-read and dismiss are disabled, and a reconnect refreshes once

#### Scenario: Reload offline

- **WHEN** the member reloads the shell while offline
- **THEN** the centre has no list to show, says notifications need a connection, and does not read one from browser storage

### Requirement: Notification content stays in the current household and account

The shell SHALL render only the response for the signed-in account and the current household, as the server scopes it. It SHALL rely on the server's own-row filtering and SHALL NOT add a recipient parameter or request another account's rows. It SHALL clear the store before a household switch, abort in-flight list requests, and discard a response that belongs to a previous household generation.

#### Scenario: Household switch

- **WHEN** the member switches from household A to household B
- **THEN** no notification, unread count or category title from A is visible in B before B's list arrives

#### Scenario: Another member's notification

- **WHEN** Bob lists notifications in a household where Alice also has one
- **THEN** the response contains only Bob's rows, the centre shows no row for Alice, and the request sends no recipient parameter

#### Scenario: Another household's notification

- **WHEN** the member is bound to household B while a notification exists in household A
- **THEN** the list request is made with B's session, no A row is rendered, and a delayed A response is discarded by the generation guard

#### Scenario: Share-link principal

- **WHEN** the list request answers 403 `urn:stube:problem:forbidden` for a link session
- **THEN** the centre shows the problem title and no notification content

#### Scenario: Token without a household

- **WHEN** the list request answers 403 `urn:stube:problem:household-required`
- **THEN** the centre shows the problem title and no cached content

### Requirement: Notification content is never written to browser storage

The shell SHALL NOT store notification titles, bodies, actor names or subject ids in `localStorage`, `sessionStorage`, IndexedDB, the URL or the document title. It SHALL clear the in-memory store on sign-out.

#### Scenario: Sign-out

- **WHEN** the member signs out
- **THEN** the in-memory store is cleared and the next sign-in fetches its own list

#### Scenario: No notification content at rest

- **WHEN** the member opens several notifications and inspects browser storage
- **THEN** no title, body, actor name or subject id from those notifications is present

### Requirement: Notification events update the centre without carrying text

The shell SHALL consume `dev.stube.core.notification.created`, `.read` and `.dismissed` from the shared event stream. It SHALL take `unread_count` from the event data, refetch the first page after a `created` event (debounced) because event data carries no title or body, update rows on `read`, and remove rows on `dismissed`. It SHALL ignore events for a household generation that is no longer current.

#### Scenario: New notification

- **WHEN** a `created` event arrives while the centre is closed
- **THEN** the unread count increases immediately, a toast or live-region announcement says "New notification", and one debounced refetch adds the row

#### Scenario: Read in another tab

- **WHEN** another tab marks two notifications read and the `read` event carries their ids and the new count
- **THEN** this tab marks exactly those rows read and updates the badge

#### Scenario: Dismissed in another tab

- **WHEN** a `dismissed` event names a notification this tab shows
- **THEN** the row is removed without a refetch

#### Scenario: Event without text

- **WHEN** a `created` event is processed
- **THEN** no title, body or actor name is read from the event, and the row appears only after the refetch

#### Scenario: Old household event

- **WHEN** an event from household A arrives after the switch to household B has started
- **THEN** it does not change B's unread count or list

### Requirement: Preferences and Web Push are opt-in

The centre SHALL link to Settings → Notifications and SHALL NOT prompt for notification permission on open, on sign-in or on a page load. A device subscription SHALL be requested only from an explicit "Notify me on this device" action inside a click handler, using the VAPID key the server advertises; the subscription SHALL be registered with the existing push subscription route. The toggle SHALL explain denied, unsupported, unconfigured and over-limit states without retrying in a loop.

#### Scenario: Enable on this device

- **WHEN** the member activates "Notify me on this device" and grants permission
- **THEN** the browser subscribes with `userVisibleOnly: true`, the shell registers the subscription, and Settings shows the device

#### Scenario: No automatic prompt

- **WHEN** the member signs in or opens the centre for the first time
- **THEN** the browser shows no notification permission prompt

#### Scenario: Permission denied

- **WHEN** the member denies the permission prompt
- **THEN** the toggle stays off, explains that the browser blocked notifications, and does not ask again until the member acts again

#### Scenario: Web Push not configured

- **WHEN** the manifest or discovery has no `web_push` key
- **THEN** the toggle is hidden and the preferences page says this server does not offer push

#### Scenario: Subscription limit

- **WHEN** registration answers 409 `urn:stube:problem:notify:subscription-limit`
- **THEN** the shell names the limit and links to Settings to remove a device

#### Scenario: Preferences change

- **WHEN** the member turns off a channel in Settings → Notifications
- **THEN** the change is sent to the preferences endpoint and later notifications honour it; the centre does not keep a second preference

### Requirement: Push clicks open only allowed targets

The service worker SHALL handle `push` and `notificationclick` only. It SHALL show the payload's title and body as received, SHALL focus an existing shell tab and post the notification target when possible, and otherwise open a window. It SHALL open only same-origin URLs whose path starts with `/app/` or that are exactly `/?open=<global id>` or `/?notifications=<id>`; any other target SHALL open `/`. The worker SHALL cache nothing.

#### Scenario: Object link

- **WHEN** a push carries `/?open=stube:photos:album:<id>`
- **THEN** clicking it opens or focuses the shell at that URL

#### Scenario: Notification link

- **WHEN** a push carries `/?notifications=stube:core:notification:<id>`
- **THEN** clicking it opens the centre with that notification focused

#### Scenario: Foreign link

- **WHEN** a push carries `https://evil.example/` or a same-origin path outside the allow-list
- **THEN** clicking it opens `/` and not the supplied URL

#### Scenario: Existing tab

- **WHEN** a shell tab is already open and a push is clicked
- **THEN** that tab is focused and the target is delivered to it without opening a duplicate window

#### Scenario: Preview off

- **WHEN** the member set `push_preview: false`
- **THEN** the system notification shows "New notification" and no body, and still opens the allowed target

### Requirement: The centre is accessible at every size

The centre SHALL be a dialog with a labelled heading, grouped lists and buttons that expose unread state in their accessible names. It SHALL support keyboard-only operation, return focus to the opener on Escape, announce a new unread notification once without reading its content over unrelated work, and remain usable at 200 % text and 390 px width. Axe-core SHALL report zero WCAG 2.2 A/AA violations in loading, empty, populated, grouped, error and offline states.

#### Scenario: Keyboard only

- **WHEN** a keyboard-only member opens the centre from the status bar, moves through groups, marks one read, dismisses another and presses Escape
- **THEN** every step works, no focus is trapped outside the dialog, and focus returns to the bell

#### Scenario: Screen reader row

- **WHEN** a screen reader reads an unread share notification
- **THEN** it announces the title, the category, "unread" and the available actions, and the body only when the row is expanded

#### Scenario: 200 % text

- **WHEN** the browser zoom is 200 % at 1280×800
- **THEN** group headings, rows and actions wrap without clipping and the centre scrolls

#### Scenario: Axe

- **WHEN** axe-core scans the centre in each of its states
- **THEN** it reports zero violations of WCAG 2.2 A and AA rules

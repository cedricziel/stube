# Spec Delta

## Purpose

The web desktop is the one place where people use Stube in a browser: a windowed desktop with a dock and launcher, several apps open at once, a layout that is kept per account, and a compact one-app-at-a-time mode on phones.

## ADDED Requirements

### Requirement: The shell is served at the root

The server SHALL serve the shell document for `GET /` and for every `GET /app/{path}` without requiring authentication, with `Cache-Control: no-cache`. The document SHALL contain no user data; the shell loads the session and the household's apps after it starts.

#### Scenario: Anonymous visitor

- **WHEN** a browser without a session cookie requests `/app/files/folder/stube:files:folder:0190aa00-0000-7000-8000-000000000001`
- **THEN** the response is 200 with the shell document and the shell sends the browser to sign-in with that path as the return target

#### Scenario: Deep link of a signed-in member

- **WHEN** a signed-in member opens `/app/files/folder/<id>`
- **THEN** the desktop shows a Files window at route `/folder/<id>`

#### Scenario: Deep link to an app turned off for the household

- **WHEN** a signed-in member opens `/app/notes/note/<id>` while `notes` is off for the household
- **THEN** no window opens and a notice says that the app is not available in this household

### Requirement: Windows open, focus and stack

Opening an app SHALL create a window with the app's default size placed in a cascade inside the desktop area. Focusing a window SHALL raise it above all others and move keyboard focus into it. The shell SHALL keep a most-recently-used order of windows.

#### Scenario: Open two apps

- **WHEN** a member opens Files and then Photos from the dock
- **THEN** two windows are visible, Photos is focused and on top, and its position is offset by 32 px from the Files window

#### Scenario: Click a background window

- **WHEN** the member clicks inside the Files window behind Photos
- **THEN** Files is raised to the top and focused, and the click reaches the clicked control

### Requirement: Windows move and resize within the desktop

A window SHALL move by dragging its title bar and resize from its edges and corners. It SHALL never become smaller than its app's minimum size, and its title bar SHALL stay reachable inside the desktop area, also after the viewport shrinks.

#### Scenario: Resize below the minimum

- **WHEN** a member drags a window's corner to make it 100×100 px while the app's minimum size is 360×280
- **THEN** the window stops at 360×280

#### Scenario: Viewport shrinks

- **WHEN** the browser window narrows so that a window's title bar would leave the desktop area
- **THEN** the window is moved back so that its title bar is inside the area

### Requirement: Windows snap to edges and corners

Releasing a window drag near the left or right edge SHALL snap it to that half of the desktop area, near a corner to that quarter, and near the top edge to maximised, with a preview while hovering. Moving a snapped window SHALL restore its previous size.

#### Scenario: Snap left

- **WHEN** a member drags a window until the pointer is within 8 px of the left edge and releases
- **THEN** the window fills the left half of the desktop area

#### Scenario: Unsnap

- **WHEN** the member drags the snapped window away from the edge
- **THEN** the window returns to its size before snapping

### Requirement: Windows minimise and maximise

A window SHALL be maximisable to fill the desktop area and restorable to its previous geometry; double-clicking the title bar SHALL toggle maximise. A minimised window SHALL disappear from the desktop, stay represented in the dock, and return to its geometry and to the top when restored.

#### Scenario: Minimise and restore

- **WHEN** a member minimises the Files window and then clicks Files in the dock
- **THEN** the window reappears at its previous position and size, on top and focused

#### Scenario: Maximise excludes the dock

- **WHEN** a member maximises a window
- **THEN** the window covers the desktop area and does not cover the dock or the mini-player

### Requirement: Several windows per app

An app whose bundle allows several windows SHALL open a new window on `Mod`+click or middle click of its dock item. An app that allows one window SHALL focus its existing window instead. A dock item with several windows SHALL list them on click.

#### Scenario: Second Files window

- **WHEN** a member with one Files window open `Mod`-clicks the Files dock item
- **THEN** a second Files window opens and each window keeps its own route

#### Scenario: Single-window app

- **WHEN** a member `Mod`-clicks the dock item of an app whose bundle sets `multi: false` while its window is open
- **THEN** no new window opens and the existing window is focused

### Requirement: Open windows are limited

The shell SHALL keep at most 24 windows open. Opening another SHALL show a message and leave the open windows unchanged.

#### Scenario: Twenty-fifth window

- **WHEN** 24 windows are open and the member opens another app
- **THEN** no window opens and a toast explains the limit

### Requirement: The dock lists apps and windows

The dock SHALL show the launcher, the pinned apps, apps with open windows that are not pinned, the notification tray, the mini-player host and the account menu. Its apps SHALL come from the household's UI manifest; badges set by windows SHALL show on their app's item.

#### Scenario: Running app not pinned

- **WHEN** a member opens Search from the launcher while Search is not pinned
- **THEN** a Search item with a running indicator appears in the dock until its last window closes

#### Scenario: Badge

- **WHEN** a Files window sets its badge to 3
- **THEN** the Files dock item shows 3

### Requirement: The launcher opens apps

The launcher SHALL list the household's apps with navigation entries and the system apps the person may use, filtered as the person types, and SHALL open or focus the chosen app.

#### Scenario: Filter apps

- **WHEN** a member opens the launcher and types "pho"
- **THEN** Photos is listed under Apps and pressing Enter opens or focuses it

#### Scenario: Admin app hidden from members

- **WHEN** a `member` without the instance-admin flag opens the launcher
- **THEN** Admin is not listed

### Requirement: An empty desktop points to the apps

While no window is open, the desktop SHALL say so and offer the launcher; when the household has no app with a navigation entry, it SHALL say that there are no apps to open and offer Admin to a person who may use it, or tell anyone else to ask a household admin. The shell reads the manifest at boot, so the hint tells the admin to reload after turning apps on.

#### Scenario: No window open

- **WHEN** a member with Files enabled signs in on a fresh desktop
- **THEN** the desktop says that no apps are open and a button opens the launcher

#### Scenario: No apps turned on

- **WHEN** an owner signs in to a household without enabled apps
- **THEN** the desktop says that there are no apps to open yet and a button opens Admin, while a member sees the advice to ask a household admin instead

### Requirement: The account menu switches households

The account menu SHALL list the households the account belongs to and SHALL switch the session to the chosen household, after which the shell reloads with that household's apps and desktop.

#### Scenario: Switch household

- **WHEN** a member of households A and B chooses B in the account menu
- **THEN** the session is bound to B, the page reloads, and the dock shows B's apps

### Requirement: Desktop state is kept per account and household

`GET /api/v1/ui/desktop` and `PUT /api/v1/ui/desktop` SHALL read and replace the caller's desktop state (windows with app, route and geometry, stacking order, focused window, dock and appearance preferences) in the current household. Only `User` principals SHALL use them.

#### Scenario: Restore after reload

- **WHEN** a member arranges three windows, waits two seconds and reloads the page
- **THEN** the same three windows reappear with their routes, positions, sizes and stacking order

#### Scenario: Nothing stored yet

- **WHEN** a member who never saved a desktop calls `GET /api/v1/ui/desktop`
- **THEN** the response is 200 with no windows and the enabled apps with navigation entries pinned

#### Scenario: Other household

- **WHEN** the member switches to household B
- **THEN** the desktop shows B's stored state, not A's

#### Scenario: Share-link principal

- **WHEN** a share-link token calls `GET /api/v1/ui/desktop`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Instance-admin token

- **WHEN** a token with only `instance:admin` calls `GET /api/v1/ui/desktop`
- **THEN** the response is 403 with problem type `urn:stube:problem:household-required`

#### Scenario: Missing write scope

- **WHEN** a token without `core:write` calls `PUT /api/v1/ui/desktop`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and the stored state is unchanged

### Requirement: Desktop state is validated and bounded

The server SHALL reject a desktop state that violates its schema with 400 `validation` and JSON pointers, a body over 64 KiB with 413 `payload-too-large`, and a stale `If-Match` with 412 `precondition-failed`. A `PUT` SHALL accept an `Idempotency-Key`.

#### Scenario: Too many windows

- **WHEN** a `PUT /api/v1/ui/desktop` lists 25 windows
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and a pointer to `/windows`

#### Scenario: Oversized state

- **WHEN** a `PUT` body is 70 KiB
- **THEN** the response is 413 with problem type `urn:stube:problem:payload-too-large`

#### Scenario: Stale version

- **WHEN** a `PUT` carries `If-Match` with a version that is no longer current
- **THEN** the response is 412 with problem type `urn:stube:problem:precondition-failed` and nothing changes

#### Scenario: Retried save

- **WHEN** a `PUT` is retried with the same `Idempotency-Key` and body
- **THEN** the stored response is returned and the version advances once

#### Scenario: Reused key with another body

- **WHEN** a `PUT` reuses an `Idempotency-Key` with a different body
- **THEN** the response is 422 with problem type `urn:stube:problem:idempotency-key-reused`

### Requirement: Stored windows of unavailable apps are dropped

When restoring the desktop, the shell SHALL drop windows of apps that are not in the current UI manifest and re-clamp all geometry to the current desktop area.

#### Scenario: App turned off since last visit

- **WHEN** the stored desktop has a Photos window and Photos was turned off for the household
- **THEN** the restored desktop has no Photos window and the other windows are unchanged

### Requirement: Desktop state is purged with the household or membership

When a household is deleted, its desktop states SHALL be deleted; when a membership ends, the account's desktop state in that household SHALL be deleted.

#### Scenario: Member leaves

- **WHEN** an account leaves household H
- **THEN** its desktop state row for H no longer exists

#### Scenario: Household deleted

- **WHEN** household H is deleted
- **THEN** no desktop state row of H remains after its purge

### Requirement: Phones get one full-screen app at a time

Below the compact breakpoint (720 CSS px) the shell SHALL show one app full screen, offer an app switcher, tray and launcher in a bottom bar, map back navigation to browser history, and neither save nor apply the desktop layout.

#### Scenario: Phone width

- **WHEN** a member opens the shell in a 390×844 viewport and opens Files and then Photos
- **THEN** only Photos is visible, the switcher lists both, and the browser back action returns to the previous screen

#### Scenario: Layout untouched on the phone

- **WHEN** the member changes apps on the phone and later opens the desktop at 1440×900
- **THEN** the desktop shows the layout saved from the desktop, plus the windows opened on the phone at default geometry

#### Scenario: Rotate a tablet across the breakpoint

- **WHEN** the viewport grows from 560 px to 900 px wide
- **THEN** the open apps become windows without reloading their content

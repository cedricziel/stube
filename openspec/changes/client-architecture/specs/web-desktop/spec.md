# Spec Delta

## Purpose

The web desktop is the one place where people use Stube in a browser: a windowed desktop with a dock and launcher, several apps open at once, window layout kept per tab and signed-in identity for the tab's session, account-persistent dock and appearance preferences, and a compact one-app-at-a-time mode on phones.

## ADDED Requirements

### Requirement: The shell is served at the root

The server SHALL serve the shell document for `GET /` and for every `GET /app/{path}` without requiring authentication, with `Cache-Control: no-cache`. The document SHALL contain no user data; the shell loads the session and the household's apps after it starts.

#### Scenario: Anonymous visitor

- **WHEN** a browser without a session cookie requests `/app/files/folder/stube:files:folder:0190aa00-0000-7000-8000-000000000001`
- **THEN** the response is 200 with the shell document and the shell sends the browser to sign-in with that path as the return target

#### Scenario: Deep link of a signed-in member

- **WHEN** a signed-in member opens `/app/files/folder/<id>`
- **THEN** the desktop shows a Files window at route `/folder/<id>`

#### Scenario: Short address of a system app

- **WHEN** a member opens `/app/settings` or `/app/admin`
- **THEN** the Settings or Admin window opens

#### Scenario: Unknown address

- **WHEN** a browser asks, accepting `text/html`, for an address nothing answers outside `/api`, `/dav`, `/mcp` and `/.well-known`
- **THEN** the response is 404 with a page that says it does not exist and offers Stube, while other clients get the problem document

#### Scenario: Deep link to an app turned off for the household

- **WHEN** a signed-in member opens `/app/notes/note/<id>` while `notes` is off for the household
- **THEN** no window opens and a notice says that the app is not available in this household

### Requirement: Windows open, focus and stack

Opening an app SHALL create a window inside the desktop area: large and centred for an app that asks for 800 px or more, or for nothing, and at the app's size in a cascade for a narrower one. Focusing a window SHALL raise it above all others and move keyboard focus into it. The shell SHALL keep a most-recently-used order of windows.

#### Scenario: Large by default

- **WHEN** a member opens Files for the first time on a 1440×900 screen
- **THEN** its window is about 1050×790 and centred

#### Scenario: Open two apps

- **WHEN** a member opens Files and then Photos from the dock
- **THEN** two windows are visible, Photos is focused and on top, and its position is offset by 32 px from the Files window

#### Scenario: Click a background window

- **WHEN** the member clicks inside the Files window behind Photos
- **THEN** Files is raised to the top and focused, and the click reaches the clicked control

### Requirement: An app's window comes back where it was

An app with no window open SHALL get back the size and position the person last gave it on this device, kept inside the screen: by a move or resize that ended, or as it was on close.

#### Scenario: The place comes back

- **WHEN** a member moves and resizes Files, closes it and opens it again, also after a reload
- **THEN** it opens where and as large as it was, or as much of that as the screen holds

#### Scenario: The tab is closed

- **WHEN** a member resizes Files, closes the browser tab and opens Stube in a new one
- **THEN** Files opens at that size and position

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

### Requirement: A link shows an app that is already open

Following a link to an app that is already open SHALL show it in the window at that route, else in the most recently used one of the app, which takes focus, also when minimised. It SHALL NOT open another window, except as "Opening keeps unfinished input" requires.

#### Scenario: A link to another view of an open app

- **WHEN** a member follows `/app/photos/albums` while the Photos window shows the library
- **THEN** that window shows the albums and no second Photos window opens

### Requirement: Opening keeps unfinished input

A link, a notification, a search result, an app entry in the launcher and an app opening another SHALL NOT change the route of a window that holds typed, uncleared text or an open dialog. Text in a search field, or in a field inside a search landmark, SHALL NOT count.

Where the app allows several windows, a new window SHALL open. Where it allows only one, the shell SHALL keep that window as it is, focus it and show one notice that says so and offers "Open anyway".

#### Scenario: A link while something is half typed

- **WHEN** a member follows `/app/files/folder/c` while their latest Files window has an open dialog
- **THEN** a new Files window shows the folder and the other window keeps its route and dialog

#### Scenario: A link while the only window holds input

- **WHEN** a member follows a link into an app with `multi: false` whose window has a half-typed field
- **THEN** the window keeps its route and text, takes focus and says to try again afterwards

#### Scenario: A notification while the only window holds input

- **WHEN** a member opens a notification about an item of that app
- **THEN** the window keeps its route and text, takes focus and says to try again afterwards

#### Scenario: A half-typed search

- **WHEN** a member follows a link into an app whose window holds only text in a search field
- **THEN** that window shows the link's view

### Requirement: A refused view can be opened anyway

The notice SHALL stay until it is used or dismissed, and a newer request for the app SHALL replace it. "Open anyway" SHALL show the requested view in the app's window as it is then, or in a new window when it has been closed.

#### Scenario: The person opens it anyway

- **WHEN** a member presses "Open anyway" on that notice
- **THEN** the window shows the requested view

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

### Requirement: The dock offers the mark, search and the time

The launcher button SHALL be the Stube mark and each app a tile in its own colour. The dock SHALL offer search with its shortcut, and show the time and date as the person's language and region write them. However many apps are shown, search SHALL stay reachable, as an icon where there is no room for the field. Compact mode SHALL keep the mark, search, the open windows and the account.

#### Scenario: Many apps

- **WHEN** more apps are shown than the dock has room for
- **THEN** the apps scroll and search stays in view

#### Scenario: Phone

- **WHEN** a member uses Stube at 390 px
- **THEN** the bar at the bottom has the Stube mark, search and the account, and the open windows once there are any

#### Scenario: German

- **WHEN** the person's browser is set to German
- **THEN** the clock shows a 24-hour time and a German date

### Requirement: The launcher opens apps

The launcher SHALL list the household's apps with navigation entries and the system apps the person may use, filtered as the person types, and SHALL open or focus the chosen app.

#### Scenario: Filter apps

- **WHEN** a member opens the launcher and types "pho"
- **THEN** Photos is listed under Apps and pressing Enter opens or focuses it

#### Scenario: No app that is not there

- **WHEN** a system app has no view yet, such as Search, whose job the launcher's field does
- **THEN** the launcher does not list it

#### Scenario: Admin app hidden from members

- **WHEN** a `member` without the instance-admin flag opens the launcher
- **THEN** Admin is not listed

### Requirement: The launcher groups what it finds

The launcher SHALL be a panel over a dimmed desktop. It SHALL show matching albums first among the results, then each app's results under the app's name and tile. It SHALL offer a filter for every app that returned something, and, where an app has a full list of results, a choice that opens it with the same words. It SHALL NOT change which search is run.

#### Scenario: Filter by app

- **WHEN** a search returns files and photos and the member picks Photos
- **THEN** only the Photos results are shown

#### Scenario: Show all files

- **WHEN** a member picks "Show all in Files"
- **THEN** a Files window opens its search with the same words

### Requirement: Matching photos are shown with their number

Where photos match a search, the launcher SHALL show the first four of them beside each other, and below them a choice that shows the rest in place. That choice SHALL name how many there are when this is known. These photos SHALL NOT take the place of other results.

#### Scenario: Show all photos

- **WHEN** 38 photos match and the member picks "Show all 38"
- **THEN** the Photos filter is on and all 38 are shown, with the fifth one chosen

#### Scenario: Many photos before a file

- **WHEN** 60 photos match better than the 12 files that match
- **THEN** four photos and the first eight files are shown

#### Scenario: Photos behind many files

- **WHEN** the first eight results are files and photos match too
- **THEN** four photos are shown below the files, and the Photos filter is offered

#### Scenario: More photos than are counted

- **WHEN** more than 100 photos match
- **THEN** the choice names no number, and "More results" reads on

### Requirement: A search result says more about what was found

The launcher SHALL show the subtitle the search sends, such as where a file lies. It SHALL show photos with their picture and date, albums with cover, count and who shared them, and songs with their length, asking the owning module only for results in view and only for what this person may see. Results SHALL show at once, and rows SHALL NOT move when details arrive.

#### Scenario: A long path

- **WHEN** a file's path is longer than its row
- **THEN** the folders in the middle are cut and the last folder stays readable

#### Scenario: The length of a song

- **WHEN** a song of three minutes and 42 seconds is found
- **THEN** its row shows its artist and album at once, and 3:42 at its end when Music has answered

#### Scenario: Details are refused

- **WHEN** the module refuses or no longer has what is asked
- **THEN** the result stays plain, without an error

### Requirement: An empty desktop points to the apps

While no window is visible, the desktop SHALL show Home (change `web-home`) with a tile for each app; when the household has no app with a navigation entry, it SHALL instead say that there are no apps to open and offer Admin to a person who may use it, or tell anyone else to ask a household admin. The shell reads the manifest at boot, so the hint tells the admin to reload after turning apps on.

#### Scenario: No window open

- **WHEN** a member with Files enabled signs in on a fresh desktop
- **THEN** the desktop shows Home with a Files tile that opens Files

#### Scenario: No apps turned on

- **WHEN** an owner signs in to a household without enabled apps
- **THEN** the desktop says that there are no apps to open yet and a button opens Admin, while a member sees the advice to ask a household admin instead

### Requirement: The account menu switches households

The account menu SHALL list the households the account belongs to and SHALL switch the session to the chosen household, after which the shell reloads with that household's apps and desktop.

#### Scenario: Switch household

- **WHEN** a member of households A and B chooses B in the account menu
- **THEN** the session is bound to B, the page reloads, and the dock shows B's apps

### Requirement: Dock and appearance preferences are kept per account and household

`GET /api/v1/ui/desktop` and `PUT /api/v1/ui/desktop` SHALL read and replace the caller's dock and appearance preferences in the current household. Only `User` principals SHALL use them. For version 1 compatibility, the server MAY return legacy `windows`, `order` and `focused` fields; the shell SHALL ignore those fields and SHALL write them empty.

#### Scenario: Preferences persist across tabs and sessions

- **WHEN** a member changes dock pins or appearance preferences and reloads or opens another tab
- **THEN** the same preferences are loaded from the account's household desktop state

### Requirement: Window layout is scoped to the signed-in tab session

Open-window layout SHALL live in the current browser tab's session storage, scoped to the signed-in account and household, and SHALL survive reloads in that tab only. The shell SHALL clear that tab's layout after sign-out or when boot discovers there is no signed-in session.

#### Scenario: Window layout survives reload in its tab

- **WHEN** a member opens and arranges three windows, waits two seconds and reloads the same tab while signed in to the same account and household
- **THEN** those windows reappear with their routes, positions, sizes and stacking order

#### Scenario: A new tab starts with no open windows

- **WHEN** a member opens the shell in a new tab in the same account and household
- **THEN** no windows are restored in that tab while the account-persistent dock and appearance preferences are loaded

#### Scenario: A different identity does not inherit tab layout

- **WHEN** the current tab signs in to another account or switches households
- **THEN** it starts with no windows from the previous identity

#### Scenario: Sign-out starts a clean tab session

- **WHEN** a member signs out and signs in again in the same tab
- **THEN** no windows from the previous signed-in session are restored

#### Scenario: Legacy server layout is ignored

- **WHEN** the server returns a version 1 desktop state containing windows saved by an older shell
- **THEN** the shell restores no windows from that response and continues to load its tab-scoped layout

#### Scenario: Nothing stored yet

- **WHEN** a member who never saved a desktop calls `GET /api/v1/ui/desktop`
- **THEN** the response is 200 with no windows and the enabled apps with navigation entries pinned

#### Scenario: Other household preferences

- **WHEN** the member switches to household B
- **THEN** the desktop loads B's dock and appearance preferences, not A's, and starts with no windows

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

- **WHEN** the data of household H is deleted for good
- **THEN** no desktop state row of H remains

### Requirement: Window geometry returns after a narrow viewport

When a desktop viewport narrows and then widens in the same tab, the shell SHALL restore the window geometry saved before the temporary shrink. A temporary clamp made only to keep a title bar reachable SHALL NOT replace the tab's saved geometry.

#### Scenario: Desktop width returns after a narrow resize

- **WHEN** a member arranges a window on a wide viewport, narrows the same tab, then widens it again without moving or resizing the window
- **THEN** the window returns to its prior position and size, re-clamped only if the viewport is still smaller than that geometry

### Requirement: System-app navigation adapts to its window

Admin and Settings navigation SHALL use the width of the app window, not the browser viewport, to choose its layout. At narrow widths the navigation SHALL use the available content width, retain its labelled navigation landmark and current-page state, and keep every destination keyboard reachable.

#### Scenario: Narrow Admin window

- **WHEN** Admin is open in a narrow desktop window
- **THEN** its navigation moves above the content, uses the full window width, and remains keyboard accessible with the current section identified

### Requirement: Phones get one full-screen app at a time

Below the compact breakpoint (720 CSS px) the shell SHALL show one app full screen, offer Home, search, an app switcher and the tray in a bottom bar, map back navigation to browser history, and neither save nor apply desktop window geometry. Each bottom-bar control SHALL show its name under its icon, and SHALL be marked as current where it stands for what is in front: the open apps for a window, else Home.

#### Scenario: Phone width

- **WHEN** a member opens the shell in a 390×844 viewport and opens Files and then Photos
- **THEN** only Photos is visible, the switcher lists both, and the browser back action returns to the previous screen

#### Scenario: Named bottom bar

- **WHEN** a member opens Files in a 390 px wide viewport
- **THEN** every bottom-bar control shows its name, and the one for the open apps is marked as current

#### Scenario: Back closes what lies over the app

- **WHEN** the launcher, a search, a sheet or a photo viewer is open and the member uses the browser's back action
- **THEN** it closes, the app stays as it was, at the same scroll position, and the browser does not leave Stube

#### Scenario: Close button in the launcher

- **WHEN** the launcher fills a phone's screen
- **THEN** it shows a Close button

#### Scenario: Layout untouched on the phone

- **WHEN** the member changes apps on the phone and later opens the desktop at 1440×900
- **THEN** the desktop shows the layout saved from the desktop, plus the windows opened on the phone at default geometry

#### Scenario: Rotate a tablet across the breakpoint

- **WHEN** the viewport grows from 560 px to 900 px wide
- **THEN** the open apps become windows without reloading their content

### Requirement: The bottom bar stays one row

The bottom bar SHALL be one row at any text size. Where the names of its controls do not fit side by side, only the control marked as current SHALL show its name. Every control SHALL keep its accessible name and a target of at least 44 px.

#### Scenario: Large text on a narrow phone

- **WHEN** a member whose text is twice the usual size opens Files in a 320 px wide viewport
- **THEN** the bar is one row, only the open apps show their name, and a screen reader still says the name of every control

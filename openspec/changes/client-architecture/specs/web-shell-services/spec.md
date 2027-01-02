# Spec Delta

## Purpose

Shell services shared by every app on the web desktop: global search in the launcher, the notification tray and Web Push, the host for background surfaces such as the music mini-player, drag and drop of objects between windows, one shared event stream, and update detection.

## ADDED Requirements

### Requirement: The launcher searches across modules

When the launcher query has at least two characters, the shell SHALL query the core search API for eight results, four albums and up to 100 photos, render them from their object summaries with snippets as plain text, and open the chosen result at its deep link. While the search has further results, the launcher SHALL offer to show more, following the search cursor. Each request for more SHALL read from the first result again, so that every row shown has passed the current access check.

#### Scenario: Find a file and open it

- **WHEN** a member types "invoice" in the launcher and presses Enter on a result of type `files/file`
- **THEN** a window opens at that result's deep link

#### Scenario: Results respect permissions

- **WHEN** Bob types a word that matches only Alice's private file
- **THEN** the launcher shows no result for it, exactly as `GET /api/v1/search` returns none for Bob

#### Scenario: See more results

- **WHEN** a member chooses More results by keyboard or touch
- **THEN** more results appear in search order, and the launcher says when there are none left
- **AND** a result whose share was revoked since it was shown is gone
- **AND** a failed request keeps the rows and offers a retry, and one finishing after the words changed is dropped

#### Scenario: Reopen after losing access

- **WHEN** a member closes the launcher after finding a trip photo and itinerary and a share is revoked
- **THEN** opening the launcher again retains no query, preview or count from the last search
- **AND** repeating the search shows only the current response, even if an earlier request finishes late

#### Scenario: Snippet with markup

- **WHEN** a result's snippet contains `<img src=x onerror=alert(1)>`
- **THEN** the text is shown literally and no element is created from it

#### Scenario: Search fails

- **WHEN** the search request answers 429 with problem type `urn:stube:problem:rate-limited`
- **THEN** the Results section shows the problem's title and the Apps section still works

### Requirement: Search requests do not pile up

The launcher SHALL wait 200 ms after the last keystroke before searching and SHALL abort a running search request when the query changes.

#### Scenario: Fast typing

- **WHEN** a member types "holiday" in under 200 ms
- **THEN** exactly one search request is sent, for "holiday"

### Requirement: The notification tray shows in-app notifications

When the household has a notification provider, the dock SHALL show a tray button with the unread count; the tray SHALL list the caller's notifications newest first, mark them read, and open a notification's object or deep link. It SHALL update from the `dev.stube.core.notification.*` CloudEvents of the shared event stream.

#### Scenario: New notification

- **WHEN** a notification for the member is created while the tray is closed
- **THEN** within 2 s a `dev.stube.core.notification.created` event arrives, the unread count increases and a toast shows the notification's title

#### Scenario: Read in another tab

- **WHEN** the member marks all notifications read in another tab
- **THEN** the `read` event's `unread_count` sets this tab's count to 0

#### Scenario: Open a notification

- **WHEN** the member activates a notification about an album
- **THEN** the notification is marked read and the album opens in a window

#### Scenario: Other members' notifications

- **WHEN** a notification is created for another member of the household
- **THEN** the member's tray and unread count do not change

#### Scenario: No provider

- **WHEN** the UI manifest has `features.notifications: false` and no progress task runs
- **THEN** the dock shows no tray button

### Requirement: Web Push is opt-in per device

The shell SHALL ask for notification permission only from an explicit action in Settings, SHALL register the push subscription with the server, and its service worker SHALL show pushed notifications and open only same-origin `/app/` paths, `/?open=<global id>` and `/?notifications=<id>`.

#### Scenario: Enable on this device

- **WHEN** a member enables "Notify me on this device" and grants permission
- **THEN** a push subscription is registered and a later push shows a system notification

#### Scenario: No automatic prompt

- **WHEN** a member signs in for the first time
- **THEN** the browser shows no notification permission prompt

#### Scenario: Foreign link in a push

- **WHEN** a push message carries the link `https://evil.example/`
- **THEN** clicking the notification opens the shell at `/` instead of that link

#### Scenario: Object link in a push

- **WHEN** a push message carries the link `/?open=stube:photos:album:<id>`
- **THEN** clicking the notification opens the shell at that URL

### Requirement: Notification links open their target

The shell SHALL handle `/?open=<global id>` by resolving the object and opening its deep link, and `/?notifications=<id>` by opening the tray with that notification focused, then replace the URL so a reload does not repeat the action.

#### Scenario: Open an object from an email

- **WHEN** a signed-in member follows `/?open=stube:photos:album:<id>` for an album they can view
- **THEN** a Photos window opens at the album and the URL becomes its `/app/photos/…` deep link

#### Scenario: Object the member cannot see

- **WHEN** the member follows `/?open=` with the id of another member's private file
- **THEN** no window opens and a toast says the item was not found

#### Scenario: Open the tray

- **WHEN** the member follows `/?notifications=<id>`
- **THEN** the tray opens with that notification focused and the URL becomes `/`

### Requirement: Background surfaces outlive windows

A module SHALL be able to start a declared background surface from any of its windows; the shell SHALL host it in the mini-player slot until the surface or the person closes it, also after every window of the module has closed.

#### Scenario: Music keeps playing

- **WHEN** a member starts playback in a Music window, closes that window and opens Files
- **THEN** the mini-player keeps playing and stays visible next to the dock

#### Scenario: Start again with input

- **WHEN** the Music window starts the `player` surface while it is already running
- **THEN** no second surface is mounted and the running surface receives the new input

#### Scenario: Another module takes the slot

- **WHEN** a different module starts its mini-player surface while Music's surface runs
- **THEN** Music's surface is unmounted and the new surface is shown

#### Scenario: Undeclared surface

- **WHEN** a module calls `ctx.background.start("radio")` without declaring `radio` in its bundle
- **THEN** the call fails and nothing is mounted

### Requirement: A surface can start without a window

A background surface declared with `autostart` SHALL be mounted by the shell after boot without any window of its module; the `mini-player` slot SHALL be used only for playback surfaces.

#### Scenario: Restored music queue

- **WHEN** a member with a saved Music queue reloads the desktop without a Music window
- **THEN** the Music `player` surface is mounted and the mini-player shows the queue

#### Scenario: Nothing to restore

- **WHEN** the autostarted surface finds no saved queue and calls `surface.close()`
- **THEN** the mini-player host stays empty

### Requirement: Long-running tasks report progress in the tray

`ctx.progress(taskId, {label, done, total})` SHALL show a tray entry per module and task id with a progress bar, kept after the reporting window closes and removed when the module reports `null` for that task.

#### Scenario: Upload continues after closing the window

- **WHEN** a member starts an upload of 40 files in Files and closes the Files window
- **THEN** the tray keeps the entry "Uploading 40 files" with its progress until Files reports the task as finished

#### Scenario: Tray without notifications

- **WHEN** `features.notifications` is false and an upload task runs
- **THEN** the dock shows the tray button with the task, and hides it when the task ends

### Requirement: Objects can be dragged between windows

A drag of Stube objects SHALL carry `application/x-stube-object` with the objects' global ids, types and titles, plus `text/uri-list` and `text/plain`. A drop target SHALL be highlighted and called only for drags whose object types it accepts.

#### Scenario: Photo from Files into an album

- **WHEN** a member drags an image file from a Files window onto an album in a Photos window that accepts `files/file`
- **THEN** Photos receives the file's global id and adds it through its own API

#### Scenario: Unaccepted type

- **WHEN** the member drags a `files/folder` over a drop target that accepts only `files/file`
- **THEN** the target is not highlighted and the drop does nothing

#### Scenario: Drop outside Stube

- **WHEN** the member drops a dragged file onto a text editor outside the browser
- **THEN** the editor receives the file's title as plain text

### Requirement: Dropped payloads are validated and checked by the server

The shell SHALL refuse a drop payload that is not version 1, has no items or more than 1,000, exceeds 256 KiB, or contains an id that is not a global id matching its type. Targets SHALL act only through APIs that authorize every id.

#### Scenario: Forged payload

- **WHEN** a drop carries an item with `id` `stube:photos:album:<uuid>` and `type` `files/file`
- **THEN** the target's drop handler is not called

#### Scenario: Object the person cannot see

- **WHEN** a valid payload names a file that the member may not view and the target sends it to its API
- **THEN** the API answers 404 with problem type `urn:stube:problem:not-found` and the target shows the problem's title

### Requirement: Send to replaces dragging where dragging is unavailable

The shell SHALL offer "Send to…" for an offered payload, listing the labels of drop targets in other open windows that accept every item, and SHALL deliver the payload to the chosen target as a drop would. This SHALL be the path in compact mode and for keyboard users.

#### Scenario: Keyboard send

- **WHEN** a keyboard user selects a file in Files and presses `Mod+Shift+S`
- **THEN** a dialog lists the Photos album target and choosing it adds the file to the album

#### Scenario: No accepting target

- **WHEN** no open window accepts the selected items' types
- **THEN** the dialog says that no open app accepts them

### Requirement: Files dropped on the desktop go to a share target

Files dropped from the operating system onto the desktop background SHALL offer the enabled apps whose share targets accept their MIME types and open the chosen app with a share intent; the browser SHALL never navigate to a dropped file.

#### Scenario: Drop photos on the desktop

- **WHEN** a member drops two JPEG files on the desktop background and chooses Files
- **THEN** a Files window opens with a share intent carrying both files

#### Scenario: Drop on a window without a target

- **WHEN** a member drops a file on a window area that is no drop target
- **THEN** the page stays where it is and nothing is uploaded

### Requirement: One event stream per browser

The shell SHALL keep at most one event-stream connection per browser profile for all its tabs, relay its messages to every tab, and let another tab take over with the last event id when the connected tab closes.

#### Scenario: Three tabs

- **WHEN** a member has three shell tabs open
- **THEN** the server sees one `GET /api/v1/events?types=dev.stube.core.notification.*` stream from that browser and every tab's subscribers receive the same `StateChange` messages

#### Scenario: Leader tab closes

- **WHEN** the tab holding the stream closes
- **THEN** another tab opens the stream with `Last-Event-ID` set to the last relayed id

### Requirement: Updates are announced, never forced

When the UI manifest's build changes, the shell SHALL show a persistent notice with a Reload action and SHALL NOT reload by itself; when a module leaves the manifest, its windows SHALL say so and close on the next interaction.

#### Scenario: Server upgraded

- **WHEN** the server restarts with a new shell build while a member has the desktop open
- **THEN** after the event stream reconnects a notice offers Reload and the open windows keep working

#### Scenario: Module turned off

- **WHEN** an admin turns Photos off while a member has a Photos window open
- **THEN** after the next manifest refresh the window says that the app was turned off

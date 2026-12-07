# Spec Delta

## Purpose

Gives the web shell one global command surface: `Mod+K` opens a palette that runs contributed
commands, opens indexed objects and settings, and reports predictable, authorization-filtered
quick-search results. Commands, shortcuts and their conflicts are declared once through the SDK;
the palette itself knows no module. The surface is keyboard-first, screen-reader complete,
touch-reachable and honest about loading, empty, stale and failed states.

## ADDED Requirements

### Requirement: One shortcut opens the palette from anywhere

The shell SHALL open the command palette on `Mod+K` (⌘ on Apple platforms, Ctrl elsewhere) from
any focused window before module code sees the key, and SHALL do so while a text field has
focus. `Escape` SHALL close it and restore the previous focus. No command default or user
binding SHALL use a browser- or OS-owned chord; `Mod+K` is the documented exception.

#### Scenario: Open from inside a module window

- **WHEN** focus is in a text field inside a Files window and the member presses `Mod+K`
- **THEN** the palette opens over the whole shell, the focused window stays open behind it, and the palette's input has focus

#### Scenario: Open from the desktop

- **WHEN** no window is open and the member presses `Mod+K`
- **THEN** the palette opens with the recent and command groups populated

#### Scenario: Escape restores focus

- **WHEN** the member opens the palette from the Files window with `Mod+K` and presses `Escape`
- **THEN** the palette closes and focus returns to the control that had focus before opening

#### Scenario: A module does not own the shortcut

- **WHEN** a module also listens for `Mod+K` inside its window
- **THEN** the shell handles the key first, opens the palette, and the module handler does not run

#### Scenario: Other command shortcuts wait for text fields

- **WHEN** focus is in a text field and the member presses a command's `Mod+Alt+N` binding
- **THEN** the character is not entered, the command does not run, and the text field keeps focus

#### Scenario: The shortcut is discoverable

- **WHEN** the member opens the keyboard overview with `Mod+/`
- **THEN** the first row names `Mod+K` as "Open the command palette", and the palette's trigger in the dock has the accessible name "Search or run a command (⌘K)" or its `Ctrl+K` equivalent

### Requirement: Commands, objects and settings share one grouped surface

With an empty query the palette SHALL show recent items, then contributed commands grouped by
source, then Settings sections. With two or more characters it SHALL add a group of object
results from the search service. Groups SHALL have stable, documented order; group headers SHALL
label their listbox; and the keyboard SHALL move through every group as one list, skipping
headers, without the member having to Tab between groups.

#### Scenario: Empty query shows local groups without a request

- **WHEN** the palette opens with an empty query
- **THEN** it shows recents, commands and settings before any network request completes

#### Scenario: Typing filters commands and adds objects

- **WHEN** the member types "inv"
- **THEN** command and settings labels are fuzzy-matched locally, and after the debounce an Objects group shows the server's results for "inv"

#### Scenario: Arrows cross groups

- **WHEN** the active option is the last command and the member presses ArrowDown
- **THEN** the active option becomes the first object result in the next group, and the group header is never active or focusable

#### Scenario: Enter runs the active option

- **WHEN** the member presses Enter on the active option
- **THEN** its command runs, or its object opens at the summary's deep link, and the palette closes unless the command keeps it open

#### Scenario: No extra tab stops

- **WHEN** the member presses Tab inside the palette
- **THEN** focus moves only between the palette's own controls and the result list remains a single tab stop

### Requirement: Modules and the core contribute commands through the SDK

A module SHALL declare a command as a `Command` contribution with an id `<module>:<slug>`,
label, icon, keywords, scope, optional `when`, optional default keybinding and destructive flag.
Its action SHALL navigate to one of the module's `ClientSurface` routes or dispatch to that
module. The shell SHALL contribute its navigation, window and settings commands under `core:`
through the same registry. A module SHALL NOT need palette-specific code.

#### Scenario: A static command is available before its app opens

- **WHEN** a module declares a global navigate command and no window of that module is open
- **THEN** the palette lists the command and running it opens the module at the declared route

#### Scenario: Disabled module contributes nothing

- **WHEN** an admin disables Photos for the household and the manifest refreshes
- **THEN** no Photos command appears in the palette and no Photos object result is shown

#### Scenario: Unauthorized module contributes nothing

- **WHEN** the session lacks `files:read`
- **THEN** the manifest marks Files unauthorized, its commands are not listed, and a hand-crafted execution attempt is not dispatched

#### Scenario: Invalid command is refused at startup

- **WHEN** a module contributes a command with another module's id prefix, an icon outside the registry, or a route outside its `ClientSurface`
- **THEN** startup fails naming the module, command id and reason

#### Scenario: Duplicate id is refused at startup

- **WHEN** two commands of one module use the same id
- **THEN** startup fails naming both contributions and the id

### Requirement: A module registers runtime commands for live context

A module SHALL register selection-dependent commands and dispatch handlers at runtime through
`ctx.commands`, with optional `visible` and `enabled` predicates (the latter may return a
reason) and a `refresh` notification. A registration SHALL end with the window's `signal`, and a
command id SHALL belong to the registering module.

#### Scenario: A runtime command follows the selection

- **WHEN** a Files window registers "Move to trash" through `ctx.commands.register`, visible only while a file is selected
- **THEN** the command appears when the selection is non-empty, disappears when it is cleared, and running it dispatches to that Files window

#### Scenario: Visibility and enabled predicates differ

- **WHEN** a registered command is hidden, or visible but disabled with a reason
- **THEN** the palette omits it, or shows it disabled with the reason and does not run it on Enter

#### Scenario: A closed window leaves no command

- **WHEN** the Files window that registered a command closes
- **THEN** the command disappears from the palette and its handler cannot run

#### Scenario: A foreign id is rejected

- **WHEN** a Photos bundle registers a command whose id starts with `files:`
- **THEN** the registration fails, the command is not added, and the module error is logged

### Requirement: Commands declare context and confirm destructive actions

A command SHALL declare whether it is global, available whenever its module has an open window,
or available only in the focused window. Its `when` predicate SHALL support at least the
window's module, a route prefix and a minimum selection count. A command marked destructive
SHALL require an explicit confirmation that names the action before it runs; cancelling SHALL
change nothing and SHALL leave the palette open.

#### Scenario: Focused scope

- **WHEN** a command declares `scope: "focused"` for Files and a Photos window is focused
- **THEN** the palette does not offer the command

#### Scenario: Route context

- **WHEN** a command declares `when.route_prefix: "/files/folder"` and the focused Files window is at `/files/folder/<id>`
- **THEN** the command is offered; at `/files` it is not

#### Scenario: Destructive confirmation

- **WHEN** the member runs "Delete permanently" and the confirmation names the file and the action
- **THEN** nothing happens until the member confirms, and cancelling closes only the confirmation

### Requirement: Commands execute through their own module and client surface

Navigation commands SHALL open the module through the existing `ClientSurface` route and object
resolution path, never by calling another module. Dispatch commands SHALL run in the contributing
module only; when its window is not open, the shell SHALL open the module at the command's
context route, wait for the handler, or report a problem after a bounded wait.

#### Scenario: Navigate respects the client surface

- **WHEN** a navigate command names `/photos/albums`
- **THEN** the shell opens a Photos window at that module-qualified route, and an object command opens through the object's resolved deep link

#### Scenario: Dispatch to a closed module

- **WHEN** a dispatch command runs while its module has no window
- **THEN** the shell opens the module, waits for the handler to register, then runs it

#### Scenario: Dispatch times out

- **WHEN** the module never registers the handler within the bounded wait
- **THEN** the palette shows a problem toast naming the command and the module, and no state changes

#### Scenario: The command does not act for a link session

- **WHEN** a link session's bundle registers a command and tries to dispatch outside the shared subtree
- **THEN** the module's API answers 404 or 403, and the palette shows the problem instead of retrying

### Requirement: Mutating commands run once and are never auto-retried

The palette SHALL NOT auto-retry a mutating command. The module's own `ctx.api.fetch` request
SHALL carry an `Idempotency-Key`, so a network retry of the same activation is applied once. A
running command SHALL NOT start twice from repeated Enter or clicks.

#### Scenario: Repeated activation

- **WHEN** the member presses Enter three times quickly on a mutating command
- **THEN** one request is sent, the row shows its busy state, and later keys are ignored until it finishes

#### Scenario: Retried mutation with the same key

- **WHEN** a mutating command's request is retried after a network failure with the same `Idempotency-Key`
- **THEN** the module's API replays the stored response and the change happens once

#### Scenario: Authorization denied

- **WHEN** a command's module API answers 403 with problem type `urn:stube:problem:forbidden`
- **THEN** the palette shows the problem's title and detail, the command's state is unchanged, and no automatic retry occurs

### Requirement: Every command has an addressable id and an optional shortcut

A command's id SHALL be stable and addressable. A command MAY declare a default keybinding in
the shell's portable grammar (`Mod`, `Alt`, `Shift`, one non-modifier key); the palette SHALL
show the effective binding on the row and in the keyboard overview. A user binding SHALL
override the default, persist per household and account, and be resettable to the default.

#### Scenario: Shortcut hint

- **WHEN** "New folder" declares `Mod+Alt+N`
- **THEN** every row for it shows the chord, and `Mod+/` lists it under "Files"

#### Scenario: Remap persists

- **WHEN** the member rebinds "New folder" to `Mod+Alt+N` and reloads the shell in the same household
- **THEN** the row and the overview show `Mod+Alt+Shift+N`, and `Mod+Alt+N` runs nothing

#### Scenario: Reset restores the default

- **WHEN** the member chooses "Reset to default" for a command
- **THEN** its declared default applies again and the stored override is removed

#### Scenario: Unbound command

- **WHEN** the member unbinds a command
- **THEN** the command remains runnable from the palette and has no shortcut

### Requirement: Shortcut conflicts are detected, reported and remappable

The shell SHALL reserve its own chords and a documented set of browser and operating-system
chords. A contributed default SHALL be applied only when it is valid, is not reserved and is not
already used by an earlier command; otherwise the command keeps working without a shortcut and
Settings → Keyboard reports the conflict. Rebinding SHALL reject a reserved chord or one owned
by another command and SHALL name the owner. `Mod+K` SHALL NOT be rebindable.

#### Scenario: Reserved chord in a default

- **WHEN** a module declares `Mod+W` as a default
- **THEN** the command is listed without that shortcut and Settings names `Mod+W` as reserved

#### Scenario: Two defaults collide

- **WHEN** two modules declare `Mod+Shift+P`
- **THEN** the earlier command in manifest order keeps it, the other has none, and both are reported

#### Scenario: Rebinding onto an owned chord

- **WHEN** the member tries to bind "New folder" to a chord already used by "Open Settings"
- **THEN** the binding is rejected and the message names "Open Settings"

#### Scenario: Rebinding after unbinding

- **WHEN** the member unbinds "Open Settings" and then binds its old chord to "New folder"
- **THEN** the new binding is accepted

#### Scenario: The palette shortcut is fixed

- **WHEN** the member tries to rebind "Open the command palette"
- **THEN** the control is read-only and explains that `Mod+K` is the shell's fixed entry point

#### Scenario: Invalid user binding

- **WHEN** the member records `Mod+Shift+` or a chord the browser owns
- **THEN** nothing is saved and the reason is announced

#### Scenario: Binding storage is bounded

- **WHEN** a client saves more than 200 bindings, a key over 64 characters or a chord outside the grammar
- **THEN** `PUT /api/v1/ui/desktop` answers 400 with problem type `urn:stube:problem:validation` and a JSON pointer under `/preferences/keybindings`

#### Scenario: Denied binding save

- **WHEN** a link principal or an instance-admin token without a household saves desktop state
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` or `urn:stube:problem:household-required`, and no binding changes

### Requirement: A cheat sheet lists the effective keyboard model

`Mod+/` SHALL open a keyboard overview that lists the shell's shortcuts and every contributed
command with an effective binding, grouped by context, and SHALL reflect remaps and unbinds. It
SHALL be reachable from the palette and from Settings.

#### Scenario: Contributed commands appear

- **WHEN** Files and Photos contribute shortcuts and the member opens `Mod+/`
- **THEN** the overview lists them under their module names next to the shell shortcuts

#### Scenario: Conflicts are visible

- **WHEN** a default was ignored because of a conflict
- **THEN** the overview does not show a false binding, and Settings → Keyboard lists the conflict

### Requirement: Object results come from the search service

For a query of two or more characters the palette SHALL call `GET /api/v1/search` with
`rank=palette`, the enabled module types as `boost_type` in household order, and a bounded limit.
It SHALL render the returned items in the returned order and SHALL NOT scan, filter or re-rank
objects on the client.

#### Scenario: Client order is the server order

- **WHEN** the service returns files and photos interleaved
- **THEN** the palette groups them by type for presentation but preserves the service's relative order within each group

### Requirement: Search results are authorized for the caller and household

Object results SHALL contain only objects the caller may view, inside the caller's current
household. Scopes, link principals, disabled modules and resolvers SHALL narrow them exactly as
they narrow the REST response.

#### Scenario: Private object stays hidden

- **WHEN** Bob types a word that matches only Alice's private file
- **THEN** the Objects group has no row for it and no count, snippet or position reveals that a match was hidden, exactly as `GET /api/v1/search` answers for Bob

#### Scenario: Link principal

- **WHEN** a link token without `core:read` calls search
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`, and no object data is shown

#### Scenario: Agent scope narrows results

- **WHEN** an agent token with `core:read files:read` searches a term matching a file and a photo
- **THEN** only the file appears, exactly as the REST response

#### Scenario: Other household

- **WHEN** a member of another household sends the same query
- **THEN** no result from the first household appears

#### Scenario: Disabled module

- **WHEN** Photos is disabled for the household
- **THEN** Photos documents do not appear even if they are still indexed

#### Scenario: Revoked access after indexing

- **WHEN** Alice unshares a file after it was indexed and Bob searches for its text
- **THEN** the file no longer appears, without a reindex

### Requirement: Quick-search ranking is a total order over visible results

With `rank=palette` the service SHALL order visible results by match band first — exact trimmed
case-folded title, then title prefix, then every query token prefixing a title token — then by
the existing lexical or fused relevance, the caller's `boost_type` priority, `updated_at`
descending and object ID descending. Ties SHALL be deterministic. The default `rank=relevance`
SHALL be unchanged.

#### Scenario: Exact before prefix before fuzzy

- **WHEN** three visible documents titled "Invoice", "Invoice 2025" and "Q3 invoices" match "invoice"
- **THEN** they are returned in that order when their type priority and timestamps are equal

#### Scenario: Type boost within a band

- **WHEN** a file and a photo are both title-prefix matches for "beach" and the caller boosts `photos/photo` before `files/file`
- **THEN** the photo comes first

#### Scenario: Recency breaks a tie

- **WHEN** two documents share a match band, relevance and type priority
- **THEN** the one with the newer `updated_at` comes first

#### Scenario: Stable final tie-break

- **WHEN** two documents share every earlier key
- **THEN** the higher object ID comes first, and repeating the query returns the same order

#### Scenario: Hidden documents do not reorder visible ones

- **WHEN** Alice adds private documents matching the same query after Bob's two visible results
- **THEN** Bob's two results keep their order and both remain present

### Requirement: Quick-search parameters are valid and bounded

`boost_type` SHALL accept at most 32 `<module>/<type>` values; unknown or disabled types SHALL be
ignored. Browse queries without text SHALL keep newest-first order. An unknown `rank` SHALL be a
validation problem.

#### Scenario: Unknown boost type

- **WHEN** the palette boosts a type that no module declares or the household disabled
- **THEN** the request succeeds and the type is ignored

#### Scenario: Too many boost types

- **WHEN** a client sends 33 `boost_type` values
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Invalid rank

- **WHEN** a client sends `rank=popular`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Browse stays newest first

- **WHEN** a client sends `rank=palette` with an empty query
- **THEN** visible documents are ordered by `updated_at` descending, then object ID descending

### Requirement: Queries are debounced, cancellable and ordered

The palette SHALL send one search request 200 ms after the last keystroke, SHALL abort the
previous request when the query changes, and SHALL ignore any response that is not for the
current query. A query shorter than two characters SHALL send no request and show local groups.

#### Scenario: Fast typing

- **WHEN** the member types "holiday" in under 200 ms
- **THEN** exactly one request is sent, for "holiday"

#### Scenario: Superseded request

- **WHEN** a request for "hol" is still running and the member types "holiday"
- **THEN** the first request is aborted and its response is never rendered

#### Scenario: Out-of-order response

- **WHEN** a slow response for an older query arrives after a newer one
- **THEN** it is ignored and the newer results stay

#### Scenario: Query cleared

- **WHEN** the member deletes the query back to empty
- **THEN** the in-flight request is aborted and the palette shows recents, commands and settings

#### Scenario: One character

- **WHEN** the member types "i"
- **THEN** no search request is sent

### Requirement: The palette reports empty, loading, error and offline states

The palette SHALL render a loading state for an outstanding search, a distinct empty state when
nothing matches, a problem view for a failed search, and an offline state when the browser has
no network. Local commands and settings SHALL keep working in every state. A failed refresh for
the same query MAY keep the previous results only when they are visibly marked stale; a failure
for a changed query SHALL clear the Objects group. Retry SHALL be explicit and SHALL honour
`Retry-After`.

#### Scenario: Empty result

- **WHEN** no command, setting or object matches "zzzz"
- **THEN** the palette says so, offers "Clear search", and keeps the group headers out of the accessibility tree

#### Scenario: Rate limited

- **WHEN** search answers 429 with problem type `urn:stube:problem:rate-limited` and `Retry-After: 30`
- **THEN** the Objects group shows the problem's title, the retry action waits 30 seconds, and commands still run

#### Scenario: Forbidden

- **WHEN** search answers 403 with problem type `urn:stube:problem:forbidden`
- **THEN** the Objects group shows the problem's title and detail, and the palette does not retry in a loop

#### Scenario: Signed out

- **WHEN** search answers 401 with problem type `urn:stube:problem:unauthenticated`
- **THEN** the shell runs its re-authentication flow once and retries the same query, and a second 401 shows the problem

#### Scenario: Offline

- **WHEN** the member opens the palette with no network
- **THEN** recents, commands and settings are usable immediately, the Objects group says search needs a connection, and a retry runs when the browser comes online

#### Scenario: Stale results on a failed refresh

- **WHEN** a refresh of the same query fails after a successful result
- **THEN** the previous rows stay visible with a "Results may be out of date" notice and a retry action

#### Scenario: Changed query fails

- **WHEN** the request for a new query fails
- **THEN** no rows from the previous query remain

#### Scenario: Server error

- **WHEN** search answers 500 with problem type `urn:stube:problem:internal`
- **THEN** the problem's title is shown, local groups keep working, and Retry sends the current query again

### Requirement: The palette is an ARIA combobox over a grouped listbox

The palette SHALL be a modal dialog whose input is a `combobox` with `aria-expanded`,
`aria-controls`, `aria-autocomplete="list"` and `aria-activedescendant` naming the active option.
Each group SHALL be a labelled `listbox` inside the controlled region, options SHALL be `option`
elements with `aria-selected`, and group headers SHALL not be options. Focus SHALL stay in the
input while the active option moves.

#### Scenario: Active descendant

- **WHEN** the member presses ArrowDown twice
- **THEN** `aria-activedescendant` points at the second option, the input keeps focus, and the option shows the focus treatment

#### Scenario: Group semantics

- **WHEN** a screen reader reads the Objects group
- **THEN** it announces the group name, then each option's label and its object type, and never reads a header as an option

### Requirement: The palette announces status and never traps the keyboard

A polite live region SHALL announce the result count once per completed search, the empty state
and the error, never on every keystroke. `Escape` SHALL always close the palette, and Tab SHALL
not create a keyboard trap.

#### Scenario: Count announcement

- **WHEN** a search returns 12 commands matching locally and 3 objects
- **THEN** the live region announces "3 results" once after the search settles, not on each keystroke

#### Scenario: Error announcement

- **WHEN** the search fails
- **THEN** the live region announces the problem's title and the Objects group renders the same title

#### Scenario: No keyboard trap

- **WHEN** focus is on the last control in the palette and the member presses Tab, then Escape
- **THEN** focus stays inside the open dialog for Tab, and Escape closes it and returns focus to the opener

### Requirement: The palette stays usable with text scaling and motion preferences

The dialog SHALL reflow at 200 % text without clipping or overlapping controls, and SHALL use the
shell's reduced-motion and contrast behaviour.

#### Scenario: 200 % text

- **WHEN** the browser text size or zoom is 200 % at a 1280×800 viewport
- **THEN** rows wrap, no text or control is clipped, the dialog scrolls, and every option remains reachable by keyboard

#### Scenario: Reduced motion

- **WHEN** the member prefers reduced motion
- **THEN** opening and closing the palette fades within the fast duration and no row or overlay moves

#### Scenario: Axe

- **WHEN** the palette is open with each of its states (recent, loading, populated, empty, error)
- **THEN** axe-core reports zero violations of WCAG 2.2 A and AA rules

### Requirement: The narrow shell reaches the same palette without a keyboard

The shell SHALL expose a palette trigger in the dock on the desktop and in the compact bottom
bar, with an accessible name and a touch target of at least 44×44 CSS px. On a narrow viewport
the same component SHALL render full screen with touch-sized rows; there SHALL NOT be a second
palette implementation or a separate route.

#### Scenario: Phone without a keyboard

- **WHEN** the shell runs at 390×844 and the member taps the bottom bar's search button
- **THEN** the same palette opens full screen, focused on its input, with 44 px rows

#### Scenario: Touch chooses a result

- **WHEN** the member taps a command row
- **THEN** the command runs and the palette closes, exactly as Enter does

#### Scenario: Compact and desktop share state

- **WHEN** the member opens the palette in compact mode, rotates to a desktop-width viewport, and opens it again
- **THEN** the same command index, recents and search behaviour are used

#### Scenario: Text scale on a phone

- **WHEN** the viewport is 390 px wide with 200 % text
- **THEN** the full-screen palette scrolls, the input and every row remain reachable, and nothing overlaps

### Requirement: Recent items are local, minimal and re-authorized

Recent commands and objects SHALL be stored only in the browser, per household and account, as
command ids and object ids capped at 50 entries each. The palette SHALL resolve recent object
ids through `POST /api/v1/objects/resolve` when it opens and SHALL drop any id the resolver
omits. Recents SHALL NOT be exported, SHALL be cleared on sign-out, and SHALL NOT contain object
titles, snippets or other content.

#### Scenario: Only ids are stored

- **WHEN** the member opens a file from the palette
- **THEN** local storage gains its global id and the command's id, and no title, path or snippet

#### Scenario: Access revoked

- **WHEN** a recent object can no longer be viewed and the palette resolves it
- **THEN** the row is omitted and the id is removed from recents

#### Scenario: Household switch

- **WHEN** the member switches households
- **THEN** the palette uses the other household's recent key and never shows ids from the first

#### Scenario: Sign out

- **WHEN** the member signs out
- **THEN** the current account's recent entries are removed from the browser

#### Scenario: Recents are not user data

- **WHEN** a household export runs
- **THEN** it contains no palette recent entry and no keybinding

### Requirement: The change reuses existing surfaces and adds no tool

The palette SHALL use the existing `ClientSurface` routes, `POST /api/v1/objects/resolve`,
`GET /api/v1/search`, the UI manifest and desktop state. It SHALL add no REST endpoint and no MCP
tool or resource. Commands SHALL travel only in the UI manifest, which remains REST-only. The
search ranking arguments SHALL be exposed identically over REST and `core_search`, and
`tools/list` SHALL contain no command tool.

#### Scenario: No new endpoint

- **WHEN** the change is implemented
- **THEN** `GET /api/v1/search`, the UI manifest and desktop state are the only server contracts the palette uses

#### Scenario: REST and MCP parity

- **WHEN** the same user sends `rank=palette&boost_type=photos/photo&boost_type=files/file` over REST and through `core_search` with equal scopes
- **THEN** both return identical items in identical order

#### Scenario: Denied over MCP

- **WHEN** Bob calls `core_search` with `rank=palette` for a term matching only Alice's private file
- **THEN** the tool result contains no item, exactly as the REST response for Bob

#### Scenario: Invalid argument over MCP

- **WHEN** `core_search` receives `rank: "popular"`
- **THEN** the tool returns an error result carrying problem type `urn:stube:problem:validation` and status 400

#### Scenario: No command tool

- **WHEN** an agent calls `tools/list`
- **THEN** no tool lists, runs or remaps commands, and the UI manifest is not exposed as a tool

#### Scenario: Older client and server

- **WHEN** a shell without palette support reads a manifest that carries `commands`, or a palette shell reads a server that does not
- **THEN** the unknown field is ignored and the palette shows the commands that are present or only its core commands

### Requirement: The palette opens instantly and stays bounded

The shell SHALL build the command and settings index once when the manifest loads, SHALL render
the palette from memory on open before any network request, and SHALL virtualise the result list
through the shared `ListView`. One search request SHALL return at most 100 items; the palette
SHALL request at most 40 and SHALL render at most 5 rows per object group before "See all
results". Opening, typing and closing SHALL not cause the desktop layout to shift.

#### Scenario: Open before network

- **WHEN** the member opens the palette while a search request would take two seconds
- **THEN** the input and the local groups are visible and interactive before the request settles

#### Scenario: Many commands

- **WHEN** the household has 50 modules and 500 contributed commands
- **THEN** typing keeps the active row visible without rendering every row, and the palette opens without a layout shift behind it

#### Scenario: Bounded results

- **WHEN** the search service has 10 000 matches
- **THEN** the palette sends `limit=40` and shows at most five rows per type plus a "See all results" action

### Requirement: The palette is verified in real browsers

The keyboard model, focus return, touch entry, accessibility tree and search states SHALL be
covered by component tests and by end-to-end tests in Chromium, Firefox and WebKit against a
throwaway server. `Mod+K` SHALL reach the page in each browser, no reserved chord SHALL be
claimed by a contributed default, and axe-core SHALL report no violations.

#### Scenario: Every browser opens the palette

- **WHEN** the end-to-end suite presses the platform's palette chord in Chromium, Firefox and WebKit
- **THEN** the palette opens with focus in its input in each

#### Scenario: Reserved defaults are inert

- **WHEN** the fixture module declares a default on a reserved browser chord
- **THEN** pressing that chord performs the browser's action and the command does not run

#### Scenario: Keyboard-only journey

- **WHEN** a keyboard-only member opens the palette, searches, moves through two groups, runs a command and presses `Escape` on a later opening
- **THEN** every step works without a pointer and focus returns to the originating control

# Spec Delta

## Purpose

Adds the status bar and quick settings that turn the existing windowed desktop into a complete desktop environment: a localized clock and date, a date reference calendar, honest connection and account indicators, storage pressure, and one place for the actions a person needs without opening an app. All of it is shell-local and reuses the existing session, desktop state, storage usage API and command palette.

## ADDED Requirements

### Requirement: Every shell layout has a status bar

The shell SHALL render a status bar above the desktop area on desktop and compact layouts, and above the dock when the dock is on the left or right. The status bar SHALL reduce the desktop area, and existing windows SHALL re-clamp into it without changing their stored geometry.

#### Scenario: Desktop layout

- **WHEN** a member opens the shell at 1440×900 with the dock at the bottom
- **THEN** the status bar is visible above the desktop, the dock is still at the bottom, and a maximised window fills the area between them without covering either

#### Scenario: Side dock

- **WHEN** the member chooses the left dock position
- **THEN** the status bar spans the full width above the dock and desktop, and the dock starts below the status bar

#### Scenario: Compact layout

- **WHEN** the viewport is 390×844
- **THEN** the status bar shows the clock, connection, notification, windows and account controls at touch size, and the bottom bar keeps Home, the app switcher and the account menu

#### Scenario: Window layout unchanged

- **WHEN** the status bar is introduced while a Files window is open
- **THEN** the window is re-clamped into the smaller desktop area and its stored unsnapped geometry is unchanged

### Requirement: The status bar keeps every essential control visible

The status bar SHALL contain, in order, the account/household indicator, the connection indicator, a storage warning when storage is nearly full, an open-windows indicator, the notification button and the clock/date. A layout too narrow for all labels SHALL keep every control reachable rather than hiding one.

#### Scenario: Narrow status bar

- **WHEN** the viewport is 320 px wide at 200 % text
- **THEN** no status-bar control is clipped or removed, labels may wrap or collapse to icons with accessible names, and the page scrolls horizontally only if the content cannot reflow

### Requirement: The clock shows the local time and date

The status bar SHALL show a localized time and date from the session's IANA time zone, using `Intl.DateTimeFormat` rather than a fixed format. The time SHALL update at the next whole minute and after the page becomes visible or the browser comes online; it SHALL NOT update every second. The visible time SHALL be a `<time>` element whose accessible name includes the full weekday, date, year, time and the action "Open calendar".

#### Scenario: Locale and time zone

- **WHEN** a member whose locale is `de-DE` and time zone is `Europe/Berlin` opens the shell at 14:05 UTC
- **THEN** the clock shows the localized 24-hour time for 16:05 and the date for that day in Berlin

#### Scenario: Minute boundary

- **WHEN** the clock shows 14:05 and one minute passes
- **THEN** it shows 14:06 without a page reload, and it does not re-render on every second

#### Scenario: Return from sleep

- **WHEN** the laptop sleeps for two hours and the page becomes visible again
- **THEN** the clock immediately shows the current time instead of the time from before sleep

#### Scenario: Screen reader

- **WHEN** a screen-reader user focuses the clock
- **THEN** it announces the full date, the time and "Open calendar", and it is not announced again when the minute changes

### Requirement: The clock opens a local calendar

Activating the clock SHALL open a calendar popover for the current month with a six-row month grid, today marked with `aria-current="date"`, and the selected day marked with `aria-selected`. The popover SHALL support Arrow keys by day, PageUp/PageDown by month, Home/End within the week, `T` for today, Enter to select and Escape to close, with focus returning to the clock. It SHALL make no network request and SHALL NOT show events, reminders or event dots.

#### Scenario: Month grid

- **WHEN** a member opens the calendar in February 2028
- **THEN** the grid shows all days of February 2028 with the correct weekday alignment, including 29 February, and adjacent-month days are dimmed but selectable

#### Scenario: Month boundary by keyboard

- **WHEN** focus is on 31 January and the member presses ArrowRight
- **THEN** focus moves to 1 February and the month heading changes once

#### Scenario: Locale week start

- **WHEN** the member's locale is `en-US`
- **THEN** the week starts on Sunday; for `de-DE` it starts on Monday

#### Scenario: Escape returns focus

- **WHEN** the member opens the calendar from the clock and presses Escape
- **THEN** the calendar closes without selecting anything and focus returns to the clock

#### Scenario: No calendar backend

- **WHEN** the member opens the calendar while offline
- **THEN** the month grid still works and no request is attempted

### Requirement: The status bar reports connection state

The shell SHALL show `Online`, `Offline` or `Reconnecting…` based on `navigator.onLine` and real shell request outcomes: it SHALL enter `offline` when the browser reports no network or two consecutive shell requests fail with a network error, and SHALL return to `online` after a successful response or the browser's `online` event. It SHALL NOT poll a health endpoint. The indicator SHALL expose the state in its accessible name and SHALL open quick settings when activated.

#### Scenario: Browser goes offline

- **WHEN** the browser fires `offline`
- **THEN** the status bar shows "Offline" within one frame and actions that need the server say they are unavailable

#### Scenario: Server unreachable while the network is up

- **WHEN** two consecutive shell requests fail with a network error while `navigator.onLine` is true
- **THEN** the indicator shows "Offline" and a successful retry returns it to "Online"

#### Scenario: Reconnect

- **WHEN** the browser fires `online` and the retry succeeds
- **THEN** the indicator shows "Reconnecting…" while the retry runs and "Online" afterwards

#### Scenario: Server error is still connected

- **WHEN** a shell request answers 503 with problem type `urn:stube:problem:internal`
- **THEN** the indicator does not claim the network is offline; the request's own error is shown where it belongs

### Requirement: The account indicator names only the current session

The status bar SHALL show the signed-in display name, the current household name and the role from the boot session. It SHALL NOT show an email address, another household's name, another member's name or any account identifier. Activating it SHALL open quick settings; the existing account menu remains the place for switching households.

#### Scenario: Member in two households

- **WHEN** an account belongs to households A and B and the session is bound to A
- **THEN** the status bar shows only A and the role in A, even after the account menu has listed both

#### Scenario: No email

- **WHEN** the account has a verified email address
- **THEN** the status bar and quick settings do not display it

#### Scenario: Long names

- **WHEN** the display name or household name is longer than the available width
- **THEN** the visible text truncates with an ellipsis and the accessible name keeps the full text

### Requirement: Quick settings expose the common actions

Activating the account indicator SHALL open quick settings with connection, storage, notification and account groups. Quick settings SHALL offer Settings, the command palette's keyboard overview, notification preferences, a Web Push device toggle when available, the window overview, Lock, household switching and Sign out. The popover SHALL close on Escape or an outside press and return focus to the account indicator.

#### Scenario: Open quick settings by keyboard

- **WHEN** focus is on the account indicator and the member presses Enter
- **THEN** quick settings opens, focus moves to its first control, and Escape closes it and returns focus to the account indicator

#### Scenario: No permission prompt

- **WHEN** quick settings opens with Web Push available
- **THEN** no notification permission prompt appears until the member activates "Notify me on this device"

### Requirement: Quick settings reuse the existing account and help actions

Sign out SHALL use the existing account action, including its window close guards. Every help entry in quick settings SHALL open the command palette's overview or the Settings app; the shell SHALL NOT keep a second shortcut list or a second household switcher.

#### Scenario: Sign out guarded

- **WHEN** a module window refuses to close and the member chooses Sign out
- **THEN** the shell keeps the session and the window, and shows the module's reason as the existing account menu does

#### Scenario: Keyboard overview entry

- **WHEN** the member chooses Keyboard shortcuts in quick settings
- **THEN** the command palette's `Mod+/` overview opens, and the shell does not show a second hard-coded shortcut list

#### Scenario: One household switcher

- **WHEN** the member chooses Switch household in quick settings
- **THEN** the existing account menu action runs, with the same household list and close guards

### Requirement: Quick settings show the caller's storage use

Quick settings SHALL read `GET /api/v1/storage/usage` when its Storage group first opens and on an explicit refresh, and SHALL show the caller's used bytes, reserved bytes and quota (or "No limit"). It SHALL show household totals only when the response carries them. It SHALL show a warning indicator in the status bar when used plus reserved is at least 90 % of a non-null quota.

#### Scenario: Meter with a quota

- **WHEN** the caller has used 12 GB, reserved 1 GB and a 50 GB quota
- **THEN** quick settings shows a meter and the numbers for 12 GB, 1 GB and 50 GB

#### Scenario: No limit

- **WHEN** `limit_bytes` is null
- **THEN** quick settings says "No limit" and the status bar shows no storage warning

#### Scenario: Nearly full

- **WHEN** used plus reserved reaches 90 % of the quota
- **THEN** the status bar shows a storage warning whose accessible name says "Storage almost full"

#### Scenario: Member sees no household totals

- **WHEN** the API returns `household: null` because the caller lacks manage permission
- **THEN** quick settings shows only the caller's figures and no household row

#### Scenario: Denied storage read

- **WHEN** `GET /api/v1/storage/usage` answers 403 with problem type `urn:stube:problem:forbidden`
- **THEN** the Storage group says storage information is not available for this account and shows no numbers

#### Scenario: Rate limited

- **WHEN** the storage read answers 429 with problem type `urn:stube:problem:rate-limited` and `Retry-After: 30`
- **THEN** quick settings shows the problem's title and disables Refresh for 30 seconds

#### Scenario: Provider absent

- **WHEN** the storage read answers 404 with problem type `urn:stube:problem:not-found`
- **THEN** the Storage group is hidden rather than showing an empty meter

### Requirement: The status bar stays usable offline

When the shell is offline, the clock and calendar SHALL keep working, the notification centre SHALL show the last in-memory list marked "Offline", and quick settings SHALL disable storage refresh, notification writes and account changes while saying why. The shell SHALL NOT queue a write for later and SHALL NOT claim that a failed write succeeded.

#### Scenario: Offline status bar

- **WHEN** the browser goes offline with a notification list already loaded
- **THEN** the clock still ticks, the calendar opens, the notification list remains visible with an offline label, and "Mark all read" is disabled

#### Scenario: Offline wallpaper change

- **WHEN** the member chooses another wallpaper while offline
- **THEN** the choice applies for the session, the shell says it will be saved when back online, and no request is reported as successful

#### Scenario: Reconnect refresh

- **WHEN** the browser comes back online
- **THEN** the notification list refreshes once and the storage group refreshes if it is open

### Requirement: The status bar is accessible and scales

The status bar SHALL be a labelled toolbar inside a `header`, with roving focus and an accessible name on every control. `F6`/`Shift+F6` SHALL include the status bar in the region cycle. The status bar, calendar and quick settings SHALL remain fully usable at 200 % text and at 390 px width, SHALL honour reduced motion with fades only, and SHALL have no axe-core WCAG 2.2 A/AA violations in every state.

#### Scenario: Region cycle

- **WHEN** focus is in the focused window and the member presses F6
- **THEN** focus moves to the status bar's first item, and Shift+F6 returns to the window

#### Scenario: Roving focus

- **WHEN** focus is on the clock and the member presses ArrowLeft
- **THEN** focus moves to the previous status-bar item and Tab does not stop at every item

#### Scenario: 200 % text

- **WHEN** the browser zoom is 200 % at 1280×800
- **THEN** the status bar and quick settings wrap without clipped text or controls, and every action remains reachable

#### Scenario: Axe

- **WHEN** axe-core scans the status bar, calendar and quick settings in online, offline and error states
- **THEN** it reports zero violations of WCAG 2.2 A and AA rules

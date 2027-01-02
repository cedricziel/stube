## ADDED Requirements

### Requirement: Home

While no window is visible on a wide screen, or none is in front on a phone, the shell SHALL show Home: a greeting by the device's clock, the date in the member's language, the household, and a tile for each app the person can open, in the launcher's order, starting at the greeting's edge. A long name SHALL wrap, or be cut with the full name available, also at 320 px. When the last visible window closes or is minimised, focus SHALL go to Home's heading.

#### Scenario: Fresh desktop

- **WHEN** a member with Files and Photos on signs in with no window to restore
- **THEN** Home shows the greeting, the household and a tile for each app, and no tile for an app that is off

#### Scenario: Beside an open window

- **WHEN** a member on a wide screen clicks the empty desktop beside an open window
- **THEN** Home does not appear

### Requirement: Names on Home with large text

The tiles SHALL widen with the text, with fewer to a row. At double text and 320 px at least two SHALL stand in a row, and only a name too long for its tile SHALL go on to a second line, between two syllables. Home SHALL NOT scroll sideways.

#### Scenario: Double text on a small phone

- **WHEN** a member opens Home in German at 320 px with the text at double size
- **THEN** "Kontakte", "Aufgaben" and "Verwaltung" are on one line each, and "Einstellungen" on at most two

### Requirement: Home shows what is new

Home SHALL be shown at once, and what is read later SHALL NOT move the tiles. Home SHALL show unseen album photos and at most four recently changed files only as far as the person may view them, hide a part that is empty, unreadable or whose app is off, and drop everything on a household or account change. A part that stands alone SHALL keep its width at the start. A file SHALL show the icon of its kind.

#### Scenario: A part cannot be read

- **WHEN** the albums or recent files read fails, or returns 403 `urn:stube:problem:forbidden`
- **THEN** that part is absent and the greeting and tiles stay

#### Scenario: An app turned on after the sign-in

- **WHEN** a member whose sign-in does not cover Photos yet comes to Home
- **THEN** the photos are absent and no dialog asks for access until the member opens Photos

#### Scenario: Household switch

- **WHEN** the member switches household while Home is reading
- **THEN** nothing of the old household stays or appears

### Requirement: Today on Home

Home SHALL list what today still holds: the appointments of the calendars the person shows, and the tasks due today or earlier that are theirs or that nobody is assigned to, their own first. At most five SHALL show, two places kept for tasks until these have answered, with the number left and the way to the app. A part that cannot be read, or an incomplete calendar answer, SHALL be left out without a message. Tasks of every list the person can see SHALL count, however many lists there are.

#### Scenario: More than fits

- **WHEN** five appointments are still to come today and three tasks are due
- **THEN** three appointments and two tasks show, with the way to two more in Calendar and one more in Tasks

#### Scenario: Tasks answer late

- **WHEN** the appointments show and the tasks answer after them, with some due or with none
- **THEN** at most three appointments show meanwhile and stay where they are, the tasks get the places left, and with none due the three stay until the next read

#### Scenario: A task of nobody

- **WHEN** a due task's assignee has left the household
- **THEN** it shows after the member's own tasks and says that nobody is assigned

#### Scenario: Tasks cannot be read

- **WHEN** the tasks read fails, or returns 403 `urn:stube:problem:forbidden`
- **THEN** the appointments show alone and no message appears

#### Scenario: Nothing today

- **WHEN** nothing is left today and no task is due
- **THEN** neither the list nor the line beside the date shows

### Requirement: The line about today

Beside the date Home SHALL say how many appointments and tasks today holds, more than nine of a kind as "9+", and following it SHALL lead to the list, also for keyboard and screen reader. Its room SHALL be kept, so that nothing moves when it fills in; only a narrow page MAY keep an empty line for it.

#### Scenario: The line fills in

- **WHEN** the line arrives after the greeting at 320 px or 1280 px
- **THEN** the tiles stay where they are

### Requirement: Parts of Home do not move

A part that arrives while another is showing SHALL go after it. Today SHALL come first, then the photos, then the recent files, each waiting at most one second for those before it. A click on the pictures of the photos part SHALL open the album, without a further stop for keyboard or screen reader.

#### Scenario: Photos arrive late

- **WHEN** the recent files are showing and the new photos arrive after them
- **THEN** the photos go after the files and the file rows stay where they are

### Requirement: Home on a phone

Below 720 px the first control of the bottom bar SHALL be Home, named under its icon and marked as current while no window is in front. It SHALL set aside the window in front without closing it, and back past the first app SHALL show Home.

#### Scenario: From an app to Home and back

- **WHEN** a member with Files in front chooses Home and then Files under Apps
- **THEN** Home shows, then Files as it was left

#### Scenario: Six controls on a common phone

- **WHEN** the bar is shown at 360 px in German while a task runs
- **THEN** its controls are on one row

# Spec Delta

## ADDED Requirements

### Requirement: Home

Hub SHALL start on a Home tab, first in the bar, with a greeting, the date, the household and its switcher, and a tile for each enabled app and Search. It SHALL show unseen album photos and recently changed files only as far as the person may view them, hide a part that is empty or unreadable, drop everything on a household or account change, and still open links, shares and notices at their target.

#### Scenario: Opening Hub

- **WHEN** a member opens Hub
- **THEN** Home shows the greeting, the household and a tile for each enabled app and Search, and no tile for an app that is off

#### Scenario: A part cannot be read

- **WHEN** the albums or recent files read fails, or returns 403 `urn:stube:problem:forbidden`
- **THEN** that part is absent and the greeting and tiles stay

#### Scenario: Household switch

- **WHEN** the member switches household while Home is reading
- **THEN** nothing of the old household stays or appears

#### Scenario: Access withdrawn

- **WHEN** an album or file is no longer shared with the member and Home is read again
- **THEN** it is not shown

### Requirement: Today on Home

Below the tiles Home SHALL list what today still holds: the appointments of the calendars the person shows, and the tasks due today or earlier that are theirs or that nobody is assigned to, their own first. At most five SHALL show, two places kept for tasks, with the number left and the way to the app. A half that cannot be read, or an incomplete calendar answer, SHALL be left out without a message. Each read SHALL use the time zone the device is in then.

#### Scenario: More than fits

- **WHEN** five appointments are still to come today and three tasks are due
- **THEN** three appointments and two tasks show, with the way to two more in Calendar and one more in Tasks

#### Scenario: An older server

- **WHEN** the server does not know the route for due tasks, or the tasks read returns 403 `urn:stube:problem:forbidden`
- **THEN** the appointments show alone and no message appears

#### Scenario: The member travels

- **WHEN** the device changes its time zone and Home is read again
- **THEN** the appointments are those of the day in the new zone, at its times

#### Scenario: The zone is unknown

- **WHEN** the device does not say its time zone
- **THEN** the due tasks show and the appointments are left out

### Requirement: The line about today in Hub

Under the date Home SHALL say how many appointments and tasks today holds, more than nine of a kind as "9+", and following it SHALL lead to the list, also for a screen reader. Its room SHALL be kept, so that nothing moves when Today fills in.

#### Scenario: The line fills in

- **WHEN** Today arrives after the greeting
- **THEN** the tiles stay where they are

#### Scenario: Nothing today

- **WHEN** nothing is left today and no task is due
- **THEN** neither the list nor the line shows

### Requirement: Parts of Hub's Home do not move

A part of Home that arrives while another is showing SHALL go after it. Today SHALL come first, then the photos, then the recent files, each waiting at most one second for those before it. Home SHALL be read again on return to it, on return to the app and on a pull.

#### Scenario: Today arrives late

- **WHEN** the recent files are showing and Today arrives after them
- **THEN** Today goes after the files and the file rows stay where they are

# Spec Delta

## ADDED Requirements

### Requirement: Home

While no window is in front, the shell SHALL show Home: a greeting, the date, the household, and a tile for each app the person can open. It SHALL show unseen album photos and at most four recently changed files only as far as the person may view them, hide a part that is empty, unreadable or whose app is off, and drop everything on a household or account change.

#### Scenario: Fresh desktop

- **WHEN** a member with Files and Photos on signs in with no window to restore
- **THEN** Home shows the greeting, the household and a tile for each app, and no tile for an app that is off

#### Scenario: A part cannot be read

- **WHEN** the albums or recent files read fails, or returns 403 `urn:stube:problem:forbidden`
- **THEN** that part is absent and the greeting and tiles stay

#### Scenario: Household switch

- **WHEN** the member switches household while Home is reading
- **THEN** nothing of the old household stays or appears

### Requirement: Home on a phone

Below 720 px the first control of the bottom bar SHALL be Home, named under its icon and marked as current while no window is in front. It SHALL set aside the window in front without closing it, and back past the first app SHALL show Home.

#### Scenario: From an app to Home and back

- **WHEN** a member with Files in front chooses Home and then Files under Apps
- **THEN** Home shows, then Files as it was left

#### Scenario: Six controls on a common phone

- **WHEN** the bar is shown at 360 px in German while a task runs
- **THEN** its controls are on one row

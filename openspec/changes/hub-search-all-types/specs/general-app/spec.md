## ADDED Requirements

### Requirement: Search results of every hosted type

Hub household search SHALL show and open photo albums, people in photos, and music tracks, albums and artists, and SHALL NOT report no matches while the server returned results.

Hub SHALL offer the search on Home, and beside the notifications in the top bar of every app
and of Settings, while the household has something to search. On a phone the Photos tab is the
exception: it has one bar, whose magnifier searches photos.

#### Scenario: Search from an app
- **WHEN** a member taps the magnifier in the top bar of Calendar
- **THEN** the household search opens, and Back returns to Calendar

#### Scenario: The Photos tab of a phone
- **WHEN** a member opens Photos in Hub on a phone
- **THEN** one bar holds Albums, the photo search and the notifications, and the household search stays on Home

#### Scenario: Selecting on the Photos tab of a phone
- **WHEN** a member selects photos on the Photos tab
- **THEN** the selection bar takes the place of the row, below the status bar and with no gap under it

#### Scenario: A month that does not fit the row
- **WHEN** the open month's full name does not fit the row
- **THEN** it shows a short form, without the year if need be, and a screen reader hears the full name

#### Scenario: Smallest phone and large text
- **WHEN** the window is 320 pixels wide and the text has twice its size
- **THEN** the title, the magnifier and the bell are whole, and each button is at least 48 by 48

#### Scenario: Open an album
- **WHEN** a member opens a photo or music album from the results
- **THEN** Hub shows it in Photos or Music, which reads it again as that member

#### Scenario: Open a person
- **WHEN** a member opens somebody with a name from the results
- **THEN** Hub shows the photos of that person the member may see, and Back leads to the photos

#### Scenario: Denied open
- **WHEN** the member's access ended before the result is opened
- **THEN** the viewer shows the denial and none of the content

#### Scenario: Result Hub cannot open
- **WHEN** the search returns a playlist or a type whose module Hub does not host
- **THEN** Hub says that some results cannot be opened and shows no "No matches"

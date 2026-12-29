## ADDED Requirements

### Requirement: Sidebar in a wide window

A window wider than 720 px SHALL show a sidebar with Timeline, Favourites and Archive, the albums, and a "New album" button on the "Albums" heading line. The current place SHALL be marked. A session without albums SHALL show no album entry, and a shared link SHALL show no sidebar.

#### Scenario: Opening an album

- **WHEN** a member on the timeline chooses an album in the sidebar
- **THEN** the album opens at its URL and its row is marked current

#### Scenario: No albums for a guest

- **WHEN** a guest opens Photos
- **THEN** the sidebar has the three views and no album, and no album is requested

### Requirement: Albums in the sidebar

The sidebar SHALL show "All albums", at most 12 of the person's albums with cover, name and item count, and at most 12 albums shared with them with what is new, those with something new first and each group in the server's order. An open album without a row SHALL mark "All albums".

#### Scenario: Many albums

- **WHEN** a member has 15 albums and 15 are shared with them, the last of which has something new
- **THEN** the sidebar lists 12 of each and that album is the first shared one

### Requirement: Phone backup line

The sidebar SHALL end with one line that leads to Phone backups. It SHALL say that phones are up to date only when every report completed a scan in the last 24 hours with nothing failed or waiting; otherwise it SHALL say how many need a look, or only "Phone backups".

#### Scenario: One phone behind

- **WHEN** one of three phones has a failed item
- **THEN** the line says "1 of 3 phones needs a look"

### Requirement: Narrow window

At 720 px or less there SHALL be no sidebar. The Timeline and Albums tabs SHALL stay, one line SHALL hold the title, which names the view (Timeline, Favourites or Archive) and not the app again, Select and Upload. All, Photos, Videos, Favourites and Archive SHALL each be whole: on one line at 390 px, and on a further line where they do not fit. Phone backups SHALL be on the Albums tab, after the albums, or before them when a phone needs a look.

#### Scenario: Phone width

- **WHEN** the timeline is open at 390 px
- **THEN** the first photo starts at most 160 px below the top of the app's content, the grid starts at the title's left edge, the photos end as far from the right edge as they start from the left and the page does not scroll sideways

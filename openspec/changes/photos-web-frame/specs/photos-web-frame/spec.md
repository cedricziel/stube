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

The sidebar SHALL show "All albums", at most 12 of the person's albums with cover, name and item count, and at most 12 albums shared with them with what is new, those with something new first and each group in the server's order. A long name SHALL take two lines, and SHALL be whole in the row's tooltip. An open album without a row SHALL mark "All albums".

#### Scenario: Many albums

- **WHEN** a member has 15 albums and 15 are shared with them, the last of which has something new
- **THEN** the sidebar lists 12 of each and that album is the first shared one

### Requirement: Phone backup line

The sidebar SHALL end with one line that leads to Phone backups. It SHALL say that phones are up to date only when every report completed a scan in the last 24 hours with nothing failed or waiting; otherwise it SHALL say how many need a look, or only "Phone backups".

#### Scenario: One phone behind

- **WHEN** one of three phones has a failed item
- **THEN** the line says "1 of 3 phones needs a look"

### Requirement: Narrow window

At 720 px or less there SHALL be no sidebar. With the usual text size, at most two lines of buttons SHALL stand above the first photo from 320 px: the sections on the first (see "Tabs on a phone"), and Filter, the filter that is on, Select and Upload on the second. Phone backups SHALL be on the Albums tab, after the albums, or before them when a phone needs a look.

#### Scenario: Phone width

- **WHEN** the timeline is open at 390 px
- **THEN** the first photo starts at most 160 px below the top of the app's content, the grid starts at the title's left edge, the photos end as far from the right edge as they start from the left and the page does not scroll sideways

#### Scenario: A common phone

- **WHEN** the timeline is open at 360 px
- **THEN** Upload shows as its icon and keeps its word as its name, Filter, Select and Upload are on one line under the sections, and the first photo starts within 160 px

#### Scenario: Double text size

- **WHEN** the timeline is open at 320 px with double text size
- **THEN** the buttons take further lines, and every one stays on the page

### Requirement: Bar of a tablet

Where the sidebar leaves little room beside it (a window of 721 to 900 px), the title, the filters, the month slider and the buttons SHALL take at most two lines, in German too, and the slider SHALL stay long enough to drag.

#### Scenario: A tablet held upright

- **WHEN** a member opens the timeline in German in a window 734 px wide
- **THEN** the bar takes two lines

### Requirement: Filters on a phone

In a narrow window, All, Photos, Videos, Favourites and Archive SHALL be behind one "Filter" button, as a menu that ticks the one in use, "All" included, and says to a screen reader which one it is. While a filter other than All is on, a button beside Filter SHALL name it and remove it with one press, and the focus SHALL then go to Filter. Opening the menu SHALL NOT move the photos. A wide window keeps the All, Photos and Videos pills.

#### Scenario: Showing only videos

- **WHEN** the member chooses Videos from Filter at 320 px
- **THEN** the grid shows the videos, "Videos" stands beside Filter, and the photos start where they did

#### Scenario: Hearing which filter is on

- **WHEN** a screen reader user opens Filter while nothing is filtered
- **THEN** the five choices are radio items of the menu, and "All" is the checked one

#### Scenario: Back to everything

- **WHEN** the member presses "Videos" beside Filter
- **THEN** the whole timeline is shown and no filter stands there

### Requirement: Tabs on a phone

On a phone Photos SHALL have no bar of its own below the content. The sections SHALL be the shared section bar and keep their names on every screen that has them; below 370 px they MAY stand closer together. The filter that is on names the view, and a heading for screen readers says it. An opened album SHALL have no tabs.

#### Scenario: Favourites

- **WHEN** the member shows Favourites at 390 px
- **THEN** the first tab still reads Timeline and is current, "Favourites" stands beside Filter, and the heading says Favourites

#### Scenario: Narrowest phone

- **WHEN** the timeline or the list of albums is shown at 320 px
- **THEN** every section and button is whole

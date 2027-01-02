## ADDED Requirements

### Requirement: Rows by day

The web timeline SHALL group a month's items by the day they were taken, under a heading that stays in view while the day scrolls. A window wider than 720 px SHALL lay them in rows of at most 176 px, each in its own proportions, without stretching the last row of a day. A narrower window SHALL lay squares, three across below 560 px. A proportion beyond three to one, or below one to two, SHALL be cropped to that.

#### Scenario: A panorama

- **WHEN** a day holds a photo nine times as wide as tall
- **THEN** it is drawn three times as wide as tall and the row keeps its height

#### Scenario: Arrow keys

- **WHEN** a member presses the down arrow on a photo
- **THEN** the photo nearest below it, in the next row, becomes the active one

#### Scenario: Large text

- **WHEN** a member whose text is twice the usual size scrolls through a day
- **THEN** the headings of the month and the day have the room their text needs, and no photo covers them
- **AND** a month whose full name does not fit keeps one line and its year with a short name, while a screen reader says the full one

#### Scenario: A day whose title is wider than the window

- **WHEN** the text is so large that the title of a day does not fit on its line
- **THEN** it shows the short name of the month, and its weekday and number stay whole

### Requirement: The place is kept

The timeline SHALL give a month whose items are not yet read a height estimated from its count. When the real height is known, what the member sees SHALL stay where it is.

#### Scenario: Jumping to a month not yet read

- **WHEN** a member jumps to a month and it and its neighbours are read afterwards
- **THEN** the month still starts at the top of the timeline

### Requirement: Marks on an item

A video SHALL show a play mark and, when known, its length; a favourite SHALL show a heart. A chosen item SHALL show a frame and a check, so the choice does not rest on colour alone. A screen reader SHALL hear the length and "favourite" in the item's name.

#### Scenario: A favourite video

- **WHEN** a favourite video of 65 seconds is shown
- **THEN** it carries a heart and the length 1:05

### Requirement: A part that cannot be loaded is said

The web module SHALL say in words when a part it fetches on demand cannot be loaded, and SHALL offer to reload the page unless files wait to be uploaded. It SHALL fetch the part again the next time it is asked for, and SHALL show that it is loading meanwhile.

#### Scenario: A part fails and is asked for again

- **WHEN** a part cannot be loaded and the member asks for it again
- **THEN** the first try is said with a way on, and the second try shows the part

#### Scenario: Files wait

- **WHEN** a part cannot be loaded while dropped files wait to be uploaded
- **THEN** no reload button is offered and the member is told the files are not uploaded yet

### Requirement: Asking for the menu of an item

In the timeline and in an album, a right click or a long press on an item, or the menu key or Shift+F10 on the active item, SHALL open its menu. In a selection the menu follows `item-menus`. Closing it SHALL give focus back to the grid.

#### Scenario: The menu key

- **WHEN** a member presses Shift+F10 on the active item and then Escape
- **THEN** the menu opens and closes, and the grid has focus

### Requirement: What the menu offers

The menu SHALL offer only the actions that exist there and that the person may do: Open, Select, Set as album cover, Add to album, Favourite or Unfavourite, Archive or Unarchive, Share link for a still and Show in Files for what is the person's own, and Remove from album after a separator in the danger colour. Each action SHALL stay reachable without the menu. F SHALL favourite or unfavourite the active item. Key hints SHALL NOT show where nothing can hover.

#### Scenario: An album of one's own

- **WHEN** the owner asks for the menu of a photo of theirs in an album
- **THEN** it offers Open, Select, Set as album cover, Add to album, Favourite, Share link, Show in Files and Remove from album

#### Scenario: A link from the menu

- **WHEN** a member chooses Share link in the menu of a photo
- **THEN** the dialog of the viewer opens over the grid, and the grid has focus once it closes

#### Scenario: A photo the member may not share

- **WHEN** a member chooses Share link for a photo that was only shared with them to look at
- **THEN** the dialog says that they can't share it by link and offers no link to make

#### Scenario: The file of a photo

- **WHEN** a member chooses Show in Files in the menu of a photo
- **THEN** the file is looked up then, and Files opens with it

#### Scenario: A file that cannot be opened

- **WHEN** the file of the photo cannot be read or is not the member's to open
- **THEN** a notice says so, and the member stays where they were

#### Scenario: An album shared to look at

- **WHEN** a person who may only view asks for the menu of a photo
- **THEN** it offers neither Set as album cover nor Remove from album

### Requirement: A slim month strip

On a phone the photos SHALL use the whole width, with the same margin on both sides, and the month strip SHALL lie over the right edge without a column of its own. It SHALL show while the photos scroll or it is touched or focused, and SHALL go about 1.5 s after, without fading where motion is reduced. Scrolling SHALL NOT show it where all photos fit on about one screen. Wide windows are unchanged.

#### Scenario: At rest

- **WHEN** the timeline is shown at 390 px and nothing moves
- **THEN** the photos end as far from the right edge as they start from the left

#### Scenario: While scrolling

- **WHEN** the member scrolls a long timeline
- **THEN** the strip shows, and goes again about 1.5 s after the scrolling ends

### Requirement: The month strip stays usable

On a phone only the thumb of the strip SHALL take touches, with a touch area at least 24 px wide; a swipe or tap beside it SHALL reach the photos, and out of sight the strip SHALL take none. The month and year SHALL stand beside its thumb while it shows. Its slider SHALL stay reachable by keyboard and screen reader, and focus SHALL show it.

#### Scenario: A tap at the right edge

- **WHEN** the member taps at the right edge away from the thumb, with the strip in sight or out of it
- **THEN** the tap reaches the photo

#### Scenario: Dragging the thumb

- **WHEN** the member drags the thumb
- **THEN** the timeline moves to another month

#### Scenario: By keyboard

- **WHEN** the slider takes focus
- **THEN** the strip stays in sight while it has it

### Requirement: The placeholder stays in its tile

A tile's blurred placeholder SHALL show while its thumbnail loads and SHALL NOT draw outside the tile's picture.

#### Scenario: Loading photos

- **WHEN** a tile with a placeholder has not drawn its thumbnail yet
- **THEN** the placeholder fills the picture and the gap beside it is the surface colour

#### Scenario: A thumbnail with holes

- **WHEN** a half-transparent thumbnail has loaded
- **THEN** its blurred placeholder no longer shows through it

### Requirement: One bar while selecting

While a selection is being made in the timeline, one selection bar SHALL take the toolbar's place without moving the grid: a control to leave, the count, the actions on the selection and the month's selection. It SHALL keep one line, with what does not fit in "More". On a wide window the month jump SHALL stay. Escape and the leave control SHALL end the selection and give focus to Select.

#### Scenario: A phone

- **WHEN** two photos are selected at 390 px
- **THEN** the bar is one line, the rest is in "More" and the grid has not moved

### Requirement: The order of the selection actions

The actions SHALL come as Add to album, Download, Favourite, Archive and the month's selection, and "Add to album" SHALL move to "More" only after the others. The count SHALL read with "selected" at every width. In a narrow bar Download and "More" SHALL be icons with those names.

#### Scenario: A phone with Download

- **WHEN** photos are selected at 390 px
- **THEN** "Add to album" and Download are both in the bar

### Requirement: Download in the selection bar

Where Download is offered, it SHALL stay in the selection bar rather than move to "More", and what it says SHALL appear below the bar without moving the grid or the bar's buttons. Its message SHALL be closable, which gives focus back to Download.

#### Scenario: A download is started

- **WHEN** Download is chosen for selected photos on a phone
- **THEN** its message appears below the bar and the grid has not moved

### Requirement: The totals of an album

The first page of `GET /albums/{id}/assets`, asked for without a cursor, SHALL carry the optional `totals`: the photos, the videos and the first and last `taken_local` of all that the list shows this caller over all its pages. `photos_list_album_assets` SHALL answer the same. Later pages SHALL omit it. The list takes no filters.

#### Scenario: Every page walked

- **WHEN** the owner, a viewer and a contributor each walk all pages of an album with hidden, trashed, archived, identical and Live Photo items
- **THEN** each one's `totals` equal what their walk found

#### Scenario: A library past the limit

- **WHEN** the list is refused because the caller's library exceeds `max_library_set`
- **THEN** no total is answered, and `GET /albums/{id}`, which reads no library for totals, answers as before

### Requirement: A preview that is still being made

A tile whose thumbnail is still being made SHALL show a calm placeholder instead of "Preview unavailable", and SHALL ask again after growing waits, a bounded number of times, while it is on screen. "Preview unavailable" SHALL stay for an item that has no thumbnail to be had.

#### Scenario: A fresh upload

- **WHEN** an uploaded video's thumbnail answers 404 with `state` `pending`
- **THEN** its tile waits without an error and shows the picture once it is made

#### Scenario: The answer is not kept, and tells only those who may see the item

- **WHEN** a thumbnail is asked for while the item is pending
- **THEN** the 404 carries `state` `pending` and `Cache-Control: no-store`
- **AND** a person who may not see the item gets the plain not-found problem, without `state`

### Requirement: The top of an album

The web album page SHALL open with a cover across the page, with the album's title and, from the first page on, one line with the dates, written out, and the numbers of photos and videos. Its space SHALL be kept while unknown, and unknown SHALL NOT be said as zero. The cover is 256 px high; up to 480 px wide 200 px, with the people beside Select. Its text SHALL keep a contrast of 4.5:1. An album without a cover that can be shown SHALL have a low, calm one. Select SHALL end the line under it.

#### Scenario: A shared album

- **WHEN** its owner opens an album of 2 photos and 1 video that other people can view
- **THEN** the cover shows the title, the dates, "2 photos, 1 video" and their initials

#### Scenario: No cover

- **WHEN** a person opens an album without photos
- **THEN** the title stands on a surface lower than a cover, not on an empty picture

#### Scenario: Dates written out

- **WHEN** a person who reads German opens an album of 12 to 19 July 2026
- **THEN** the cover says "12.–19. Juli 2026"

#### Scenario: More to come

- **WHEN** the album has further pages that are not loaded
- **THEN** the dates and counts are those of the whole album

### Requirement: Who an album is shared with

The cover SHALL name the other people who can view the album, with up to four initials and a count of the rest, only to a person the server tells who they are.

#### Scenario: A person who is not told the audience

- **WHEN** someone who may only view the album opens it
- **THEN** no one else is named on the cover

### Requirement: The grid of an album

The photos of a web album page SHALL be laid out and marked as the timeline's are: rows with a 2 px gap, each photo in its own proportions where the grid is wide and squares where it is narrow. The arrow keys SHALL follow the rows. Where the album is ordered by date and has more than one day, a person SHALL be able to choose between all photos together, as it starts, and days under headings worded as the timeline's. The choice SHALL be kept per person and device.

#### Scenario: Two days in one row

- **WHEN** a wide album holds a landscape and a portrait photo of different days
- **THEN** they share a row, the landscape one wider

#### Scenario: Day by day

- **WHEN** a person chooses "Days" in an album of 12 and 13 July and opens another one later
- **THEN** each day has its heading and its own rows, in the other album too

#### Scenario: Several years

- **WHEN** an album shown by days has photos of 2026 and 2027
- **THEN** each heading says its year

## ADDED Requirements

### Requirement: What is new in an album

The album list SHALL tell the caller whether an album shared with them was never opened and how many photos others added that the album first passed on to viewers since they last looked, up to 100. A photo they added or hid, or one removed or trashed, SHALL NOT count. Only the caller SHALL learn when they looked.

#### Scenario: A shared album not yet opened

- **WHEN** a person lists an album shared with them that they never marked seen
- **THEN** it is reported as never opened

#### Scenario: Others add photos

- **WHEN** a person marked an album seen and others then add two photos it shows them
- **THEN** the list reports two new photos, and none to who added them

#### Scenario: Looked before a photo was passed on

- **WHEN** a person marks an album seen after a photo was added but before viewers can see it
- **THEN** the photo counts as new once they can

#### Scenario: Passed on again

- **WHEN** a photo a person has seen is trashed and restored, or the album is unshared and shared again for others
- **THEN** it does not count as new again

#### Scenario: The owner of a shared album

- **WHEN** another person adds photos to the caller's own album
- **THEN** the caller's list counts them, and never reports the album as never opened

#### Scenario: Shared again

- **WHEN** a person's access ends and the album is later shared with them again
- **THEN** it is reported as never opened

### Requirement: Mark an album seen

`POST /api/photos/v1/albums/{id}/seen` SHALL record that the caller saw the album as of the `through` time they send, never moving back or past now. Who cannot view the album SHALL get `not-found`. There SHALL be no MCP tool for it, and reading an album SHALL NOT mark it.

#### Scenario: Photos arrive while the person looks

- **WHEN** photos are added after the album was read and the person marks it seen with that read's time
- **THEN** those photos still count as new

#### Scenario: Not their album

- **WHEN** a person who cannot view the album marks it seen
- **THEN** the answer is `not-found`

### Requirement: Each listed photo says whether it is new

`GET /albums/{id}/assets` and `photos_list_album_assets` SHALL mark an item `new: true` when it is new to the caller by exactly the album list's rule, and SHALL leave `new` out otherwise. Marks and counts SHALL come from one rule.

#### Scenario: Others add photos

- **WHEN** others add photos after a person looked, and the person lists the album
- **THEN** those items, on every page, are marked new and no other is

#### Scenario: Never opened

- **WHEN** a person lists a shared album they never marked seen
- **THEN** no item is marked and `new` is 0

### Requirement: A visit counts from one time

The first page's `totals` SHALL carry `new` (up to 100), `never_opened` and, when marks apply, `new_since`, the time they count from. Later pages SHALL count from it. A first-page request MAY send it back as `new_since`; a malformed or future value SHALL be a validation problem.

#### Scenario: Seen during the visit

- **WHEN** the album is marked seen and read again with the visit's `new_since`
- **THEN** the marks are the same

#### Scenario: A cursor from before marks

- **WHEN** a cursor that holds no such time is used
- **THEN** the page is listed without marks

### Requirement: The list and the open album agree on entry

On entering an album, its `new` SHALL equal the number the album list shows for it at that time. Within a visit it SHALL NOT drop because the album was marked seen, so the two differ until the list is read again. This difference is intended.

#### Scenario: Entering

- **WHEN** a person opens an album the list says has three new photos
- **THEN** the album says three new

### Requirement: The web shows what is new inside an album

The web SHALL mark new tiles, name them "New", and say "3 new" or "99+ new" after the header's counts, until the member leaves the album. For an album never opened it SHALL say "New" there and mark no tile. If `new_since` is refused it SHALL read without it and show no error.

#### Scenario: Leaving and coming back

- **WHEN** a member leaves an album whose photos were marked seen and opens it again
- **THEN** no tile is marked

#### Scenario: A guest link

- **WHEN** a guest opens a shared link
- **THEN** nothing is marked new

### Requirement: An open Photos window on the web stays current

The Photos web app SHALL read what it shows again when the page comes to the front and, while the page is visible, about every 30 s for an open album and every 60 s for the timeline and the album lists. It SHALL NOT ask while the page is hidden, SHALL NOT run two checks at once, and SHALL wait longer after a failed one. A check SHALL keep the member's place.

#### Scenario: Someone adds a photo

- **WHEN** a photo arrives while the timeline or an album list is open and visible
- **THEN** it, or the album's marker, appears within about a minute without a reload

#### Scenario: A hidden page

- **WHEN** the page is hidden
- **THEN** no check is sent until it is visible again

### Requirement: A failed check on the web keeps the photos on screen

When a check of the timeline fails in a way that may pass, the Photos web app SHALL keep the photos of a month on screen, unless the month list names a newer version of that month. When the first check on coming back fails, it SHALL try once more after about 5 s, and it SHALL check at once when the browser is online again.

#### Scenario: Coming back before the connection does

- **WHEN** the member comes back to the timeline or a person's photos and the server cannot be reached yet
- **THEN** the photos stay on screen without an error, and the page reads them again by itself

### Requirement: The web says what is new wherever albums are reached

On the web an album's tile and its sidebar row, for the member's own albums as for shared ones, SHALL say "New" or how many photos are new. The "My albums" and "Shared with me" switches SHALL say how many of their albums have something new, and the "Albums" entry of a narrow window's section bar how many albums have. Each mark SHALL be part of the control's accessible name. A mark SHALL NOT reorder the member's own albums.

#### Scenario: Someone adds to your album

- **WHEN** another person added photos to an album the member owns
- **THEN** its sidebar row says how many are new, "My albums" counts the album and the sidebar keeps its order

#### Scenario: On a phone

- **WHEN** one own and one shared album have something new and the member is on the timeline
- **THEN** the "Albums" entry says 2 new

#### Scenario: Seen

- **WHEN** the member saw the album's photos
- **THEN** its row and the counts no longer include it

### Requirement: The apps say what is new wherever albums are reached

In the Photos app and Hub an album's tile, for the member's own albums as for shared ones, SHALL say "New" or how many photos are new, as part of its accessible name. Choosing an album to add to SHALL show no mark. With a server that does not say what is new, it SHALL show no mark.

#### Scenario: A tile

- **WHEN** another person added three photos to an album the member sees
- **THEN** its tile says "3 new"

### Requirement: The apps count the albums with something new

The "My albums" and "Shared with me" switches SHALL say how many of their albums have something new, and the Photos app's Albums destination and Hub's Albums button how many albums have, counting every page of both lists. The counts SHALL be read when the app opens, when it comes back and when an album list is read, and a failed read SHALL keep the last counts.

#### Scenario: On the Library

- **WHEN** one own and one shared album have something new and the member is on the Library
- **THEN** the Albums entry says 2 new

### Requirement: The apps mark an album seen

The app SHALL mark an album seen, with the time it read the album before its photos, only once the photos are shown, and SHALL keep the mark when loading them or marking fails. With a server that does not say what is new, it SHALL send nothing.

#### Scenario: Seen in the app

- **WHEN** the member opens a marked album, its photos show and they go back
- **THEN** its tile has no mark

#### Scenario: The photos do not load

- **WHEN** the member opens a marked album and its photos fail to load
- **THEN** it is not marked seen and its tile keeps the mark

### Requirement: The apps show what is new inside an album

The Photos app and Hub SHALL mark new tiles, name them "new", and say "3 new" or "99+ new" after the header's counts for as long as the album stays open, sending back the first read's `totals.new_since` on each reread. For an album never opened they SHALL say "New" there and mark no tile. If `new_since` is refused they SHALL read without it and show no error.

#### Scenario: A reread during the visit

- **WHEN** the album was marked seen and its photos are read again while it is open
- **THEN** the same photos stay marked

#### Scenario: Opened for the first time

- **WHEN** a member opens a shared album they never saw
- **THEN** the header says "New" and no tile is marked

### Requirement: Opening an album in the apps reads its detail once

The apps SHALL read an album's detail once when they open it, for the page, for who sees it and for the seen time, and SHALL NOT wait for it before asking for photos. The seen time SHALL be no later than the read of the first photos.

#### Scenario: A slow album read

- **WHEN** the album's detail is slow to answer
- **THEN** the photos show without it, and the album is marked seen once it answers


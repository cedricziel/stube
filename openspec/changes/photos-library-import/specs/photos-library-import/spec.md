# Spec Delta

## Purpose

Lets a person bring a photo library exported from another service into their own private library, with its dates, places, captions and albums.

## ADDED Requirements

### Requirement: Choose an export

Photos on the web SHALL offer a member with a home space **Import an exported library**, for one folder or for one or more ZIP files. The export SHALL be read in the browser, SHALL NOT be changed, and nothing SHALL be sent to any other service. Stube SHALL receive nothing before the person confirms, except content hashes to look up.

#### Scenario: Details in another part

- **WHEN** a picture is in the first ZIP file and its JSON file in the second, and the person picks both
- **THEN** the picture gets its details

#### Scenario: Denied without a home space

- **WHEN** a guest without a home space, or a visitor with a link, opens Photos
- **THEN** the import is not offered

### Requirement: The export is untrusted

An entry that is encrypted, is a link, has an unsafe path, or claims to unpack out of proportion SHALL be refused without being read, and unpacking SHALL stop at the size an entry claims. Refused entries SHALL be listed and the others SHALL be imported. File names, places and captions SHALL NOT be logged.

#### Scenario: A path that climbs out

- **WHEN** a ZIP file holds `../../secret.jpg`
- **THEN** the entry is listed as refused and nothing is created for it

#### Scenario: A ZIP bomb

- **WHEN** an entry of 10 KiB claims to unpack to 10 GiB
- **THEN** it is refused without unpacking

#### Scenario: Malformed details

- **WHEN** a JSON file is broken or larger than 1 MiB
- **THEN** its picture is imported without details, and both are listed as needing attention

#### Scenario: A JSON file that nobody can read

- **WHEN** a JSON file is broken, whether its picture is new, already in Stube or not in the selection
- **THEN** the preview and the end say in an alert how many could not be read, and nowhere that everything is done or already in Stube

### Requirement: Pictures find their details

The client SHALL match a picture and its JSON file across cut-off names, counters, edited copies, Live Photo videos and ZIP parts, as in design D3. A picture without a certain match SHALL be imported and listed as needing attention. It SHALL NOT get another picture's details. Where a name in the export is cut off, the title inside the JSON file SHALL agree with the picture's name. The limit of a name MAY count characters or bytes.

#### Scenario: Counter

- **WHEN** a folder holds `IMG_1.JPG`, `IMG_1(1).JPG`, `IMG_1.JPG.json` and `IMG_1.JPG(1).json`
- **THEN** each picture gets its own details

#### Scenario: Ambiguous

- **WHEN** two pictures fit one cut-off JSON name and its title decides for neither
- **THEN** both are imported without details and listed

#### Scenario: The details of a missing picture

- **WHEN** a cut-off JSON name fits only one picture, but its title names another picture, which is trashed and missing from the selection
- **THEN** the picture is imported without details and listed

#### Scenario: A name cut by bytes

- **WHEN** a Cyrillic name is cut at 46 bytes, which is fewer than 46 characters, and the title begins with it
- **THEN** the picture gets its details

#### Scenario: The picture of a video is in the trash

- **WHEN** `IMG_1.HEIC` is marked as trashed and `IMG_1.MP4` has no details of its own
- **THEN** both are left out, and the video is listed by name with that reason

#### Scenario: Two originals

- **WHEN** a folder holds `IMG_1.HEIC`, `IMG_1.JPG` and `IMG_1-edited.JPG`
- **THEN** the edited copy gets the details of `IMG_1.JPG`

### Requirement: A cut-off name is not certain

Details that rest on a cut-off name SHALL NOT be used when they could belong to another picture of the export, and SHALL NOT be added to a picture that is already in Stube. The picture SHALL be named with that reason.

#### Scenario: A cut-off name and a stored picture

- **WHEN** the person has the picture in Stube, and only a cut-off title connects it with a JSON file
- **THEN** no XMP file is created, and the picture is named because the details may belong to another picture

#### Scenario: Two pictures begin alike

- **WHEN** the export cuts a title, and two pictures begin with what is left of it
- **THEN** neither gets the details, and both are named

### Requirement: Parts are one export

The same path in several ZIP parts SHALL count as one picture with the details of all parts. An album SHALL keep its title when parts are imported one at a time. Files a Mac adds to a ZIP (`__MACOSX/` and `._*`) SHALL be left out. An unfinished download, an archive other than ZIP, and a part whose number is missing between the others SHALL be named as not read.

#### Scenario: A part is missing

- **WHEN** the person picks `Export-001.zip` and `Export-003.zip`
- **THEN** the preview and the end say in an alert that `Export-002.zip` is not in this selection, and nowhere that everything is done or already in Stube

#### Scenario: An unfinished download

- **WHEN** the selection holds `Export-002.zip.crdownload` or `Export-002.tgz`
- **THEN** it is named in an alert as a part that could not be read

#### Scenario: One path in two parts

- **WHEN** two ZIP parts hold the same picture, and its JSON file, which says `trashed`, is in one of them
- **THEN** neither copy is imported

#### Scenario: Two albums with one title

- **WHEN** the parts with the folders `Holiday` and `Holiday(1)`, both titled "Holiday", are imported one at a time
- **THEN** they become the albums "Holiday" and "Holiday (2)", in either order

### Requirement: Preview before import

The preview SHALL show the number of photos and videos, the albums, what is already in Stube, identical copies, what is left out and what needs attention, each by name. It SHALL say that trashed items are skipped and archived items are imported, that albums are private and that sharing is not carried over.

#### Scenario: Something others share

- **WHEN** one picture is visible to the person only because another member shares it
- **THEN** the preview counts it as new and says that the person gets their own copy

#### Scenario: Trash and archive

- **WHEN** one item is marked trashed and one archived
- **THEN** the preview counts one as left out and one as imported from the archive

### Requirement: Private to the person

Every folder and file SHALL be created on the condition that only the person can see its place. The import SHALL NOT create a share or a link and SHALL NOT add to an album that has one.

#### Scenario: Denied while the home space is shared

- **WHEN** another person can see the home space
- **THEN** Files answers 403 `urn:stube:problem:forbidden`, nothing is imported, and the person is told why

#### Scenario: An album of that name is shared

- **WHEN** the person already shares an album with the title of an export album
- **THEN** a new private album is created

#### Scenario: Another member looks

- **WHEN** another member of the household lists photos and albums after the import
- **THEN** none of the imported photos and albums are there, over REST or MCP

#### Scenario: Denied after a household switch

- **WHEN** the person switches account or household in another tab during the import
- **THEN** the import stops and creates nothing more

### Requirement: Originals and details

The stored bytes SHALL equal the export's. Capture time, place and caption SHALL be stored in an XMP file beside the picture, created before it, which only fills gaps. An existing XMP file and the bytes of existing photos SHALL NOT be changed. Both parts of a Live Photo SHALL be imported into one folder.

#### Scenario: The picture has no date

- **WHEN** a picture without metadata is imported with a JSON file from 2009
- **THEN** it appears in 2009, with its place and caption

#### Scenario: An edit in Stube

- **WHEN** a person edits a caption in Stube and runs the same import again
- **THEN** the edited caption stays

### Requirement: Stored pictures get their details

A picture of the export that the person has in their own home space without an XMP file SHALL get the same XMP file beside it. The file SHALL be created only when nobody else can see the picture, through its folder, a share, an album or a link. The preview SHALL say how many pictures get one. A picture whose details could not be added SHALL be named with the reason, and the client SHALL NOT then say that everything is done or already in Stube.

#### Scenario: The details were in a damaged part

- **WHEN** the first run had a picture but not the part with its JSON file, and the person imports all parts again
- **THEN** the picture is not sent again, and its date, place and caption appear in Photos

#### Scenario: From a phone backup

- **WHEN** a phone backup stored the picture before
- **THEN** an XMP file is created beside it in the backup folder, and the picture's bytes and name stay

#### Scenario: An XMP file is there

- **WHEN** another XMP file is already beside the stored picture
- **THEN** it stays as it is, no other is created, and the preview and the end say that this picture does not have its details from the export

#### Scenario: Denied where others can see the picture

- **WHEN** another person can see the stored picture through its folder, a share of the file, an album or a link
- **THEN** no XMP file is created, the picture is named with that reason, and the other pictures are imported

#### Scenario: Shared after the preview

- **WHEN** the person shares the picture between the preview and the write
- **THEN** no XMP file is created for it

### Requirement: Say what stays as it is

When a stored picture keeps a date of its own that differs from the export's by a day or more, the client SHALL say so. A stored picture that the server gives no answer for SHALL be named, and the others SHALL go on.

#### Scenario: Another date

- **WHEN** a stored picture has a date of its own, and the export says another day
- **THEN** its date stays, and the picture is named because Photos keeps it

#### Scenario: One picture without an answer

- **WHEN** the server keeps failing for one stored picture
- **THEN** that picture is named as without its details, and the others go on

#### Scenario: The connection fails during the look-up

- **WHEN** the connection breaks after the pictures were read
- **THEN** the person can try again, and the pictures are not read a second time

### Requirement: Stored once, in every album

Identical bytes SHALL be stored once and SHALL be in each album whose folder held them. Photos with a copy in the person's own home space count as already in Stube. They SHALL NOT be sent again and SHALL still join the albums. A picture that only others share with the person SHALL be imported as their own copy, and the preview SHALL say how many there are. Both halves of a Live Photo SHALL count as present once Photos has the pair, and its video SHALL NOT count as missing from an album.

#### Scenario: A picture in a year folder and an album

- **WHEN** the same bytes lie in "Photos from 2019" and in "Holiday"
- **THEN** one file is stored and the album "Holiday" shows it

#### Scenario: Two names for the same bytes

- **WHEN** the same bytes are in the export as `a.jfif`, which Photos cannot show, and as `a.jpg`
- **THEN** they are stored as `a.jpg`, and the import finishes

#### Scenario: A Live Photo is imported

- **WHEN** an album folder holds a Live Photo's picture and video, and the import ends
- **THEN** both are reported as imported, the album is complete, and nothing waits for the video

#### Scenario: A Live Photo that is there already

- **WHEN** both halves came from an earlier import or a phone backup
- **THEN** the preview counts both as already in Stube and neither is sent

#### Scenario: Shared by someone else

- **WHEN** another member shares a picture of the export with the person
- **THEN** it is not counted as already in Stube, and the import stores the person's own copy and puts that copy into the album

### Requirement: Resume without duplicates

A stopped import SHALL continue where it stopped. After a reload, picking the same export again SHALL send only what is missing, and SHALL use the albums of the first run. A create whose answer was lost SHALL be repeated with the same `Idempotency-Key`.

#### Scenario: Stopped halfway

- **WHEN** an import of ten pictures stops after four, the page is reloaded and the same export is imported
- **THEN** six pictures are sent, ten are in the library and the album exists once

#### Scenario: Lost answer

- **WHEN** the connection breaks after a file was created and before the answer arrives
- **THEN** the repeated request creates no second file

#### Scenario: The session ends

- **WHEN** the server answers 401 `urn:stube:problem:unauthenticated`, or 403 `urn:stube:problem:web:csrf-failed` after a new sign-in
- **THEN** the import stops with that reason, no file is reported as failed, and the rest can still be imported

#### Scenario: Photos is slow

- **WHEN** a stored picture has not appeared in Photos, whether or not it is in an album
- **THEN** the import is not called done and can be tried again

#### Scenario: Storage is full

- **WHEN** the server answers 507 `urn:stube:problem:insufficient-storage`
- **THEN** the import stops with that reason and can be continued
- **AND** the reason says whether the person's, the household's or the server's storage is full, by the problem's `scope`

### Requirement: Receipt

At the end the client SHALL show a receipt that accounts for every entry of the selection exactly once, with a reason for each that was not imported, and SHALL let the person save it. A file of a type Stube does not know, and one left out only because a picture of the same name is in the trash, SHALL be listed by name as needing attention. It SHALL say that everything is done only when every part could be read and no file was refused, failed or missing.

#### Scenario: A damaged part

- **WHEN** one of the chosen ZIP files cannot be read
- **THEN** the preview and the end name it in an alert, and nowhere say that everything is done or already in Stube

#### Scenario: A file is not imported

- **WHEN** a file is refused, empty or cannot be read, or a description in the export fits no picture in the selection
- **THEN** the preview and the end say so in an alert, and the end does not say that everything is done

#### Scenario: Progress for a screen reader

- **WHEN** an import of many files runs
- **THEN** each phase is announced once and the counts are not announced

#### Scenario: Counts add up

- **WHEN** an import ends
- **THEN** the numbers in the receipt add up to the number of entries in the selection

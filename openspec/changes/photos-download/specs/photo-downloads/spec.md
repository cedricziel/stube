# Spec Delta

## Purpose

Lets a person take many photos they may see out of Photos as one ZIP of originals.

## ADDED Requirements

### Requirement: A person downloads what they may see as one ZIP

Photos SHALL give a person who may see photos one ZIP of the originals of up to 500 selected photos, or of an album they may see. It SHALL be streamed with no temporary file. Every photo SHALL be checked, as a single original is, when its bytes are read.

#### Scenario: A selection

- **WHEN** member B asks for the originals of three photos B may see
- **THEN** the ZIP holds exactly those three files, byte for byte as `GET /assets/{id}/original` serves them

#### Scenario: An album viewer

- **WHEN** B, who sees A's shared album but holds none of its photos, downloads the album
- **THEN** the ZIP holds the photos the album shows B, although B has no `view` on their files in Files

#### Scenario: Not everything may be seen

- **WHEN** a selection names a photo B may not see, or one that does not exist
- **THEN** it is left out like any other missing photo and nothing says which of the two it was

#### Scenario: Links

- **WHEN** a share-link principal asks for a download or opens a download address
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`, as for a single original

#### Scenario: More than 500

- **WHEN** a request names more than 500 photos
- **THEN** it is refused as a validation problem and no address is made

### Requirement: The address is short-lived and gives no right

`POST /api/photos/v1/downloads` SHALL answer with a random address, `GET /api/photos/v1/downloads/{token}`, that is kept in memory, bound to the account and session that asked, valid for 60 seconds after it was made, for any number of starts. A download that has started SHALL NOT be cut off by the deadline. At most 8 SHALL be kept for an account.

#### Scenario: The address works more than once within a minute

- **WHEN** the person who asked opens the address twice within a minute, as some mobile browsers and download managers do
- **THEN** both requests stream the ZIP

#### Scenario: A running download goes on

- **WHEN** a download that started within the minute is still streaming after the minute
- **THEN** it is not cut off, and a new request for the address is 404

#### Scenario: Someone else

- **WHEN** another session, or a person who is not signed in, opens the address
- **THEN** the response is the same 404 as for an unknown address and the address stays valid for the right person

#### Scenario: Too late, too many, or a restart

- **WHEN** the address is older than 60 seconds, was pushed out by a ninth one, or the server restarted
- **THEN** it is 404, and the client says to try again

#### Scenario: The address does not widen access

- **WHEN** a photo is trashed, hidden, removed from the album or no longer shared after the address was made
- **THEN** its bytes are not read and the ZIP leaves it out

### Requirement: The answer says what is coming

The answer to the request SHALL give the number of items as the album counts them, a Live Photo being one, the total of their sizes including the clips the person may read, and the name of the ZIP, taken from the photos the person may see at that moment.

#### Scenario: Items and size

- **WHEN** B asks for an album that shows B 223 photos, two of them Live Photos
- **THEN** `items` is 223, `bytes` is the sum of the 223 files and the 2 clips, and `name` is the album's cleaned title with `.zip`

#### Scenario: Name of a selection

- **WHEN** the request names photos and no album, on 2026-12-26
- **THEN** `name` is `Photos 2026-12-26.zip`

#### Scenario: Name of an album

- **WHEN** an album is titled `Trip/2026: "Lake"` with a leading dot, control characters or more than 100 characters
- **THEN** the name has no path separator, control character or leading dot, at most 100 characters before `.zip`, and is `Album.zip` when nothing is left

### Requirement: Names follow what the person may know

An entry SHALL be named as `GET /assets/{id}/original` names the same photo for the same person: the file's own name for a person who holds it in their library, `YYYY-MM-DD_HHMMSS.ext` for a person who only sees it. A name that is taken SHALL get ` (2)`, ` (3)` before the extension, compared without regard to case. Every entry name SHALL be one path component, made so before names are compared.

#### Scenario: Library names

- **WHEN** the owner downloads their own photos
- **THEN** the entries carry the file names

#### Scenario: Date-time names

- **WHEN** B downloads photos that B only sees through an album
- **THEN** the entries are named by their capture time and nothing in the ZIP shows the owner's file or folder names

#### Scenario: A name that could leave the folder

- **WHEN** a photo is named `..\..\x.jpg`, `a/b.jpg` or `..`, or holds a control character
- **THEN** `/`, `\` and control characters are escaped as `%XX` and `.`, `..` and an empty name never stand for themselves, so its entry is `..%5C..%5Cx.jpg`, `a%2Fb.jpg`, `%2E%2E` or the character as `%XX`, never a path, and two names that become equal this way are numbered

#### Scenario: A clip's extension

- **WHEN** anyone downloads a Live Photo, the owner and a person who holds only the still included, and the clip's file name ends in something that is not plainly an extension
- **THEN** the clip is named like its still, without an extension, and nothing of the clip's file name is in the ZIP; a plain extension is kept in lower case

#### Scenario: A burst

- **WHEN** three photos taken in the same second go to someone who only sees them
- **THEN** their names are `2026-07-03_101500.jpg`, `2026-07-03_101500 (2).jpg` and `2026-07-03_101500 (3).jpg`

### Requirement: A Live Photo brings both parts

A still with a paired clip that the person may read as `GET /assets/{id}/motion` allows SHALL be followed in the ZIP by its clip, named like the still with the clip's plain extension, in lower case or none, and numbered together with it. A clip the person may not read SHALL be left out without a word, in the ZIP, in the answer's `items` and `bytes` and in the report alike, and its still SHALL look like an ordinary photo.

#### Scenario: Both parts

- **WHEN** B downloads a Live Photo
- **THEN** the ZIP holds `2026-07-03_101500.heic` and `2026-07-03_101500.mov`

#### Scenario: Two Live Photos with one stem

- **WHEN** B downloads two Live Photos named `IMG_1.heic` and `IMG_1.jpg`, each with a clip `IMG_1.mov`
- **THEN** the ZIP holds `IMG_1.heic` with `IMG_1.mov`, and `IMG_1 (2).jpg` with `IMG_1 (2).mov`, because a still and its clip take the first number for which both names are free, compared without regard to case, and never `IMG_1.jpg` beside `IMG_1 (2).mov`

#### Scenario: The clip may not be read

- **WHEN** B may see the still but not read its clip
- **THEN** the answer and the ZIP are the same as for a still that has no clip, and there is no `_stube-skipped.txt` if nothing else is missing

#### Scenario: The clip goes away meanwhile

- **WHEN** B could read the clip when the stream started and it cannot be read when its turn comes
- **THEN** the report counts it as one photo that could not be added, in the words used for a photo, and does not mention a clip

### Requirement: What is missing is said in plain words

A photo, or a clip that the person could read when the stream started, that is no longer available when its turn comes SHALL be left out, and the ZIP SHALL end with `_stube-skipped.txt` that counts them in words, calls each one a photo, and names neither a photo, a file, an id nor a reason that tells what the person may not see. The report SHALL be absent when nothing was left out. A read that fails half-way SHALL end the stream with an error.

#### Scenario: Removed meanwhile

- **WHEN** a photo is trashed after the request and before its bytes are read
- **THEN** the other photos are in the ZIP and `_stube-skipped.txt` says that 1 photo could not be added because it was removed or is no longer available

#### Scenario: Nothing missing

- **WHEN** every photo is read
- **THEN** the ZIP has no `_stube-skipped.txt`

#### Scenario: The name is taken

- **WHEN** a photo is already named `_stube-skipped.txt`
- **THEN** the report is `_stube-skipped-1.txt`

#### Scenario: A truncated stream

- **WHEN** a read fails half-way
- **THEN** the response ends with an error and never as a complete archive

### Requirement: Location stays where it is

Originals SHALL be streamed as stored, with no rewriting. The ZIP SHALL give no coordinate or place name to a person who may not already read it through the photo's record and its original.

#### Scenario: Originals are unchanged

- **WHEN** B downloads a photo whose file has GPS data
- **THEN** the entry is the same bytes `GET /assets/{id}/original` serves B

### Requirement: Photos web offers the download

Photos web SHALL offer **Download** where it works, ask for what B selected, say what is coming before it starts, and say "try again" when the download did not start.

#### Scenario: Say what is coming

- **WHEN** B chooses Download for 223 items of 1.8 GB
- **THEN** the page says "223 items, 1.8 GB" below the buttons, so that it moves none of them, and starts the download through the browser

#### Scenario: One photo

- **WHEN** B selects one photo and chooses Download
- **THEN** the file is downloaded as it is today and no ZIP is requested

#### Scenario: A selection larger than what is loaded

- **WHEN** B has selected 3 photos of which the page has loaded 1, and chooses Download
- **THEN** a ZIP of all 3 is requested by their ids; only a selection of exactly one photo that is loaded goes as the file itself

#### Scenario: Not offered

- **WHEN** B looks at an album that shows no photos, or opens Photos in a link session or in the Hub's web view
- **THEN** there is no Download button; in the Hub's web view the link navigation that starts a download is cancelled

#### Scenario: A Live Photo in a selection

- **WHEN** B selects only one Live Photo and chooses Download
- **THEN** it downloads as it does today, the still and then its clip, and no ZIP is requested

#### Scenario: Nothing to download

- **WHEN** B chooses Download and the answer says 0 items
- **THEN** the page says there is nothing to download and opens no address

#### Scenario: It did not start

- **WHEN** the address is gone or the download could not be made
- **THEN** the page says so and offers "Try again", which asks for a new address; a browser does not tell the page that a download it was handed failed, so the note of a started download offers "Didn't start? Try again"

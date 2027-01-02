# Spec Delta: thumbnails

## ADDED Requirements

### Requirement: One preview per file and content

The core SHALL keep at most one preview per household, file, content and size, WebP, at most 512 pixels on the longer side or, when a module asks for the large one, 2048, for JPEG, PNG, WebP, GIF (first frame), AVIF and HEIC/HEIF, of the first page of a PDF and of one frame of an MP4, MOV, M4V, 3GP, WebM or MKV video, with the orientation applied and all metadata removed, including place and camera.

#### Scenario: Two identical files

- **WHEN** a member looks at two files with the same bytes
- **THEN** each is decoded for itself and both show the same preview

#### Scenario: A rotated photo with a place

- **WHEN** a preview is made of a picture with an orientation tag and GPS data
- **THEN** the preview is upright and carries no metadata

#### Scenario: Another household

- **WHEN** a second household holds the same bytes and nobody there looked at it
- **THEN** that household has no preview and learns nothing about the first one

#### Scenario: The large preview

- **WHEN** a member opens a picture whose small preview exists
- **THEN** the large one is made for itself, and both leave when the file's content does

#### Scenario: A letter as a PDF

- **WHEN** a member looks at a PDF of several pages
- **THEN** its preview is the first page, whole, and no other page is drawn

#### Scenario: A PDF that cannot be drawn

- **WHEN** the PDF is broken or needs a password
- **THEN** there is no preview, and it is tried again under the rules for a broken picture

#### Scenario: A recording of an hour

- **WHEN** a member looks at a video of several gigabytes
- **THEN** its preview is one frame, upright, and the server reads its beginning and its end, not the rest

#### Scenario: A video without a picture track

- **WHEN** a file with a video's type holds only sound, or cannot be read
- **THEN** there is no preview, and it is tried again under the rules for a broken picture

### Requirement: A preview tells nothing about other files

The state, failure and timing of a file's preview SHALL depend only on that file and on what people who can see it did. The service SHALL NOT skip work because another file has the same content.

#### Scenario: An uploaded copy of a private picture

- **WHEN** a member uploads bytes that another member has in a private home, whose preview is ready, pending or failed
- **THEN** the status and headers are the same as for bytes nobody has

### Requirement: A module proves it has the content

The service SHALL answer a module only for content an object of that module references, and SHALL take an offered preview only with the module's grant for that exact file, for that file alone. It SHALL NOT replace an existing preview.

#### Scenario: A foreign hash

- **WHEN** a module asks for, or offers, a preview of content it has no proof for
- **THEN** the answer is not found and nothing is stored or queued

### Requirement: Made when first looked at

A preview SHALL be made only after a person looks at a picture, or be offered by a module. Requested previews SHALL run on their own queue, one at a time by default, behind no import or other background work, and at most one job SHALL exist per file, content and size.

#### Scenario: A folder during a large import

- **WHEN** a member opens a folder while thousands of photos wait to be processed
- **THEN** the folder's previews are made without waiting for the import

### Requirement: Asking is bounded

A queued preview that nobody asked for during the last 15 seconds SHALL be dropped before it starts, and at most 200 previews per account, 50 for all requests without an account together, of them at most 30 small ones, and 1000 on the server SHALL be pending. Beyond that a request SHALL answer pending and queue nothing, except as "What is on screen comes first" says. A preview asked for without an account SHALL have a lower priority than a member's.

#### Scenario: Scrolling through 10,000 pictures

- **WHEN** a member scrolls quickly through a folder of 10,000 pictures
- **THEN** no more than 200 jobs are pending for that member, and rows that left the view are not decoded

#### Scenario: Someone else is busy

- **WHEN** one member has 200 previews pending and another opens a folder
- **THEN** the other member's previews are queued as usual

#### Scenario: Guests are waiting

- **WHEN** guests of share links have 50 pictures waiting and a member of the household asks for one
- **THEN** the member's is queued and made next

#### Scenario: A row comes back

- **WHEN** a member scrolls back to a picture whose job was dropped
- **THEN** it is queued again and its preview appears

### Requirement: What is on screen comes first

A preview asked for in the last 5 seconds SHALL be made before one of the same priority that was not, and neither SHALL be dropped for that. A preview that is being tried again SHALL keep its turn, so that no other inherits its failed tries. A new preview without an account that a cap refuses SHALL take the place of the one of its household that was unasked longest, if for more than 5 seconds. A member's request SHALL NOT wait in turn behind more than one request without an account.

#### Scenario: Scrolled past in a shared folder

- **WHEN** a guest scrolls past pictures that wait and stops at others
- **THEN** those now on screen are made first, and the others later or when asked for again

#### Scenario: A late second ask

- **WHEN** a picture on screen is asked for again only after 8 seconds
- **THEN** its preview is still made

### Requirement: A picture over a limit is remembered

A picture over the pixel limit, with an unreadable size, or too large for the scratch quota SHALL be remembered for that content, and SHALL NOT be tried again until the preview recipe, the pixel limit or the scratch quota changes.

#### Scenario: A picture over the limit

- **WHEN** a member opens a folder with a picture over the pixel limit twice
- **THEN** no decoder runs for it and the icon stays

#### Scenario: After a change of limits

- **WHEN** the pixel limit changed since the picture was remembered and the server has started again
- **THEN** the next look tries once more

### Requirement: A server's failure is temporary

A decoder or scratch space that fails SHALL be tried three times and then remembered for 24 hours only, after which the next request tries again. A file whose content is lost while the storage is there SHALL be remembered for 24 hours at the first try. A file that cannot be read because storage is away, or a preview that cannot be stored, SHALL NOT be remembered as a failure.

#### Scenario: A lost file

- **WHEN** storage is there, the content of one picture is missing, and a member looks at it twice
- **THEN** the answer is that there is no preview, and the second look starts no job

#### Scenario: Storage was away

- **WHEN** storage is away through all three tries and a member looks at the picture after it is back
- **THEN** the preview is made at once, without waiting a day

#### Scenario: A broken file

- **WHEN** a member opens a folder with a broken picture
- **THEN** it is tried three times, the icon stays, and a look 24 hours later tries again

#### Scenario: A busy server

- **WHEN** a preview timed out three times and a member opens the folder a day later
- **THEN** the preview is tried again and appears

#### Scenario: Within the day

- **WHEN** the folder is opened again an hour later
- **THEN** no decoder runs and the icon stays

### Requirement: No preview waits for ever

A request that finds a preview pending without a waiting or running job SHALL queue it again. A ready preview whose blob cannot be read SHALL be removed and made again, but SHALL be kept while storage is away.

#### Scenario: The server was killed

- **WHEN** the server restarts after losing the job of a pending preview and a member looks at the picture
- **THEN** the preview is queued again and appears

#### Scenario: A lost blob

- **WHEN** the blob of a ready preview cannot be read
- **THEN** the picture is decoded again

#### Scenario: A finished preview while storage is away

- **WHEN** a member looks at a picture with a ready preview while storage is away, and again after it is back
- **THEN** the icon stays at first, and then the same preview appears without decoding again

### Requirement: Uploads come before previews

The core SHALL NOT start a preview while the disk is below its existing free-space reserve, and SHALL NOT remember that as a failure. Previews SHALL NOT count toward any person's storage.

#### Scenario: A nearly full disk

- **WHEN** free space is below the reserve and a member opens a folder of new pictures
- **THEN** the icons stay, no job runs, and previews appear after space is free again

### Requirement: The preview leaves with its file's content

When a file stops referencing a content, the core SHALL delete that file's preview of it.

#### Scenario: Deleting one of two identical files

- **WHEN** a member deletes one of them for good
- **THEN** its preview is gone and the other file still shows its own

#### Scenario: New content

- **WHEN** a file gets new content
- **THEN** the preview of the old content is gone, whether or not an old version is kept

# Spec Delta: thumbnails

## ADDED Requirements

### Requirement: One preview per household and content

The core SHALL keep at most one preview per household, picture content and size, WebP, at most 512 pixels on the longer side. It SHALL make previews for JPEG, PNG, WebP, GIF (first frame), AVIF and HEIC/HEIF, apply the orientation and remove all metadata, including place and camera.

#### Scenario: Two identical files

- **WHEN** a member looks at two files with the same bytes
- **THEN** one preview is made and both show it

#### Scenario: A rotated photo with a place

- **WHEN** a preview is made of a picture with an orientation tag and GPS data
- **THEN** the preview is upright and carries no metadata

#### Scenario: Another household

- **WHEN** a second household holds the same bytes and nobody there looked at it
- **THEN** that household has no preview and learns nothing about the first one

### Requirement: A module proves it has the content

The service SHALL answer a module only for content an object of that module references, and SHALL take an offered preview only with proof that the module read the content. It SHALL NOT replace an existing preview.

#### Scenario: A foreign hash

- **WHEN** a module asks for, or offers, a preview of content it has no proof for
- **THEN** the answer is not found and nothing is stored or queued

### Requirement: Made when first looked at

A preview SHALL be made only after a person looks at a picture, or be offered by a module. Requested previews SHALL run on their own queue, one at a time by default, behind no import or other background work, and at most one job SHALL exist per content.

#### Scenario: A folder during a large import

- **WHEN** a member opens a folder while thousands of photos wait to be processed
- **THEN** the folder's previews are made without waiting for the import

### Requirement: Asking is bounded

A queued preview that nobody asked for during the last 15 seconds SHALL be dropped before it starts, and a household SHALL have at most 200 previews pending.

#### Scenario: Scrolling through 10,000 pictures

- **WHEN** a member scrolls quickly through a folder of 10,000 pictures
- **THEN** no more than 200 jobs are pending, and rows that left the view are not decoded

#### Scenario: A row comes back

- **WHEN** a member scrolls back to a picture whose job was dropped
- **THEN** it is queued again and its preview appears

### Requirement: A picture that cannot be decoded is remembered

A picture the decoder rejects, or one over the pixel limit, SHALL be remembered for that content with the decoder's version, and SHALL NOT be tried again until that version, the recipe or the limit changes.

#### Scenario: A broken file

- **WHEN** a member opens a folder with a broken picture twice
- **THEN** the decoder ran for it once and the icon stays

#### Scenario: After an update

- **WHEN** the decoder version changed since the failure
- **THEN** the next look tries once more

### Requirement: A server's failure is temporary

A timeout, a memory limit, a killed sandbox or an I/O error SHALL be remembered for 24 hours only, after which the next request tries again.

#### Scenario: A busy server

- **WHEN** a preview timed out three times and a member opens the folder a day later
- **THEN** the preview is tried again and appears

#### Scenario: Within the day

- **WHEN** the folder is opened again an hour later
- **THEN** no decoder runs and the icon stays

### Requirement: No preview waits for ever

A request that finds a preview pending without a waiting or running job SHALL queue it again. A ready preview whose blob cannot be read SHALL be removed and made again.

#### Scenario: The server was killed

- **WHEN** the server restarts after losing the job of a pending preview and a member looks at the picture
- **THEN** the preview is queued again and appears

#### Scenario: A lost blob

- **WHEN** the blob of a ready preview cannot be read
- **THEN** the picture is decoded again

### Requirement: Uploads come before previews

The core SHALL NOT start a preview while the disk is below its existing free-space reserve, and SHALL NOT remember that as a failure. Previews SHALL NOT count toward any person's storage.

#### Scenario: A nearly full disk

- **WHEN** free space is below the reserve and a member opens a folder of new pictures
- **THEN** the icons stay, no job runs, and previews appear after space is free again

### Requirement: The preview leaves with the last copy

When the last reference to a picture's content is released, the core SHALL delete its preview.

#### Scenario: Deleting one of two copies

- **WHEN** a member deletes one of two identical files for good
- **THEN** the other still shows its preview

#### Scenario: Deleting the last copy

- **WHEN** the last copy is deleted for good
- **THEN** the preview's row and blob reference are gone

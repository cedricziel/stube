# Spec Delta

## Purpose

Builds each household's photo and video library from the files Files holds, extracts and keeps their metadata portable, and lets members read and edit assets and their personal state over REST and MCP.

## ADDED Requirements

### Requirement: Photos in mounted folders are read behind uploads

One job per household SHALL read the photos on external mounts, then the films, one at a time, newest first, in a queue of its own and in bounded runs. It SHALL find photos scanned before this existed. A disk that is away, hangs or is switched off SHALL use up no attempt. A photo that cannot be read SHALL be `failed` after 5 attempts, until it changes. The job SHALL stop when previews would take room kept for uploads, or cannot be stored. It SHALL never write to the mount.

#### Scenario: Folder attached long ago

- **WHEN** a mounted folder was scanned before Photos could read it, and its switch is on
- **THEN** its photos become `ready` with date, place, camera and previews, and appear in the timeline without any user action

#### Scenario: Upload while a mounted folder is read

- **WHEN** a member uploads a photo while 10 000 photos of a mounted folder wait
- **THEN** the upload gets its previews without waiting for them

#### Scenario: Disk away

- **WHEN** the disk of one mounted folder gives no answer for days
- **THEN** none of its photos is `failed`, photos of other mounted folders are read, and its own are read when it is back

#### Scenario: Server disk nearly full

- **WHEN** less is free than the reserve and the room kept for uploads, 10 GiB or a tenth of the disk or quota, whichever is less
- **THEN** no further mounted photo is read, none is `failed`, uploads go on, and the reading goes on by itself when there is room

#### Scenario: Server storage refuses previews

- **WHEN** Stube's own storage is away or refuses writes while mounted photos wait
- **THEN** the run ends after one photo, which loses no attempt, no further run is queued, and the schedule tries again

#### Scenario: Film larger than the free scratch space

- **WHEN** the copy of a mounted film does not fit into the free scratch space
- **THEN** the film waits without a lost attempt, photos are read, and it is read when there is space; a film larger than the whole scratch space is `failed`, as an uploaded one is

#### Scenario: Access ended or folder detached

- **WHEN** a member loses access to a mounted folder, or an admin detaches it
- **THEN** the member no longer sees its photos, and after detaching no asset and no preview of it is left

### Requirement: Assets are created from Files events with backfill

The `photos` module SHALL maintain exactly one `photos/asset` per image or video file of a household, created from `dev.stube.files.file.*` events and their `.snapshot` records through a subscriber declared with `backfill: true`. A photo or film on an external mount SHALL get an asset too, which one job per household reads. Files of other media types SHALL be ignored. Photos SHALL never store a copy of an original.

#### Scenario: New upload becomes an asset

- **WHEN** Files publishes `dev.stube.files.file.created` for `Photos/Pixel 8/PXL_20260704_101500.jpg` with media type `image/jpeg`
- **THEN** an asset with `state` `pending` exists for that file, its `source` tuple points at the file (written in the event's scope, with no `owner` tuple), `dev.stube.photos.asset.created` is published in the same transaction, and after the jobs run its `state` is `ready`

#### Scenario: Files that existed before Photos was enabled are indexed

- **WHEN** a household with 3 000 image files enables the `photos` module
- **THEN** the snapshot backfill delivers every file and the household ends with 3 000 assets, without any user action

#### Scenario: Redelivered event creates no duplicate

- **WHEN** the same `file.created` event, or a snapshot record of a file whose version is unchanged, is delivered twice
- **THEN** the household still has one asset for that file and no second `asset.created` event is published

#### Scenario: Non-media file ignored

- **WHEN** Files publishes `file.created` for `tax-2025.pdf`
- **THEN** no asset is created

#### Scenario: Module not enabled

- **WHEN** a household has the `photos` module disabled and a member uploads an image to Files
- **THEN** no asset is created until the module is enabled, at which point the backfill creates it

### Requirement: Asset lifecycle follows the file

An asset SHALL follow its file: a new version SHALL re-run extraction and derivation keeping overrides and per-account state; a move or rename of the file or a folder above it SHALL update the path without re-extraction; a trashed file SHALL hide the asset until restored; a deleted file SHALL delete the asset, its tuples, album items and blob references in one transaction and publish `dev.stube.photos.asset.deleted`.

#### Scenario: File replaced with a new version

- **WHEN** a member overwrites an image file whose asset has a user description override
- **THEN** the asset is re-extracted and re-derived, its `revision` increases, and the description override is unchanged

#### Scenario: File moved

- **WHEN** Files publishes `file.moved` for a file to `Holidays/2026/`
- **THEN** the asset's `file_path` reflects the new folder, no extraction job runs, and its search document is re-submitted

#### Scenario: File trashed and restored

- **WHEN** a member moves an image to Files' trash
- **THEN** the asset disappears from the timeline, albums, map, people and search results for every viewer, and when the file is restored the asset reappears with its albums and state intact

#### Scenario: File deleted

- **WHEN** Files publishes `file.deleted` for a file whose asset is in two albums
- **THEN** the asset and its album items are gone, the intelligence hook's `asset_deleted` ran in the same transaction, its derivative and sidecar blobs are released, `Authz::remove_object` has run for it, and `dev.stube.photos.asset.deleted` is published

#### Scenario: File renamed

- **WHEN** Files publishes `file.updated` with `changed: ["name"]` renaming `IMG_1.JPG` to `Lake.JPG`
- **THEN** the asset's file name and path are updated, its sidecar and Live Photo pairing are re-evaluated, its search document is re-submitted, and no extraction job runs

#### Scenario: Folder renamed

- **WHEN** Files publishes `dev.stube.files.folder.updated` with `changed: ["name"]`, `old_path` `Camera` and `path` `Phone camera`
- **THEN** every asset under `Camera/` has its path under `Phone camera/`

#### Scenario: Folder moved

- **WHEN** Files publishes `dev.stube.files.folder.moved` from `Camera/` to `Archive/Camera/`
- **THEN** every asset under the old path has its `file_path` under the new path

#### Scenario: File restored to another place

- **WHEN** a trashed image is restored to another folder, or under another name because its own is taken
- **THEN** the asset reappears with the new folder and file name, and no extraction job runs

#### Scenario: Folder event without the old path

- **WHEN** the event log holds a folder rename from before Files sent `old_path`, followed by the upload of an image
- **THEN** the image becomes an asset, and the rename changes no path

#### Scenario: File trashed after a folder hid its photo

- **WHEN** a photo is hidden by the trash of another folder at its former path, its own file is trashed, and that folder is restored
- **THEN** the photo stays hidden until its own file is restored

#### Scenario: Repeated place of a file

- **WHEN** an asset has a former folder path and Files publishes `file.moved` with the current path and an empty `changed`
- **THEN** the asset has the current path, keeps its id, album items and per-account state, and no extraction or thumbnail job runs
- **AND** a second event with the same path changes nothing

#### Scenario: Another folder at a stored path trashed

- **WHEN** a photo is hidden because another folder with its former path was trashed, and Files publishes `file.moved` for its live file
- **THEN** the photo is visible again, and a photo whose own file is in the trash stays hidden

#### Scenario: Another folder at a stored path deleted

- **WHEN** an asset still has a former folder path and the folder that has that path now is deleted for good
- **THEN** the asset stays, with its album items and per-account state, because its file has no `file.deleted` event

#### Scenario: Folder events stay inside their space

- **WHEN** two spaces of one household both hold `Trips/2024/` and Files publishes a folder trashed or moved event for the path in one space
- **THEN** only the assets and sidecar files of that space change, and the other space's assets, sidecar files and blob references are untouched

### Requirement: Photos catches up after it was off

After Photos was off for a household, it SHALL take over the deletions and the trash state of the files it missed. It SHALL delete an asset only when Files answers that the file is gone.

#### Scenario: Files changed while Photos was off

- **WHEN** a household turns Photos off, deletes one file for good and moves another to the trash, and turns Photos on again
- **THEN** the first asset is deleted as after `file.deleted`, the second is hidden for every viewer, and a restore of the second brings it back with its albums, caption and favourites

#### Scenario: Files cannot answer

- **WHEN** Files fails, does not know, or the file is on a mount that is offline
- **THEN** the asset keeps its albums, caption and favourites, and Photos asks again later unless Files said that the file exists

### Requirement: A photo is not left waiting

A photo that stays `pending` after its jobs gave up SHALL be queued again once its file can be read, within about two hours after the photo jobs that already wait have run, and at most three times for one content version. A photo whose job still waits or runs SHALL NOT be queued again. A check while storage is away SHALL use up no try. A photo whose file was read and cannot be decoded SHALL NOT be queued again.

#### Scenario: Storage was away for hours

- **WHEN** photos arrive or wait while storage cannot be read for longer than their jobs try, and storage is back
- **THEN** their details and pictures appear without anybody doing anything, also for photos given up before the update

#### Scenario: Only the pictures are missing

- **WHEN** the details of a photo were read and the job for its pictures gave up without storage
- **THEN** the pictures appear after storage is back

#### Scenario: A large import

- **WHEN** the jobs of many new photos wait in line for hours
- **THEN** each photo is read once and uses up no try, and a photo that was given up before gets its turn after them

#### Scenario: One lost file

- **WHEN** the file of one photo is lost and the others can be read
- **THEN** the others are queued again and the lost one uses up no try

#### Scenario: A photo that never ends

- **WHEN** the jobs of a photo never end with an answer although its file can be read
- **THEN** it is queued again three times and then left alone until its content changes

### Requirement: Live Photo videos pair with their still

A video SHALL become the motion partner of a photo when both are in one Files space and folder (an unknown space never pairs) and either share a stem, the video lasts at most 5 seconds and the capture times differ by at most 2 seconds, or their Apple content identifiers are equal. A motion partner SHALL be excluded from timeline, albums, map and search and SHALL be served through `GET /api/photos/v1/assets/{id}/motion` of the photo. A group over 16 photos or 16 videos yields no pair.

#### Scenario: Live Photo pair

- **WHEN** `IMG_0042.HEIC` and a 2.8-second `IMG_0042.MOV` taken 0.4 seconds apart are uploaded to the same folder
- **THEN** the timeline shows one photo asset, and `GET /api/photos/v1/assets/{photo}/motion` streams the video

#### Scenario: Ordinary video with the same stem

- **WHEN** a 40-second `IMG_0042.MOV` sits next to `IMG_0042.HEIC`
- **THEN** both appear as separate assets

#### Scenario: Same names in another space stay unpaired

- **WHEN** `IMG_0042.HEIC` and a 2.8-second `IMG_0042.MOV` taken 0.4 seconds apart sit in the same folder path of two different Files spaces
- **THEN** each space keeps both as separate assets, and no video is paired across the spaces, even when their content identifiers are equal

#### Scenario: A copied identifier in another folder pairs nothing

- **WHEN** a photo in a folder a member can edit carries the content identifier of a video in another folder of the same space that the member can only view
- **THEN** the two are not paired, and an existing pair of that video keeps its photo, because a pairing never reaches a file outside the folder whose editor caused it

#### Scenario: A file-only editor of a still cannot pair it with a clip they cannot edit

- **WHEN** a member who can edit one still but not the clip in the same folder renames the still to the clip's stem or gives it the clip's content identifier
- **THEN** the two are not paired, an existing pair of the clip keeps its photo, and a pair is stored only while the same accounts and links can edit both files

#### Scenario: A viewer who cannot see the still sees the clip as a video

- **WHEN** a member can view a paired clip but not its still, or the still is in the trash
- **THEN** the clip appears in the timeline, its counts and the videos filter, and its detail, preview and original are served like any video, without the pair being revealed, while a member who can view the still never sees the clip listed

#### Scenario: Turning pairing off lets the pairs go

- **WHEN** `live_photos_pairing` is off and a household holds paired stills and clips
- **THEN** within the hour each clip is an ordinary video again (the timeline, counts, search and the videos filter list it, and the still has no motion), nothing but the pairing changes, so every file, favourite, archive, hide and album row of the still and of the clip stays, and turning pairing on again pairs them again

#### Scenario: Two stills, one clip

- **WHEN** `IMG_0042.HEIC` and `IMG_0042.JPG` share one eligible `IMG_0042.MOV`, in any arrival order
- **THEN** the video pairs with the same still every time, the one whose capture time is closer and, on a tie, whose lower-cased file name sorts first (`IMG_0042.HEIC`), and the other still stays unpaired

#### Scenario: A crowded group skips only itself

- **WHEN** more than 16 photos share one content identifier, or one folder and stem, with a video
- **THEN** that group yields no pair, and a photo in it may still pair with the video through its other group (the identifier or the folder and stem)

### Requirement: A guest's file changes only what the same link brought

An XMP file that came through an upload link SHALL give details only to a photo that came through the same link. A photo and a clip SHALL become a Live Photo only when both came through the same link or neither is known to have come through one. A photo from a link SHALL NOT take an XMP file that belongs to another photo. New content from someone who may edit SHALL end the rule for that file. The files stay in Files.

#### Scenario: Denied for a photo the link did not bring

- **WHEN** a guest sends `IMG_1.HEIC.xmp` through an upload link into a folder with the owner's `IMG_1.HEIC`, before or after it
- **THEN** the photo keeps its caption, capture time, place and rating, and the XMP file is in the folder

#### Scenario: The file keeps its origin

- **WHEN** the owner renames, moves, copies, trashes and restores that XMP file, or brings back that version after another one
- **THEN** the photo still shows none of its values

#### Scenario: An editor rewrites it

- **WHEN** someone who may edit the folder stores new content in that XMP file
- **THEN** the photo shows the new values
- **WHEN** the file belonged to a guest's `IMG_1.AVIF` beside the owner's `IMG_1.HEIC`
- **THEN** the HEIC shows the new values, and the AVIF no longer shows any of that file

#### Scenario: A guest's own picture

- **WHEN** a picture and its XMP file come through the same link
- **THEN** the picture shows the values of the file, also in a copy of the folder, and an XMP file from another link does not change them

#### Scenario: A guest's look-alike

- **WHEN** a guest sends `IMG_1.AVIF` beside the owner's `IMG_1.HEIC` and `IMG_1.xmp`
- **THEN** `IMG_1.xmp` still belongs to `IMG_1.HEIC`

#### Scenario: The photo goes, its file stays

- **WHEN** the photo that `IMG_1.xmp` belongs to is deleted for good and the XMP file stays in the folder
- **THEN** the file belongs to the next photo that may own it, also one that arrives later

#### Scenario: Many files from a link

- **WHEN** more than 16 photos or clips, or more than 128 files, with the name and identifier of the owner's Live Photo come through a link
- **THEN** the owner's photo keeps its clip, and a new clip from the owner still pairs

#### Scenario: A guest's clip

- **WHEN** a clip with the name and the identifier of the owner's photo comes through a link
- **THEN** the photo gets no motion from it, and the clip is a video of its own

### Requirement: XMP sidecars belong to one photo, whatever the arrival order

Photos SHALL pair an XMP sidecar with at most one photo in its folder, by an order that ignores arrival order and never picks a video. When an arrival changes an owner, the losing and the gaining asset SHALL be extracted again; an unchanged owner and version SHALL cause no extraction. Pairings from earlier releases SHALL be repaired once per sidecar after an upgrade, in bounded steps inside one household, without a re-upload. The order is in design D3.

#### Scenario: Short-name tie is resolved the same way in every order

- **WHEN** `IMG_1.HEIC`, `IMG_1.JPG`, `IMG_1.MOV` and `IMG_1.xmp` are indexed in any of the 24 arrival orders
- **THEN** `IMG_1.xmp` belongs to the asset of `IMG_1.HEIC` and to no other asset

#### Scenario: Full file name beats a look-alike

- **WHEN** `IMG_1.JPG.xmp` is indexed next to `IMG_1.JPG` and `IMG_1.JPG.PNG`, in either arrival order
- **THEN** the sidecar belongs to `IMG_1.JPG`, and the PNG, if it had imported the sidecar first, is extracted again without its values

#### Scenario: Video never owns a sidecar

- **WHEN** `clip.mp4.xmp` is indexed next to `clip.mp4`, before or after it
- **THEN** the sidecar stays unpaired and the video imports nothing from it

#### Scenario: A new owner displaces the old one

- **WHEN** `IMG_1.xmp` belongs to `IMG_1.JPG` and `IMG_1.HEIC` is then indexed
- **THEN** `IMG_1.xmp` belongs to `IMG_1.HEIC` and both the JPEG and the HEIC are extracted again
- **WHEN** `IMG_1.HEIC.xmp` is then indexed
- **THEN** only the HEIC is extracted again

#### Scenario: A known sidecar changes content

- **WHEN** Files delivers a snapshot or `file.updated` with a new version of an `IMG_1.xmp` that already belongs to `IMG_1.HEIC`
- **THEN** only the HEIC is extracted again, once per version

#### Scenario: Redelivery extracts nothing

- **WHEN** the same photo and sidecar events, or snapshots at the same versions, are delivered again
- **THEN** no extraction job is enqueued

#### Scenario: Upgrade moves a sidecar held by a video

- **WHEN** an upgraded household has `IMG_1.xmp` paired with `IMG_1.MOV`, which carries the caption it imported, and `IMG_1.HEIC` has none
- **THEN** the pairing recovery moves the sidecar to the HEIC, extracts both again without any re-upload, the HEIC shows the caption and the MOV shows none

#### Scenario: Recovery extracts an owner that does not change

- **WHEN** an upgraded household has `IMG_1.JPG` paired with both `IMG_1.xmp` and `IMG_1.JPG.xmp`, the asset still shows the caption of the short-name sidecar, and the recovery handles either sidecar
- **THEN** `IMG_1.JPG` is extracted again, and once extracted it shows the caption of `IMG_1.JPG.xmp`

#### Scenario: Recovery runs once per sidecar

- **WHEN** the recovery delivers the same sidecar snapshot a second time
- **THEN** the pairing, the assets and the job queue are unchanged

#### Scenario: Recovery stays in its household

- **WHEN** the recovery handles a sidecar of one household while another household has the same file ids and the same video-held pairing, or the household has Photos disabled
- **THEN** the other household's pairing, assets and jobs are untouched, and the disabled household changes nothing

### Requirement: Concurrent pairing ends as a sequential run would

Photos SHALL serialize the transactions of one household that pair or delete, so overlapping arrivals end in the pairing a sequential run would and never deadlock. The lock is in design D3.

#### Scenario: Overlapping photo arrivals pair as if sequential

- **WHEN** `IMG_1.xmp` is indexed and `IMG_1.AVIF` and `IMG_1.HEIC` then arrive in two overlapping transactions, in either commit order
- **THEN** the second transaction waits for the first and `IMG_1.xmp` belongs to `IMG_1.AVIF`

#### Scenario: A sidecar and its photo arrive together

- **WHEN** `IMG_1.JPG` and `IMG_1.xmp` arrive in two overlapping transactions, in either commit order
- **THEN** `IMG_1.xmp` belongs to `IMG_1.JPG`

#### Scenario: Deleting an owner while its sidecar moves away does not deadlock

- **WHEN** `IMG_1.xmp` belongs to `IMG_1.JPG`, and `IMG_1.HEIC` is indexed while `IMG_1.JPG` is deleted in overlapping transactions
- **THEN** both transactions complete and `IMG_1.xmp` belongs to `IMG_1.HEIC`

### Requirement: Metadata is extracted with a defined precedence

Photos SHALL extract capture time and offset, GPS, dimensions, orientation, duration, camera and description from EXIF, embedded XMP, XMP sidecar files and video containers. Per field the first available source SHALL win: user override, sidecar file, embedded XMP, EXIF, video container, file name pattern, file time (capture time only). Ordering SHALL use local wall-clock time; the API SHALL also expose absolute time and whether the offset is known.

#### Scenario: Offset from EXIF

- **WHEN** a JPEG has `DateTimeOriginal 2026:07:04 10:15:00` and `OffsetTimeOriginal +02:00`
- **THEN** the asset has `taken_local` `2026-07-04T10:15:00`, `taken_at` `2026-07-04T08:15:00Z` and `tz_known` true

#### Scenario: Sidecar file wins over embedded EXIF

- **WHEN** `IMG_1.JPG` has EXIF capture time `2019-01-01 00:00:00` and the sidecar `IMG_1.JPG.xmp` next to it in Files has `exif:DateTimeOriginal 2014-05-05T14:00:00+01:00`
- **THEN** the asset's `taken_local` is `2014-05-05T14:00:00` and `taken_source` is `sidecar`

#### Scenario: Sidecar arrives after the image

- **WHEN** `IMG_1.xmp` is uploaded after `IMG_1.JPG` was indexed
- **THEN** the image's asset is re-extracted and reflects the sidecar's values

#### Scenario: An extraction that read a replaced sidecar writes nothing

- **WHEN** an extraction read `IMG_1.xmp`, and before it writes, the asset's effective sidecar becomes `IMG_1.JPG.xmp` or a newer version of `IMG_1.xmp`, appears where there was none, or disappears
- **THEN** that extraction completes without changing the asset or enqueuing `photos.derive`, and enqueues a fresh extraction of the same content version, so the asset never stays pending; the extractions run until one writes the values of the sidecar as it is then

#### Scenario: An extraction that no longer matches its asset enqueues nothing

- **WHEN** an extraction drops its write and the asset has a newer content version, is trashed, or is no longer pending
- **THEN** it completes without enqueuing another extraction

#### Scenario: No metadata at all

- **WHEN** a PNG without metadata named `Screenshot_20250102-081500.png` is indexed
- **THEN** its capture time is `2025-01-02T08:15:00` from the file name and `tz_known` is false

#### Scenario: A HEIF image without EXIF pixel tags

- **WHEN** a HEIC or AVIF image without EXIF pixel width and height (an export by another tool, or a file whose metadata was removed) is indexed
- **THEN** its width and height are read from the container without decoding it: the `ispe` size of the primary item (the grid for an iPhone photo made of tiles), with the item's `clap` and `irot` applied in the order it lists them, so the stored size is the one displayed; EXIF sizes still win when present; a container that is damaged, cut short or has no readable size gives no size and the asset fails as before with `unsupported-format`, and a size above `max_pixels` is not trusted: it fails with `too-large`

#### Scenario: A HEIF image whose EXIF has no marker

- **WHEN** a HEIC or AVIF image is indexed whose EXIF item has no `Exif` marker before the data, as some programs write it
- **THEN** its capture time, place, camera and description are read all the same, its size still comes from the container, and EXIF that lies outside its item or the bytes read counts as none

#### Scenario: A HEIF image that keeps its EXIF behind the picture

- **WHEN** a HEIC or AVIF image larger than 4 MiB is indexed whose container places the EXIF behind the first 4 MiB, at the end or between other data
- **THEN** exactly the bytes the container names are read too, once, and give the same metadata; a place past the end of the file, or one of more than 4 MiB, is not read and counts as no EXIF

#### Scenario: HEIC and AVIF photos at the date of their file are read again

- **WHEN** a HEIC, HEIF or AVIF photo, also one stored as `application/octet-stream` with such a name, was indexed by a release that did not read EXIF without the marker, and its capture time came from the file name or the file's time
- **THEN** its EXIF is read once more in the background, behind new uploads and going on after a restart: the photo moves to the month it was taken in, and gains the place, description and camera it lacks; apps learn of it as of any change of a photo's details
- **AND** what a member set by hand stays, the file is only read and no thumbnail is made again
- **AND** a photo in whose file nothing is found stays as it is, and one in the trash or on a disk that is away is read later, tried every hour and after a day once a day, and holds up no other

#### Scenario: Photos that failed for lack of a size are tried again

- **WHEN** a photo failed with `unsupported-format` and has no stored size, and the server starts with a release that reads the size of HEIF containers
- **THEN** it is extracted again once, without the person doing anything; a photo with a stored size, one that failed for another reason, a video and a trashed photo are left alone, and delivering the same file again queues nothing more

#### Scenario: Large HEIC photos that failed to decode are tried again

- **WHEN** a HEIC or HEIF photo, also one stored as `application/octet-stream` whose name ends in `.heic` or `.heif` in any case, failed with `decode-failed`, and the server starts with a release that decodes large ones within the memory limit
- **THEN** its thumbnail and preview are made again once, without the person doing anything and after the household's new uploads; a photo that is broken fails again the same way and then rests
- **AND** a photo in another format, one that failed for another reason, a video, a trashed photo and another version of the file are left alone, and delivering the same file again queues nothing more

#### Scenario: Video metadata

- **WHEN** an iPhone `.MOV` with `com.apple.quicktime.creationdate` `2026-03-01T09:00:00-0500` and an ISO 6709 location is indexed
- **THEN** the asset has `kind` `video`, its duration, dimensions after rotation, `taken_at` `2026-03-01T14:00:00Z` and the location

#### Scenario: An unset movie creation time

- **WHEN** a movie header gives zero seconds since the QuickTime epoch and no higher-priority date exists
- **THEN** extraction uses the filename date or the modification time from Files, including on re-extraction
- **AND** household snapshot recovery reprocesses matching existing container dates while preserving member date overrides

#### Scenario: Oversized metadata does not fail the asset

- **WHEN** an image carries a 5 MiB XMP packet
- **THEN** the packet is truncated at 1 MiB, the remaining fields are extracted and the asset becomes `ready`

### Requirement: Members edit asset metadata with optimistic concurrency

`PATCH /api/photos/v1/assets/{id}` SHALL let a principal with `edit` on the asset (derived from `edit` on the source file) set or clear overrides for description, local capture time with offset, and location. It SHALL require `If-Match` with the asset revision, bump the revision, publish `dev.stube.photos.asset.updated`, enqueue the sidecar write and re-submit the search document. MCP tool `photos_update_asset` SHALL call the same service.

#### Scenario: Edit description

- **WHEN** a member with `edit` on the file sends `PATCH` with `If-Match: "7"` and `{"description": "Lake Bled at dawn"}`
- **THEN** the response is 200 with `revision` 8 and the description, and within a minute the asset's Stube sidecar blob contains `dc:description` "Lake Bled at dawn"

#### Scenario: Stale revision

- **WHEN** the request carries `If-Match: "6"` while the asset is at revision 7
- **THEN** the response is 412 with problem type `urn:stube:problem:precondition-failed`

#### Scenario: Viewer cannot edit

- **WHEN** a member who sees the asset only through a shared album sends the `PATCH`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and nothing changes

#### Scenario: Invisible asset

- **WHEN** a member with no access to the asset sends the `PATCH`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Invalid location

- **WHEN** the body sets `{"location": {"lat": 95, "lon": 10}}`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and a pointer `/location/lat`

#### Scenario: Retried edit

- **WHEN** the same `PATCH` is sent twice with `Idempotency-Key: "e1"`
- **THEN** both responses are identical, the revision increased once, and one `asset.updated` event was published

#### Scenario: REST and MCP edit agree

- **WHEN** one member edits an asset's description through `photos_update_asset` and reads it with `GET /api/photos/v1/assets/{id}`
- **THEN** the tool's structured result equals the REST representation of the asset

### Requirement: Stube writes XMP sidecars for every edited asset

After a change to an asset's description, capture time, location or (as reported by the intelligence hook) named faces, Photos SHALL write an XMP sidecar blob with path hint `<original path>.xmp` holding those values, the original's `xmp:Rating`, MWG regions for named faces and the asset id, and release the previous one. Per-account favourites SHALL NOT be written. Sidecars SHALL never be written into Files or external mounts.

#### Scenario: Recovery places the sidecar next to the original

- **WHEN** an asset at `Photos/Pixel 8/a.jpg` gets a description and the household's blob manifest is rewritten
- **THEN** the manifest lists a blob owned by the asset with path `Photos/Pixel 8/a.jpg.xmp` whose XMP contains the description

#### Scenario: External mount untouched

- **WHEN** an asset on a read-only external mount is edited
- **THEN** its sidecar exists only in Photos' blob space and no file is created on the mount

#### Scenario: Debounced writes

- **WHEN** a member edits the same asset five times within 20 seconds
- **THEN** one sidecar blob is current afterwards and earlier ones are released

### Requirement: Per-account favourite, archive and hide

`POST /api/photos/v1/assets/state` SHALL set `favourite` and `archived` for up to 500 global asset ids for the calling account only, answering 200 with a per-id `updated` or `not-found`. An id SHALL be `updated` only if the asset is live, viewable, not a withheld clip and not hidden by the caller; any other id SHALL be `not-found` without a reason. Link and accountless principals SHALL get 403. MCP tool `photos_set_state` SHALL take the same body, need `photos:write`, and call the same service.

#### Scenario: Favourite three photos

- **WHEN** a member posts `{"assets": [a, b, c], "favourite": true}`
- **THEN** the response lists all three as updated, and only that member's favourites view contains them

#### Scenario: Mixed visibility

- **WHEN** the list contains one asset the member cannot view
- **THEN** that id is reported with `status` `not-found`, the others are `updated`, and the status is 200

#### Scenario: Only member accounts keep state

- **WHEN** a link principal, or a principal without an account, posts to `/assets/state`
- **THEN** the service refuses it with 403 and writes no row (the gateway may answer an accountless principal with 401 first)

#### Scenario: Hidden is not supported yet

- **WHEN** a request carries `hidden`, an unknown field, no flag, more than 500 ids or an id that is not a global photos asset id
- **THEN** the response is 400 `urn:stube:problem:validation` with a JSON pointer per fault, such as `/hidden` or `/assets/3`

#### Scenario: Withheld clip, trashed and hidden assets

- **WHEN** the list holds a trashed asset, a clip whose still the caller can view, or an asset the caller hid
- **THEN** each is `not-found` and unchanged, while a clip whose still the caller cannot view can be favourited

#### Scenario: Concurrent first writes

- **WHEN** one member's requests set `favourite` and `archived` on an asset with no state row at the same time
- **THEN** both are updated and the row keeps both flags, a flag left out of a request keeps its stored value, and a request that changes nothing leaves the version and the timeline etags alone and creates no row

#### Scenario: Month items carry the caller's archived flag

- **WHEN** a member lists a month in any view
- **THEN** each item has `archived` true only when that member archived the asset, so it is true for every item of `view=archive`, false for the items of `view=timeline`, and mixed in `view=favourites`; another member with access to the same asset reads `archived` false and the same bucket etag as before, and after the member archives an asset the old month etag no longer answers 304 and the new items carry the flag

#### Scenario: Hidden view needs recent sign-in

- **WHEN** a member whose session authenticated 2 hours ago lists `GET /api/photos/v1/assets?view=hidden`
- **THEN** the response is 401 with problem type `urn:stube:problem:step-up-required`

#### Scenario: Hidden asset is not found from the timeline

- **WHEN** a member opens `GET /api/photos/v1/assets/{id}` of an asset they hid, without `include_hidden=true`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Retried state change

- **WHEN** the same request is sent twice with `Idempotency-Key: "s1"`
- **THEN** the second response replays the first and no state version changes twice

#### Scenario: Link principal cannot change state

- **WHEN** a share-link principal posts to `/assets/state`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: REST and MCP state agree

- **WHEN** the same member archives an asset through `photos_set_state` and through REST for another asset
- **THEN** both results have the same shape and both assets appear in `GET /api/photos/v1/assets?view=archive`

#### Scenario: Tool and route share rules

- **WHEN** a member sends `photos_set_state` and the REST route equivalent ids, including ones they cannot see, a clip kept with its photo, a clip whose pair no longer holds, or too many ids
- **THEN** both give the same per-id `updated` or `not-found` and the same validation problem type and pointers, except that a stray field such as `hidden` is named at the root by the tool's schema; a token without `photos:write` cannot call the tool, a share-link token is refused by `/mcp`, and nothing is written in either case

#### Scenario: Hidden asset bytes and search need the same gate

- **WHEN** the hider, with a session older than `hidden_reauth`, requests the asset's thumbnail, original or motion video, reads its MCP resource, or searches its description through `GET /api/v1/search`
- **THEN** the byte requests and the resource answer 404 with problem type `urn:stube:problem:not-found`, and the search returns no result for the asset

#### Scenario: Other members unaffected

- **WHEN** another member who can view the asset searches the same description
- **THEN** the asset is returned to them

### Requirement: Assets are read over REST and MCP with the same authorization

`GET /api/photos/v1/assets/{id}` and `photos_get_asset` SHALL return metadata, value sources, the caller's state and visible albums to principals with `view`, and `source.file` and the file path only to principals with `library` (view on the file). `GET /api/photos/v1/assets` and `photos_list_assets` SHALL list visible assets with sealed cursors and filters. Share-link principals SHALL get no person data, and location only when the album allows it.

#### Scenario: Owner reads an asset

- **WHEN** a member with `view` on the file requests the asset
- **THEN** the response is 200 with `taken_local`, `taken_at`, `location`, `camera`, `source.file` and `account_state.favourite`

#### Scenario: Not visible

- **WHEN** another member without access to the file or any album containing the asset requests it
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Other household

- **WHEN** a member of household B requests an asset id of household A
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Paired clip is not a library item

- **WHEN** a member with `view` on a Live Photo's clip requests the clip's own asset id
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, and the clip stays reachable only through `/assets/{id}/motion` of its still

#### Scenario: Cursor of another user

- **WHEN** member M2 sends a `cursor` that was issued to member M1
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Parity of listing

- **WHEN** a member calls `photos_list_assets` with `{"view": "favourites", "limit": 20}` and `GET /api/photos/v1/assets?view=favourites&limit=20`
- **THEN** both return the same asset ids in the same order

#### Scenario: Link principal sees no location

- **WHEN** a share-link principal for an album without `link_show_location` reads an asset of that album
- **THEN** the response has no `location`, `place` or `faces` fields

#### Scenario: Album-only viewer gets no Files metadata

- **WHEN** a share-link principal, or a member who sees the asset only through an album, reads the asset
- **THEN** the response has the file name but no `source.file`, `file_path` or folder

### Requirement: Originals are streamed through Photos' authorization

`GET /api/photos/v1/assets/{id}/original` and `/motion` SHALL stream original bytes with HTTP Range support to principals with `view` on the asset, read through `Content::read_for` with the asset as `via`; album link principals SHALL get them only when the album has `link_allow_download`. An unreachable source SHALL answer 503 with problem type `urn:stube:problem:photos:source-unavailable` and `Retry-After`.

#### Scenario: Ranged video read

- **WHEN** a viewer requests `Range: bytes=1000000-1999999` of a video
- **THEN** the response is 206 with exactly those bytes and `Content-Range`

#### Scenario: Album viewer without file access

- **WHEN** a member who sees the asset only through a shared album downloads the original
- **THEN** the response is 200 with the bytes, although the member has no `view` on the file in Files, because the content service checks `view` on the asset given as `via`

#### Scenario: Link without download permission

- **WHEN** a share-link principal requests the original of an asset in an album with `link_allow_download` false
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Paired clip original is not served

- **WHEN** a member requests the original of a Live Photo clip, which is a paired part of its still and not a library item
- **THEN** the response is the same 404 as for an unknown asset; its bytes are reachable only through the still's `/motion`

#### Scenario: Hidden original needs the flag and recent sign-in

- **WHEN** a member requests the original of an asset they hid
- **THEN** the response is 404 without `include_hidden=true`, and with it 401 `urn:stube:problem:step-up-required` unless the sign-in is recent

#### Scenario: Unsafe media types download

- **WHEN** a member requests the original of an asset whose file is served as `image/svg+xml`, HTML, XML, HEIC or an unknown type
- **THEN** `Content-Disposition` is `attachment`, only JPEG, PNG, GIF, WebP, AVIF, video and audio are `inline`, and every streamed file carries `X-Content-Type-Options: nosniff`, `Cross-Origin-Resource-Policy: same-origin` and the sandbox `Content-Security-Policy` that Files sets, because the shell shares the origin

#### Scenario: Links wait for the link model

- **WHEN** a share-link principal requests any original before task 13.3 defines which links may download
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`, stricter than the album and single-asset rules above, never wider

#### Scenario: Mount offline

- **WHEN** the external mount holding the original is unavailable
- **THEN** the response is 503 with problem type `urn:stube:problem:photos:source-unavailable` and `Retry-After: 30`

#### Scenario: Denied

- **WHEN** a principal without `view` requests the original
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Motion videos need access to the clip

`GET /api/photos/v1/assets/{id}/motion` SHALL stream the photo's motion video with HTTP Range support only to principals with `view` on the photo, read through `Content::read_for` with the motion video's own asset as `via` (an exception to the originals requirement's `via`), so the caller also needs `view` on the video; every refusal, including a missing album download permission, SHALL be 404 `urn:stube:problem:not-found`, apart from the two scenarios below.

#### Scenario: Link principal gets no motion today

- **WHEN** a share-link principal, even with `view` on a still and on its clip, requests the still's motion video
- **THEN** the response is 404 `urn:stube:problem:not-found`, until the link model of task 13.3 defines the clip for links

#### Scenario: Album link without download permission

- **WHEN** a future album link carries a still but its album has no `link_allow_download`, and a link principal requests the still's motion video
- **THEN** the response is 404 `urn:stube:problem:not-found`

#### Scenario: Clip replaced during the read

- **WHEN** the clip's file is replaced after the extracted version was checked, or the clip has no stored version tag
- **THEN** the response is 404 `urn:stube:problem:not-found` and no bytes are sent

#### Scenario: Range tied to a strong tag

- **WHEN** a request carries `Range` with an `If-Range` that is a date, a weak tag or a tag other than the clip's strong tag
- **THEN** the response is 200 with the whole clip

#### Scenario: Clip source offline

- **WHEN** a caller who may view the photo and its video requests the motion video while the file source is unavailable
- **THEN** the response is 503 with problem type `urn:stube:problem:photos:source-unavailable` and `Retry-After`; a caller without access still gets 404

#### Scenario: Hidden still needs step-up

- **WHEN** an authorized caller requests the motion video of a photo or video they hid, without recent authentication
- **THEN** the response is 401 with the step-up challenge; without `include_hidden` it is 404

#### Scenario: Private clip of a shared still

- **WHEN** a member who can view a photo requests its motion video but cannot view the video
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, the same as for a photo without a clip

#### Scenario: has_motion is true only when the caller can play the motion

- **WHEN** a member lists a month or reads an asset whose paired clip is ready, eligible and viewable by them and not hidden by them
- **THEN** `has_motion` is true; it is false when the clip is not viewable, hidden by the caller, pending, trashed, without an etag or ineligible, for link principals, and on a clip listed to a viewer who cannot see its still, and the response never names the clip

#### Scenario: Motion denied

- **WHEN** a member without `view` on the photo requests its motion video
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Content-hash lookup for device backup

`POST /api/photos/v1/assets/lookup` and `photos_lookup` SHALL accept up to 1 000 BLAKE3 hashes, 64 hex digits each in any case, and return each match lowercased with the global id of the oldest asset with that content that the caller holds `library` on, omitting the rest. Trashed and caller-hidden assets SHALL NOT match, a Live Photo clip SHALL match only when the caller cannot view its live still, and share links SHALL get 403.

#### Scenario: Already backed up from another phone

- **WHEN** a member's new phone looks up the hashes of 800 camera-roll items, 600 of which the member uploaded from an old phone
- **THEN** the response maps those 600 hashes to asset ids

#### Scenario: Other member's private photo

- **WHEN** the hash belongs only to another member's private file
- **THEN** the hash is absent from the response

#### Scenario: Album or share access is not a backup

- **WHEN** the hash belongs to an asset the member sees only through an album or a direct share
- **THEN** the hash is absent from the response, because the member does not hold `library` on it

#### Scenario: Hidden and trashed

- **WHEN** the hash belongs to an asset the member has hidden, or to a trashed asset
- **THEN** the hash is absent from the response, and a photo hidden by another account but in the member's library is still found, so a hidden photo may be backed up again

#### Scenario: Live Photo clip

- **WHEN** the hash is a Live Photo's clip, and the member holds `library` on the clip
- **THEN** it maps to the clip's id if the member cannot view the still or the still is trashed, and is absent if the member can view the live still, whose own hash is then found instead, as with the asset read; the response never names the still

#### Scenario: Duplicate content

- **WHEN** several assets the member can see in the library share a hash
- **THEN** the response names the one with the lowest id, and an asset the member cannot see never takes its place

#### Scenario: Too many hashes

- **WHEN** the request has 1 001 hashes
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Malformed hash

- **WHEN** an entry is not 64 hexadecimal digits, or the body has no `blake3` list
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`, with one error at `/blake3/<index>` per bad entry

#### Scenario: Share link

- **WHEN** a share-link principal calls the endpoint
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Parity

- **WHEN** a member calls `photos_lookup` and the REST endpoint with the same hashes
- **THEN** both return the same mapping, including the clip rule, and the same validation problem with the same field pointers for too many or malformed hashes; a share link, which `/mcp` does not accept, gets 403 from REST

### Requirement: Reprocessing on request

`POST /api/photos/v1/assets/{id}/reprocess` and `photos_reprocess` SHALL re-run extraction and derivation for an asset whose caller has `edit`, answering 202 with the job id.

#### Scenario: Retry a failed asset

- **WHEN** a member with `edit` reprocesses an asset in `state` `failed` after the admin installed libheif
- **THEN** the response is 202 and the asset becomes `ready`

#### Scenario: Viewer denied

- **WHEN** an album-only viewer requests reprocessing
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried request

- **WHEN** the request is repeated with the same `Idempotency-Key`
- **THEN** the same job id is returned and one job runs

### Requirement: Files open-with resolves to the asset

`GET /api/photos/v1/assets/by-file/{file_id}` SHALL return the asset whose source is the given `files/file` global id, to principals with `view` on the asset.

#### Scenario: Open an image from Files

- **WHEN** a member opens `stube:files:file:<id>` with Photos
- **THEN** the response is the asset and the UI opens it in the viewer

#### Scenario: Not a media file or not visible

- **WHEN** the file has no asset, or the caller cannot view it
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Membership removal cleans per-account data and keeps shared albums

When `dev.stube.core.membership.removed` arrives, Photos SHALL delete the departed account's per-account asset state and SHALL transfer albums it owned to the household's earliest owner.

#### Scenario: Family album survives

- **WHEN** a member who owns an album shared with the household leaves
- **THEN** the album still exists, the household owner is its owner, and other members keep their access

### Requirement: Export writes portable album folders and a library file

The Photos `Exporter` SHALL write under `photos/` a `library.jsonl`, and per album an `albums/<title> (<short id>)/` folder with `album.json` and one XMP sidecar per item (album title in `dc:subject`, MWG regions from the hook). Every path component SHALL be sanitised with blob-storage's hint-segment rules; originals SHALL be referenced into the archive's `files/` folder, not duplicated. Embeddings and derivatives SHALL NOT be exported.

#### Scenario: Household export

- **WHEN** a household owner exports and the household has an album "Summer 2026" of 40 photos
- **THEN** the archive contains `photos/albums/Summer 2026 (<id>)/album.json` listing 40 items with paths into `files/` and 40 `.xmp` files

#### Scenario: Account export excludes others' state

- **WHEN** a member exports their account
- **THEN** `library.jsonl` contains only that member's favourite, archive and hidden flags, and only assets in the member's library or in albums the member owns

#### Scenario: External original not included

- **WHEN** an album item's original is on an external mount
- **THEN** its `album.json` entry has `included` false and the original's path

#### Scenario: Hostile file names stay inside the archive

- **WHEN** an album item's file name is `..\..\evil.jpg` and its path on an external mount contains `../` segments
- **THEN** the sidecar entry is `photos/albums/<album>/_.._evil.jpg.xmp` or another single safe segment under the album folder, the `album.json` link resolves under `files/`, and no archive entry or link leaves `photos/albums/<album>/` or `files/`

### Requirement: Asset events and resolution

Photos SHALL publish `dev.stube.photos.asset.created`, `.updated` and `.deleted` in the changing transaction, client-visible with read permission `view`, SHALL NOT publish events for per-account state changes, SHALL contribute a `SnapshotSource` for `dev.stube.photos.asset`, and SHALL resolve `photos/asset` ids to object summaries for principals with `view`.

#### Scenario: SSE update for a viewer only

- **WHEN** an asset's description changes and two members are subscribed to `dev.stube.photos.*`, one of whom cannot view the asset
- **THEN** only the member who can view it receives `dev.stube.photos.asset.updated`

#### Scenario: Favouriting publishes nothing

- **WHEN** a member favourites an asset
- **THEN** no CloudEvent is published

#### Scenario: Resolution filters invisible assets

- **WHEN** `POST /api/v1/objects/resolve` is called with an asset id the caller cannot view
- **THEN** that id is in `not_found`

### Requirement: Single assets are shared by link

`photos/asset` SHALL accept share links with role `viewer`, a role that only links may hold, created through authorization's share-link endpoint for a photo that is not trashed by principals with asset `share` (derived from `share` on the source file).

#### Scenario: A photo cannot be given to a person

- **WHEN** a member shares the asset with another account through `/api/v1/shares`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` at `/role`

#### Scenario: Album-only viewer cannot share

- **WHEN** a member who sees the asset only through a shared album creates a link for it
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Link limited to the asset

- **WHEN** the single-asset link principal requests another asset or the bucket list
- **THEN** the responses are 404 `urn:stube:problem:not-found` and 403 `urn:stube:problem:forbidden`

#### Scenario: Retried link creation

- **WHEN** the link creation is retried with the same `Idempotency-Key`
- **THEN** one link exists

### Requirement: A single-photo link gives the preview and nothing about the photo

A single-asset link principal SHALL get that photo's server-made derivatives, named `photo.<ext>` in `Content-Disposition`, and from the asset read only `id`, `kind`, `state`, `width` and `height`. It SHALL NOT get the original, motion, the file name, the capture date, the location, place names, people, albums or account ids.

#### Scenario: Share one photo

- **WHEN** a member with `share` on the file creates a viewer link for the photo and an outsider redeems it
- **THEN** the outsider can fetch the preview, `GET /api/photos/v1/assets/{id}` has exactly `id`, `kind`, `state`, `width` and `height`, and `/original` is 403

#### Scenario: The visitor knows that the download is a smaller copy

- **WHEN** the page of a photo link shows the photo
- **THEN** it says under the download button that this is a smaller copy of the photo

#### Scenario: Nothing of the photo's metadata leaves

- **WHEN** a photo carrying a position, camera, author and caption is derived
- **THEN** no derivative holds any of them

### Requirement: A shared album passes a Live Photo's clip to its viewers with the still

An album's viewers SHALL receive the paired clip of a still in the album with the still, while the album's owner may `curate` the clip as well as the still. The clip SHALL be reachable only as the still's `/motion` and stay out of every list, count and search of the viewer. A pair that goes SHALL end the grant at once, and a pair that is set SHALL bring it by a queued check, without the photo being added again. A Files-only share SHALL NOT carry the clip; links wait for task 13.3.

#### Scenario: A member of a shared album plays the motion

- **WHEN** Alice's album, shared with Bob, holds a still with a paired clip she may curate, and Bob requests the still's `/motion`, with or without a `Range`
- **THEN** he gets the clip (200 or 206), another household member the album is not shared with gets 404, and a request for `/motion` of the clip itself is 404

#### Scenario: Clip the owner may not curate

- **WHEN** the album's owner may curate the still but holds only `view` on its clip
- **THEN** the album viewers get the still alone and its motion request is 404 `urn:stube:problem:not-found`

#### Scenario: Clip paired after the still joined the album

- **WHEN** a still is already in a shared album and its clip is paired later
- **THEN** the pairing job queues the album check, and once it has run the viewers can play the motion without the photo being added again

#### Scenario: Unpairing ends the motion at once

- **WHEN** the still and its clip stop being a valid pair
- **THEN** in the pairing job's own transaction the viewers' grants on the clip end, so their motion request is 404 before any check has run; a pair set again later brings it back by the queued check, while the owner still may curate both

#### Scenario: Removing the still ends the motion

- **WHEN** the still leaves the album, the album is unshared, or the owner loses `curate` on the still or the clip
- **THEN** the curation check ends the viewers' grants on the still and its clip

#### Scenario: Still shared through Files alone

- **WHEN** a still is shared with a member through Files and its clip is not
- **THEN** the member can view the still and its motion request is 404 `urn:stube:problem:not-found`

#### Scenario: Link principal gets no motion today

- **WHEN** a link principal, even with `view` on a still and on its clip, requests the still's motion
- **THEN** the response is 404 `urn:stube:problem:not-found`, until the link model of task 13.3 defines the clip for links

### Requirement: Live Photos pair unless the setting is off

A Live Photo's still and clip SHALL be paired, one item in the timeline, counts and albums, unless `[modules.photos] live_photos_pairing` is `false`. A server whose configuration has no value for it SHALL pair, and one that sets it `false` SHALL keep every pair apart.

#### Scenario: A server without the setting

- **WHEN** a still and its clip are ready in one folder and the configuration has no `live_photos_pairing`
- **THEN** the pairing job pairs them and the library shows one item

#### Scenario: The setting is false

- **WHEN** the configuration sets `live_photos_pairing` to `false`
- **THEN** no pair is written and the hourly sweep lets every stored pair go, as the existing off scenarios say

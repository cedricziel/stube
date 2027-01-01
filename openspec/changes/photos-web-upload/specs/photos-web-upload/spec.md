# Spec Delta

## Purpose

Lets a household member upload photos and videos from a browser into their Photos library and into an album.

## ADDED Requirements

### Requirement: Upload from the timeline

The timeline page SHALL offer a member with a home space a button that opens the file picker, and SHALL accept dropped files. The button SHALL work by keyboard and at phone width. A session without a home space SHALL get neither.

#### Scenario: Choose files

- **WHEN** a member activates the button by keyboard and chooses two photos
- **THEN** both are uploaded and are in their library

#### Scenario: Drop files

- **WHEN** a member drops two photos on the timeline
- **THEN** both are uploaded as if chosen with the button

#### Scenario: The upload appears on the open timeline

- **WHEN** an upload is done and its asset appears within 2 minutes, with the timeline open and no events from the host
- **THEN** the timeline shows it without a reload, and keeps the member's scroll position and selection

#### Scenario: Denied without a home space

- **WHEN** a person without a home space opens the timeline and drops a photo
- **THEN** there is no upload button and nothing is sent

### Requirement: Accepted files

The client SHALL accept the media types Photos indexes. When the browser gives no type or `application/octet-stream`, the file extension SHALL decide. Any other file SHALL be refused before upload, by name and with the reason, and the other files SHALL continue.

#### Scenario: Raw photo without a type

- **WHEN** a member chooses `IMG_1.CR3` and the browser gives no type
- **THEN** it is uploaded

#### Scenario: Unsupported file

- **WHEN** a member chooses a PDF and a JPEG
- **THEN** the PDF is named as not supported, nothing is sent for it, and the JPEG is uploaded

#### Scenario: Denied after a household switch

- **WHEN** a member switches account or household in another tab, before choosing files or while chosen files wait, upload, or wait for "Upload anyway" or Retry
- **THEN** those files fail with "You switched to another account or household. Reload this page, then choose the files again.", no file is created and nothing is added to an album

#### Scenario: Home space gained after the page loaded

- **WHEN** a person had no home space when the page loaded, gets one and opens Photos again
- **THEN** uploads work without a reload, and nothing says they switched

#### Scenario: Unknown home space

- **WHEN** files are chosen before the page knows its home space
- **THEN** they fail with "Could not check where to upload. Try again." and nothing is sent

### Requirement: Identical content is sent once

The client SHALL look up each file's BLAKE3 hash before upload. Content already in the person's library SHALL show "Already in your library", SHALL NOT be sent, and SHALL still be added to the chosen album. Identical files in one batch SHALL be uploaded once. The result SHALL depend only on what this person may see.

#### Scenario: Already in the library

- **WHEN** a member uploads a photo they already have into an album
- **THEN** no upload is created, the row says "Already in your library", and the photo is in the album

#### Scenario: Twice in one batch

- **WHEN** a member chooses two identical files with different names
- **THEN** one upload and one file are created

#### Scenario: Denied view of another member's photo

- **WHEN** a member uploads a photo identical to one only another member can see
- **THEN** it is uploaded as new, and nothing shown says that someone else has it

### Requirement: Existing files are never overwritten

A file whose name is taken by other content SHALL be saved under a new name. The file's last-modified time SHALL be kept. A repeated create after a lost answer SHALL carry the same `Idempotency-Key`.

#### Scenario: Same name, different content

- **WHEN** a member uploads `beach.jpg` and the folder holds another `beach.jpg`
- **THEN** both files exist and the first is unchanged

#### Scenario: Retried create

- **WHEN** the answer to the file create is lost and the member retries
- **THEN** the create carries the same `Idempotency-Key` and one file exists

### Requirement: Private destination folder

Uploads SHALL go to "Uploaded to Photos" in the member's home root. If that folder has a share or link, the client SHALL take the first of "Uploaded to Photos (2)", "(3)" and so on that is free or has neither. The check SHALL run at the start of every batch, before any byte is sent, and again before a retry of a file that has not been created yet. A retry of only the album step needs no check.

#### Scenario: Private folder exists

- **WHEN** a member uploads and "Uploaded to Photos" exists without a share or link
- **THEN** the files go there and no folder is created

#### Scenario: Folder was shared

- **WHEN** "Uploaded to Photos" has a share, and the member uploads two batches
- **THEN** both batches go to one new folder, "Uploaded to Photos (2)"

#### Scenario: Shared between batches

- **WHEN** the folder gets a link after the first batch, and the member uploads again without reloading
- **THEN** the second batch does not go to that folder

#### Scenario: Retry after sharing

- **WHEN** a create fails, the folder is shared, and the member retries
- **THEN** the file is not created in the shared folder but in the next private one, and if the home root was shared instead, the retry waits for "Upload anyway"

### Requirement: Shared home needs a decision

If the home root has a share or link, the client SHALL hold the batch and say that other people can see these uploads. It SHALL upload only after "Upload anyway". If a check cannot be completed, it SHALL send nothing, show the reason, and SHALL NOT offer "Upload anyway".

#### Scenario: Upload anyway

- **WHEN** the home root is shared and the member chooses "Upload anyway"
- **THEN** the batch is uploaded

#### Scenario: Cancel

- **WHEN** the home root is shared and the member cancels
- **THEN** no folder, upload or file is created

#### Scenario: Denied check

- **WHEN** reading the shares or links answers 403 `urn:stube:problem:forbidden`
- **THEN** nothing is created, the reason is shown and "Upload anyway" is not offered

### Requirement: Progress, cancel and retry

The client SHALL show progress per file and overall, let the person cancel one file, and let them retry a failed one. When nothing is uploading or waiting, "Clear list" SHALL take the list off the screen, failed files included. Uploads SHALL go on when the Photos window closes and SHALL report to the shell tray. Leaving or reloading the page while uploads are queued or running SHALL warn. A file that is uploaded and still waits to be added to its album counts as running.

#### Scenario: Cancel one

- **WHEN** a member cancels one of three running uploads
- **THEN** it creates no file and the other two finish

#### Scenario: Window closed

- **WHEN** the member closes the Photos window during an upload
- **THEN** the upload finishes and the tray shows its progress

#### Scenario: Leaving the page

- **WHEN** the member reloads while an upload runs, and again after all have finished
- **THEN** the browser warns the first time only

### Requirement: Names have room in a narrow upload panel
In a narrow panel, whatever the window's width, only the cancel button SHALL share a file name's line: the bar, the message and Retry stand under it.

#### Scenario: Narrow panel

- **WHEN** the panel is 320 px wide
- **THEN** each row's bar or message is under its name, and the cancel button keeps its size

### Requirement: Readable upload list

The upload panel SHALL keep this in Photos and in Files. While a file is read before its first byte is sent, its row SHALL show "Preparing…" with the share read, SHALL announce this to a screen reader once and not at each step, and SHALL allow cancel, which stops the reading. When files failed, the overall line SHALL count them, and SHALL NOT read "0 of 0 uploaded", also when every file was cancelled. A file name SHALL stay readable at phone width, with a row's message below it.

#### Scenario: Large video

- **WHEN** the browser is still reading a chosen video and nothing has been sent
- **THEN** its row says "Preparing… 40%", and cancel stops the reading

#### Scenario: Failed files

- **WHEN** 2 of 5 files upload and 3 fail, and later every file of another list fails
- **THEN** the panels say "2 of 5 uploaded, 3 failed" and "3 uploads failed"

#### Scenario: Long name at phone width

- **WHEN** a file with a long name fails at a width of 390 px
- **THEN** the name is shown, the reason is below it and the page does not scroll sideways

### Requirement: One-line upload list in Photos

In Photos the upload list SHALL be one line at the bottom, with the overall count and, while files upload, one overall progress bar. It SHALL open and close from that line by pointer and keyboard, SHALL open by itself when a file fails, SHALL list failed files first, and open SHALL take at most a third of the window's height.

#### Scenario: Six files, one fails

- **WHEN** 6 files upload and 1 fails
- **THEN** the list opens with the failure, and its line reads "5 of 6 uploaded, 1 failed"

#### Scenario: Closed again

- **WHEN** the member closes the list and the remaining files finish
- **THEN** it stays one line until another file fails

### Requirement: Empty files are refused

Photos SHALL refuse a file of 0 bytes before anything is sent, saying "This file is empty", without a retry.

#### Scenario: Empty photo

- **WHEN** a member chooses an `a.jpg` of 0 bytes with another photo
- **THEN** the other uploads, and `a.jpg` is listed as empty and nothing is sent for it

### Requirement: Named upload failures

A 413 SHALL fail only its file, named as too large. A 507 SHALL fail its file and every file still queued with the reason that storage is full, without sending the queued ones. Failed files SHALL be retryable and SHALL stay listed when more files are added. A retry after the create answered 404 SHALL send the bytes again. A file cancelled after it was saved SHALL say that it is in the library and not in the album.

#### Scenario: Too large

- **WHEN** one of two uploads answers 413 `urn:stube:problem:payload-too-large`
- **THEN** that file is named as too large and the other finishes

#### Scenario: Storage full

- **WHEN** an upload answers 507 `urn:stube:problem:insufficient-storage` with two files queued
- **THEN** all three show that reason, and nothing is sent for the queued two until a retry

### Requirement: Upload into an album

The Add photos dialog SHALL offer upload to a person who may add to the album, once the note about who can see the album is shown. Files dropped on the album SHALL open the dialog with the files staged. Nothing SHALL be sent before the person confirms.

#### Scenario: Contributor uploads

- **WHEN** a contributor uploads two photos into a shared album
- **THEN** both are in the contributor's library and in the album

#### Scenario: Drop on the album

- **WHEN** a member drops files on an album they may add to
- **THEN** the dialog opens with the files listed, and nothing is sent until they choose upload

#### Scenario: Denied to a viewer

- **WHEN** a person who may only look at the album drops a photo on it
- **THEN** there is no upload control, no dialog opens and nothing is sent

### Requirement: Album step is separate

After an upload, the client SHALL wait up to 2 minutes for the asset and then add it to the album. If the asset is not there in time, the row SHALL say "Uploaded, not yet in the album". A failed album step SHALL leave the photo in the library, tell the person, and be retried without another upload.

#### Scenario: Asset is late

- **WHEN** no asset exists after 2 minutes, and the member retries once it does
- **THEN** the photo is added to the album and no second upload or file is created

#### Scenario: Denied album add

- **WHEN** the right to add is removed during the upload and the add answers 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** the photo stays in the library, the person is told it is not in the album, and retry repeats only the album step

#### Scenario: Retried add

- **WHEN** the answer to the album add is lost and the member retries
- **THEN** the add carries the same `Idempotency-Key` and the album holds the photo once

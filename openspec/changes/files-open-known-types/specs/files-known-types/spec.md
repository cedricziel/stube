# Spec Delta: files-known-types

## ADDED Requirements

### Requirement: Open iPhone photos

Files SHALL show a signed-in member a HEIC or HEIF photo in its viewer as a picture the server made of it, on the web and in Hub, with **Download** for the original.

#### Scenario: Look at a photo from a phone

- **WHEN** a member opens `IMG_4012.HEIC` in a browser without HEIC support, or in Hub
- **THEN** the picture is shown upright, and Download saves the unchanged original

#### Scenario: The picture is still being made

- **WHEN** the server answers `202` with `Retry-After`
- **THEN** the viewer says it is preparing the picture and asks again after that time

#### Scenario: No picture can be made

- **WHEN** the server answers `404` `urn:stube:problem:files:no-preview` or `507` `urn:stube:problem:insufficient-storage`
- **THEN** the viewer offers the download

#### Scenario: Access ended

- **WHEN** a member whose access was removed asks for either size of the picture
- **THEN** the answer is `404` `urn:stube:problem:not-found`, also with a known `ETag`

### Requirement: Sharp pictures

`GET /api/files/v1/files/{id}/thumbnail?size=large` SHALL answer a picture of at most 2048 pixels on its longer side under the checks and answers of the small preview. It SHALL carry no metadata of the original, and another `size` value SHALL answer `400` `urn:stube:problem:validation`.

#### Scenario: Read a sign in a photo

- **WHEN** a member opens a 4032 by 3024 pixel photo in HEIC
- **THEN** the viewer shows the large picture, and the list still loads only small ones

#### Scenario: The place stays private

- **WHEN** the original names its camera and the place it was taken
- **THEN** neither is in the large picture

### Requirement: Read text files

Files SHALL show a signed-in member code, JSON, YAML, log, settings, calendar and contact files of up to 1 MiB as their source text, and CSV and TSV files of that size as a table with their source text one step away, and SHALL run and render nothing in them. A CSV or TSV file that cannot be read as a table SHALL be shown as its source text. SVG and HTML files SHALL stay downloads.

#### Scenario: Look at an exported table

- **WHEN** a member opens `budget.csv`, stored with a spreadsheet type by the computer that uploaded it
- **THEN** its lines are shown as the rows of a table, and **Source** shows them as text

#### Scenario: A file that only ends in .csv

- **WHEN** a member opens `diary.csv`, whose lines hold no separated values
- **THEN** its source text is shown

#### Scenario: Markup in a text file

- **WHEN** a JSON file holds `<script>` and an image with an error handler
- **THEN** both are shown as typed and nothing runs or loads

#### Scenario: Denied

- **WHEN** a member without access opens the address of a text file
- **THEN** the content route answers `404` `urn:stube:problem:not-found` and no text is shown

### Requirement: Say when a recording cannot be played

When the browser cannot decode a recording, Files SHALL say that this browser cannot play it and offer the download. When it can play only the sound of a video, Files SHALL say that and offer the download, and keep the sound playable. A lost connection SHALL still offer a retry.

#### Scenario: An old camera film

- **WHEN** a member opens `birthday.avi` in a browser that cannot decode it
- **THEN** the viewer says so, offers Download and does not suggest trying again

#### Scenario: A phone film without its picture

- **WHEN** a guest opens a film from a phone in a browser that decodes its sound and not its picture
- **THEN** the viewer says that only the sound can be played, offers Download and keeps the player

### Requirement: Read a PDF in place

Files SHALL draw every page of a PDF of up to 64 MB for a signed-in member, on the web and in Hub, with the page number, zoom and text that can be selected and read aloud. Nothing in the PDF SHALL run, cause a request or open a file. A link SHALL say where it leads before it opens, and only web, mail and telephone addresses SHALL open. The window SHALL stay usable while a PDF is read.

#### Scenario: Three pages on a phone

- **WHEN** a member opens a PDF of three pages on a phone
- **THEN** each page fits the width of the screen, all three can be reached, and the page number is shown

#### Scenario: A harmful PDF

- **WHEN** a member opens a PDF with a script that runs on opening, a link that starts a program and a link to a website
- **THEN** no script runs, nothing is requested, and only the link to the website can be used

#### Scenario: A protected or damaged PDF

- **WHEN** a member opens a PDF that needs a password, or a damaged one
- **THEN** Files says which of the two it is and offers Download

#### Scenario: A PDF that keeps the reader busy

- **WHEN** a PDF takes longer than 20 seconds to open or to draw one page
- **THEN** Files stops reading it, says so and offers Download, and the window could be used all the time

#### Scenario: A PDF the member lost access to

- **WHEN** a member presses Space on a PDF that is no longer shared with them
- **THEN** the content route answers `404` `urn:stube:problem:not-found` and nothing of the PDF is shown

### Requirement: Open files with the device's viewer in Hub

Hub on iPhone, iPad and Mac SHALL offer **Open** on the page of a file whose type the device's viewer shows without running scripts. It SHALL take only the file's global ID from the page, read the file with the member's session, and delete its temporary copy when the viewer closes, the member signs out or the household changes.

#### Scenario: Read a letter on a phone

- **WHEN** a member opens `Letter.docx` in Hub and taps Open
- **THEN** the system viewer shows it under its name, and closing it returns to the same place in Files with no copy left behind

#### Scenario: Access ended before opening

- **WHEN** the member's access was removed and they tap Open
- **THEN** the content request answers `404` `urn:stube:problem:not-found`, no viewer opens, no copy stays and Files says the file can no longer be opened

#### Scenario: A file that could run something

- **WHEN** a page asks the host to open an HTML or SVG file, whatever type it claims
- **THEN** the host refuses it as unsupported without reading it

#### Scenario: Sign out while a file is open

- **WHEN** the session ends or the household changes while the viewer is open or the file is loading
- **THEN** the viewer closes, and the copy is deleted

#### Scenario: A host without a viewer

- **WHEN** the browser, Android or an older Hub shows the file page
- **THEN** there is no Open button and Download works as before

### Requirement: Read office documents as text

Files SHALL give a member who can view a DOCX, ODT, XLSX, ODS, PPTX or ODP file its text through `GET /api/files/v1/files/{id}/text` and `files_read_text`, with the same result, and show it in the web viewer with a note that layout and pictures are missing. The server SHALL read the file only in its confined reader, SHALL load nothing the document names and SHALL store no copy of the text.

#### Scenario: Read a school letter in the browser

- **WHEN** a member opens `Letter.docx` on the web
- **THEN** headings, paragraphs and lists are shown in order as text, and Download saves the original

#### Scenario: Check a number in a spreadsheet

- **WHEN** a member opens `Budget.xlsx` with two sheets
- **THEN** each sheet is shown under its name as a table of its stored values, and a hidden sheet is not shown

#### Scenario: An assistant reads the same letter

- **WHEN** the same member asks through `files_read_text`
- **THEN** the result equals the REST answer

#### Scenario: Denied

- **WHEN** a member without access, or a share link, asks on either path
- **THEN** both answer `404` `urn:stube:problem:not-found` and the reader does not start

#### Scenario: A harmful document

- **WHEN** a document unpacks to more than the limits, names an outside address, contains a macro or holds broken XML
- **THEN** the server contacts nothing and runs no macro, stays within its limits, and answers the text it could read or `404` `urn:stube:problem:files:no-text`

#### Scenario: A protected document

- **WHEN** the document needs a password
- **THEN** the answer is `404` `urn:stube:problem:files:no-text` and the viewer offers the download

### Requirement: Pictures of PDFs and videos in lists

Files lists SHALL show the first page of a PDF and one frame of a video in place of the icon, under the rules for pictures in lists.

#### Scenario: Find the right scan

- **WHEN** a member opens a folder with ten scanned PDFs
- **THEN** each row in view gets its first page, and the icon stays where none can be made

#### Scenario: Denied

- **WHEN** a member without access asks for the preview of a PDF or a video
- **THEN** the answer is `404` `urn:stube:problem:not-found` and nothing is queued

### Requirement: Guests get small pictures of photos

A view link SHALL hand out the small preview of a JPEG, PNG, WebP, GIF, AVIF, HEIC or HEIF photo below its root, under every check and answer of the large picture for guests. The content of the file SHALL decide whether it is a photo, before a preview is served, queued or made. The preview SHALL hold no metadata of the original, and the limits for members SHALL apply. PDFs, videos and every other type SHALL have none for guests.

#### Scenario: The small picture of a photo

- **WHEN** a guest asks for the small preview of a photo below the link
- **THEN** it is served or made like a member's, and it names neither the place nor the camera

#### Scenario: No link, no picture

- **WHEN** the link has expired or was withdrawn, still waits for its password, or only takes uploads
- **THEN** no small preview is served and nothing is queued

#### Scenario: A file outside the folder

- **WHEN** a guest asks for the small preview of a file outside the link and of one that does not exist
- **THEN** both answers are the same `404` `urn:stube:problem:not-found`, given before the file's type or content is looked at and after the same time

#### Scenario: A long list and an opened photo

- **WHEN** guests have 30 small previews waiting
- **THEN** a further small one queues nothing and is asked to come back, and the large picture of an opened iPhone photo is still queued

### Requirement: The share page's list shows small pictures

The list of a shared folder SHALL show the small preview of a photo in view in place of its icon, and SHALL ask for none of a row out of view. It SHALL ask for none of a PDF, a video, a mounted file or any other type, which keep their icons. A photo without a preview SHALL keep its icon and still open.

#### Scenario: A guest looks for a photo

- **WHEN** a guest opens a shared folder with photos, a PDF and a video
- **THEN** each photo in view shows its small picture, and the PDF and the video keep their icons

#### Scenario: A long folder

- **WHEN** a guest scrolls fast through a folder with 1,000 photos
- **THEN** a row that only passes by is not asked for, and a picture made before is not made again

### Requirement: Guests see iPhone photos

A view link SHALL show a HEIC or HEIF photo below its root as the large picture, and SHALL keep every other rule of the share page. The picture SHALL hold no place or other metadata of the original. The content of the file SHALL decide whether it is such a photo, not its name or stored type, and SHALL be checked before a picture is served, queued or made. A PDF and active content SHALL stay downloads for guests.

#### Scenario: A relative without an Apple device

- **WHEN** a guest opens a HEIC photo through a view link
- **THEN** the picture is shown and Download saves the original

#### Scenario: The link ended or names another file

- **WHEN** the link was revoked, or the guest asks for a file outside it or through an upload-only link
- **THEN** no picture is served and nothing is queued
- **AND** an ended link answers `401` `urn:stube:problem:unauthenticated`, a file outside a live link `404` `urn:stube:problem:not-found`, and an upload-only link, whose token reads nothing, `403` `urn:stube:problem:forbidden` for every file

#### Scenario: Another file that is called a photo

- **WHEN** a guest asks for the picture of a PDF, a video or a file with the marks of both a photo and a video, stored as `image/heic`
- **THEN** the answer is the `404` `urn:stube:problem:not-found` of every other type, no program is started and nothing is queued or remembered
- **AND** that holds after a member opened the file, and members see its preview as before

#### Scenario: The link ends while the picture is made

- **WHEN** a link is revoked while its guest waits for a picture
- **THEN** the guest's next request answers `401` `urn:stube:problem:unauthenticated`

#### Scenario: Many guests at once

- **WHEN** guests have 50 pictures waiting
- **THEN** another guest request queues nothing and is asked to come back, and a member's request is still queued and made before the waiting ones of guests

#### Scenario: A member opens a photo that waits for a guest

- **WHEN** a picture waits for a guest and a member asks for the same one
- **THEN** it moves to the members' line and is made once

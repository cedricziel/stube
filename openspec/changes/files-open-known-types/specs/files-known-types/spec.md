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

Files SHALL show a signed-in member CSV, TSV, code, JSON, YAML, log, settings, calendar and contact files of up to 1 MiB as their source text, and SHALL run and render nothing in them. SVG and HTML files SHALL stay downloads.

#### Scenario: Look at an exported table

- **WHEN** a member opens `budget.csv`, stored with a spreadsheet type by the computer that uploaded it
- **THEN** its lines are shown as text

#### Scenario: Markup in a text file

- **WHEN** a JSON file holds `<script>` and an image with an error handler
- **THEN** both are shown as typed and nothing runs or loads

#### Scenario: Denied

- **WHEN** a member without access opens the address of a text file
- **THEN** the content route answers `404` `urn:stube:problem:not-found` and no text is shown

### Requirement: Say when a recording cannot be played

When the browser cannot decode a recording, Files SHALL say that this browser cannot play it and offer the download. A lost connection SHALL still offer a retry.

#### Scenario: An old camera film

- **WHEN** a member opens `birthday.avi` in a browser that cannot decode it
- **THEN** the viewer says so, offers Download and does not suggest trying again

### Requirement: Show a whole PDF or offer it

Files SHALL frame a PDF only where the browser shows all its pages, and offer the download elsewhere.

#### Scenario: Two pages on a phone

- **WHEN** a member opens a PDF of two pages in a phone's browser
- **THEN** both pages can be read, or the viewer offers the download instead of half a document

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
- **THEN** each sheet is shown under its name as a table of its stored values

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

### Requirement: Guests see iPhone photos

A view link SHALL show a HEIC or HEIF photo below its root as the large picture, and SHALL keep every other rule of the share page. A PDF and active content SHALL stay downloads for guests.

#### Scenario: A relative without an Apple device

- **WHEN** a guest opens a HEIC photo through a view link
- **THEN** the picture is shown and Download saves the original

#### Scenario: The link ended or names another file

- **WHEN** the link was revoked, or the guest asks for a file outside it or through an upload-only link
- **THEN** no picture is served and nothing is queued
- **AND** an ended link answers `401` `urn:stube:problem:unauthenticated`, and a file outside a live link `404` `urn:stube:problem:not-found`

#### Scenario: Many guests at once

- **WHEN** guests have 50 pictures waiting
- **THEN** another guest request queues nothing and is asked to come back, and a member's request is still queued

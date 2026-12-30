# Spec Delta: files-search-scans

## Purpose

A member finds a scanned PDF by the words printed on it. The household's own server reads it, and only people who may open the file ever see those words.

## ADDED Requirements

### Requirement: A scanned PDF is found by its printed words

Files SHALL recognize German and English print in a managed PDF without a text layer and add the text to that file's search document. REST, MCP, web and Hub SHALL return the same authorized result with the matching sentence.

#### Scenario: The owner and a sharee find it

- **WHEN** a scan shows the printed word `Zaunpfosten` and its owner and a member it is shared with search for that word
- **THEN** both find the file with the sentence around the word

#### Scenario: The same result everywhere

- **WHEN** the same person searches for the word through REST, `core_search`, the web and Hub
- **THEN** each returns the file

#### Scenario: Denied variant

- **WHEN** a member without `view` on the file, a guest, or a member of another household holding the same scan searches for the word
- **THEN** the file is not returned, and no sentence, facet or total hints at it

#### Scenario: Access ends

- **WHEN** the owner ends the share
- **THEN** the former sharee's next search returns neither the file nor any of its text

### Requirement: Scans are read only on the household's server and inside the sandbox

Files SHALL render and recognize pages only through the sandbox launcher, with time, memory, page and output limits, and SHALL send nothing to another service. No log, event, trace or error SHALL carry recognized text, a file name or a message of the programs. No route SHALL return the stored text, except at most a sender, a date and an amount found in it, to people who may change the file.

#### Scenario: A hostile or huge scan

- **WHEN** a page exceeds its time or memory limit
- **THEN** its program is stopped, the other pages are still read, and the server keeps serving

#### Scenario: The sandbox is unavailable

- **WHEN** the host cannot confine the programs
- **THEN** no scan is read, and scans stay findable by name

### Requirement: Encrypted files are never read

Files SHALL read only a file already recorded as a PDF without a text layer. It SHALL NOT read the text or the pages of an encrypted PDF, also one that opens without a password, and SHALL take out of search words it read from such a file before.

#### Scenario: An encrypted bill

- **WHEN** a private bill is saved, or an encrypted file is named `Rechnung.pdf`
- **THEN** neither reaches the recognition, and neither counts as failed

#### Scenario: A PDF with only an owner password

- **WHEN** a PDF opens without a password but is encrypted, with everything allowed or with copying denied
- **THEN** neither its text nor its pages are read, and it is found by its name only

#### Scenario: A password-protected scan

- **WHEN** a scan needs a password to open
- **THEN** it is found by its name only, and Stube does not ask for the password

### Requirement: Reading is gentle and needs no setup

Files SHALL read existing and new scans in the background, one page at a time on the server and on one processor core, and households SHALL take turns page by page. It SHALL read at most 30 pages and work at most five minutes on one file, apart from finishing the page it is on. A scan that could not be read SHALL NOT be tried again until its content or the reader changes; one that storage could not provide SHALL be tried again after about an hour.

#### Scenario: Existing scans

- **WHEN** a household with 1,000 scans updates
- **THEN** they are read over time, newest first, while uploads and the reading of text PDFs continue

#### Scenario: A long scan

- **WHEN** a scan has 40 pages
- **THEN** the words of the first 30 are found, and its status is `partial`

#### Scenario: Two households

- **WHEN** one household has many slow scans and another has one new scan
- **THEN** a page of the other household's scan is read after at most one page of the first

#### Scenario: A restart

- **WHEN** the server restarts while a scan is being read
- **THEN** that scan is read again later, and no finished scan is repeated

### Requirement: Recognized text follows its file

Files SHALL store recognized text per household and content. A rename or move SHALL keep it. A new version SHALL replace it. Deletion of the last live file that holds the content, and deletion of the household's Files data, SHALL remove it.

#### Scenario: A new version

- **WHEN** a scan is replaced by a scan of another letter
- **THEN** search no longer finds the file by the old words, and finds it by the new ones once it has been read

#### Scenario: Trash

- **WHEN** a scan, or a folder above it, is moved to the trash
- **THEN** no search returns it, it is not read, and its stored text is removed by the next run

### Requirement: A household can turn reading off

Files SHALL offer the household setting `read_scans`, on by default, to people who may manage the household. When it is off, Files SHALL read no scan and SHALL erase stored recognized text and take it out of search within minutes, however many scans the household holds.

#### Scenario: Turned off

- **WHEN** a household admin turns **Read scans** off on the web or in Hub
- **THEN** scans are no longer found by printed words, stay findable by name, and the stored text is erased

#### Scenario: Denied variant

- **WHEN** a member without `manage` sends `PATCH /api/v1/settings/files/household` with `read_scans`
- **THEN** the answer is 403 with the problem type `forbidden`, and nothing changes

#### Scenario: Repeated request

- **WHEN** the same change is sent again, with or without the same `Idempotency-Key`
- **THEN** the setting stays the same, and nothing more is erased or read

#### Scenario: Turned off while a result is stored

- **WHEN** the setting is turned off between the reading of a scan and the storing of its words
- **THEN** the words are not kept, and a document that already had them loses them

#### Scenario: Turned on again

- **WHEN** the admin turns it on again
- **THEN** the scans are read again and found by their words

### Requirement: A person sees whether a scan was read

For a live managed PDF without a text layer, the folder listing, `POST /nodes/stat` and `files_list` SHALL return `scan_text` as `waiting`, `read`, `partial`, `no-words`, `failed` or `off`, and Details SHALL say it in words. Other items, an encrypted file, `GET /nodes/{id}` and every answer to a share link's bearer SHALL NOT carry the field. The value SHALL NOT contain recognized text or an error message.

#### Scenario: The same status in REST and MCP

- **WHEN** a person who may view a scan lists its folder through REST and through `files_list`
- **THEN** both return the same `scan_text`

#### Scenario: A scan that could not be read

- **WHEN** a person opens Details of a scan with no readable page
- **THEN** it says that the scan could not be read and is found by name

#### Scenario: Denied variant

- **WHEN** a person without `view` on the scan lists the folder or asks for its status
- **THEN** the listing leaves it out, `POST /nodes/stat` names it in `not_found`, and neither returns `scan_text`

#### Scenario: A view link

- **WHEN** a person opens a folder with a scan through a view link
- **THEN** the scan is listed without `scan_text`

#### Scenario: Reading was just turned off

- **WHEN** an admin turns reading off and the words are not erased yet
- **THEN** every scan already says `off`

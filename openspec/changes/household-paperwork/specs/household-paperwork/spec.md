# Spec Delta: household-paperwork

## Purpose

A member turns a paper letter into a file that they find by its words, its sender, its date or its amount, and can take out at any time.

## ADDED Requirements

### Requirement: Add a letter from pictures or a file

Files SHALL let a member add a letter from one or more pictures or a PDF, on the web and in Hub, into a folder that they can change. Pictures SHALL become one PDF in the chosen order, without any data beside the picture that is not needed to draw it in its colours, and the dialog SHALL say so. A picked PDF SHALL be stored unchanged.

#### Scenario: Two photographed pages

- **WHEN** a member photographs two pages and saves
- **THEN** one PDF with two pages is in the folder `Paperwork` of their Home, and only they can see it
- **AND** search finds it by a printed word after the server has read it

#### Scenario: What a phone hides in a photo

- **WHEN** a photo carries a place, a camera name, a small preview or a second picture after its end
- **THEN** none of them is in the PDF, and the PDF names no person or device

#### Scenario: A shared folder

- **WHEN** the member picks a shared folder
- **THEN** the dialog says who can see it before anything is saved

#### Scenario: No right to add

- **WHEN** a member without `edit` on a folder tries to add a letter there
- **THEN** the folder cannot be chosen, and the API answers 403 `urn:stube:problem:forbidden` with nothing stored

#### Scenario: No room for the folder

- **WHEN** making the folder `Paperwork` answers `insufficient-storage`
- **THEN** the dialog says that the folder could not be made and which storage is full, and keeps the letter

#### Scenario: A lost answer

- **WHEN** the connection breaks after the upload and the same request is sent again with the same `Idempotency-Key`
- **THEN** there is one file

#### Scenario: The camera is refused

- **WHEN** a person does not allow the camera
- **THEN** they can still pick pictures and files

### Requirement: Supplier, date and amount by hand

Files SHALL keep a supplier, a date and an amount with its currency for a file, each optional, and SHALL let everyone with `edit` on the file set, correct and remove them. REST and MCP SHALL return and store the same. The file itself SHALL NOT change.

#### Scenario: The same result everywhere

- **WHEN** a member saves "Stadtwerke", 2026-11-03 and 84.20 EUR through REST, and reads them through MCP
- **THEN** both show the same values, and the file's checksum is the same as before

#### Scenario: A viewer

- **WHEN** a member with `view` and without `edit` reads and then changes the values
- **THEN** they get the values, and the change is refused with 403 `urn:stube:problem:forbidden`

#### Scenario: An assistant

- **WHEN** an assistant without the standing permission saves or removes the values
- **THEN** the person is asked first, and nothing changes before they agree

#### Scenario: A guest of the household

- **WHEN** a guest was given the file
- **THEN** they read the values and find the file by them, cannot change them, and lose both when the access ends

#### Scenario: No access

- **WHEN** a member without `view` asks for, sets or removes the values
- **THEN** each answer is 404 `urn:stube:problem:not-found`, as for an unknown file

#### Scenario: A share link

- **WHEN** a person opens the file or its folder through a share link
- **THEN** no answer holds the values
- **AND** asking for them is refused with 403 `urn:stube:problem:forbidden`

#### Scenario: Two people correct at once

- **WHEN** a second person saves with an `ETag` from before the first person's change
- **THEN** the answer is 412 `urn:stube:problem:precondition-failed`, and the first person's values stay

#### Scenario: A repeated request

- **WHEN** a request to save the values is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned, and the version does not rise again
- **AND** a person who lost the access since does not get it

#### Scenario: A wrong value

- **WHEN** an amount has no currency or is not a whole number of its smallest unit, or the date does not exist
- **THEN** the answer is 400 `urn:stube:problem:validation`, names the field and does not repeat the value

#### Scenario: Nothing leaves with the change

- **WHEN** a member saves the values
- **THEN** no log line, event or activity holds them

#### Scenario: A mounted disk

- **WHEN** a member sets or removes the values of a file on a mounted disk
- **THEN** the answer is 403 `urn:stube:problem:files:read-only`, and nothing is stored

### Requirement: Paperwork is found by its values and its words

Search SHALL find a file by its supplier, date and amount, beside its name and text, for people who can view it. The values SHALL follow a correction.

#### Scenario: Find by amount

- **WHEN** a member searches for `84,20` or `84.20`
- **THEN** REST, `core_search`, the web and Hub return the bill

#### Scenario: Another member

- **WHEN** a member who cannot view the bill searches for its supplier
- **THEN** no result, sentence, facet or number hints at it

#### Scenario: Corrected

- **WHEN** the supplier is corrected
- **THEN** the old name no longer finds the file, unless it is in its text

### Requirement: All paperwork in one place

Files SHALL list the files with these values that the person can view, on the web and in Hub, with a filter by year, and in a browser or in Hub on iPhone and Android SHALL let them save the list as a CSV table, whose amounts are numbers in a spreadsheet of the page's language. In Hub on a Mac, or on an older Hub, it SHALL say where the table can be downloaded.

#### Scenario: Bills of a year

- **WHEN** a member opens **Paperwork** and picks 2026
- **THEN** they see supplier, date and amount of the paperwork of 2026 that they can view, from every folder
- **AND** `core_search` with the same facets returns the same files

#### Scenario: Save the table in Hub

- **WHEN** a member on an iPhone or Android opens **Paperwork** in Hub and selects **Download list**
- **THEN** the system save dialog offers the same table as a browser would download, named `Paperwork.csv` or `Paperwork <year>.csv`
- **AND** cancelling it leaves no file and says nothing, and a failure or a table over 1 MiB says so instead of stopping silently

#### Scenario: Add up the amounts in a German spreadsheet

- **WHEN** a member with a German page downloads the list and opens it in a spreadsheet with German settings
- **THEN** every amount is a number and every date a date, without a change in the import window

#### Scenario: Another member's letters

- **WHEN** another member has paperwork in their own Home
- **THEN** it is not in the list, the table or any number

#### Scenario: Remove from paperwork

- **WHEN** a member removes a file from paperwork
- **THEN** its values are gone, and the file and its words stay

### Requirement: Letters without details can be found

Search SHALL mark a file that is paperwork and has no sender, no date and no amount, for people who can view it, and SHALL drop the mark when one of the three is saved. Letters from before the update SHALL get it without anyone acting. That SHALL change no file, version or date, and SHALL send no event.

#### Scenario: One value is enough

- **WHEN** a member has a letter without values and one with only a sender, and asks for paperwork without details
- **THEN** REST and `core_search` return the first letter only
- **AND** it leaves the answer when its sender, date or amount is saved, and returns when they are cleared

#### Scenario: One letter after the other

- **WHEN** a member opens **Without details**, selects **Add details**, corrects a suggestion and selects **Save and next**
- **THEN** the next letter without details below it opens, and after the last one Files says "All done"
- **AND** nothing was saved that the member did not save, and closing with something typed asks first

#### Scenario: Nothing to describe

- **WHEN** every letter that the member can see has a sender, a date or an amount
- **THEN** the filter is not offered

#### Scenario: Another person's letter without details

- **WHEN** another member, a member whose share ended or somebody in another household asks
- **THEN** no result, facet or number hints at the letter

#### Scenario: A letter from before the update

- **WHEN** the server is updated and a household has a letter without values
- **THEN** the filter finds it with nobody acting
- **AND** the file, its dates and its version stay the same, and no event or activity is made

### Requirement: Suggestions are optional and local

Files SHALL suggest supplier, date and amount only from text that the household's server has read, SHALL use no other service, and SHALL save nothing until a person confirms. It SHALL suggest only while the file has none of these values, and only to people who may change them. It SHALL suggest nothing for a value that the text gives in two ways. Everything SHALL work without suggestions.

#### Scenario: A letter with two readings
- **WHEN** a letter holds an amount, a total or a date that can be read in two ways
- **THEN** that value is not suggested, and the others still are

#### Scenario: Confirm or correct

- **WHEN** a bill was read and a member opens the form
- **THEN** the suggestions are marked as such, and nothing is stored until the member saves

#### Scenario: Saved values win

- **WHEN** one of the values was saved before
- **THEN** nothing is suggested, and a field that was left empty stays empty

#### Scenario: Someone else's supplier

- **WHEN** only another member's private paperwork has a certain supplier
- **THEN** that supplier is not suggested from it

#### Scenario: No access

- **WHEN** a member without `view` asks for suggestions
- **THEN** the answer is 404 `urn:stube:problem:not-found`

#### Scenario: Only looking

- **WHEN** a member who may view the letter but not change it asks
- **THEN** the answer has no suggestion

#### Scenario: Reading is off

- **WHEN** the household turned **Read scans** off
- **THEN** a scanned letter has no suggestions, and the form works by hand

### Requirement: Office documents are found by their words

Files SHALL add the text of word-processor, spreadsheet and presentation files that its confined reader can read to their search documents, under the rules for PDFs.

#### Scenario: A contract

- **WHEN** a DOCX contains the word `Zaunpfosten`, and its owner and a member it is shared with search for it
- **THEN** both find it with the sentence around the word

#### Scenario: No access

- **WHEN** a member without `view` on the document searches for the word
- **THEN** the document is not returned, and nothing hints at it

#### Scenario: A hostile file

- **WHEN** a file unpacks to more than the limits of the reader
- **THEN** the reader is stopped, the file is found by its name, and the log holds nothing of its content

### Requirement: Letters stay the person's own files

A letter SHALL stay an ordinary file that opens without Stube, and the guide SHALL say who can read it.

#### Scenario: Take it out

- **WHEN** a member downloads a letter, copies its folder with sync or WebDAV, or downloads the list
- **THEN** they get the PDF as it was stored, and the values as a table

#### Scenario: Reading the guide

- **WHEN** a member reads about paperwork
- **THEN** the guide says that whoever runs the server can read these letters and their backups, and names **Private bills** for letters where that is not acceptable

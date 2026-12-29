# Spec Delta: files-notes

## ADDED Requirements

### Requirement: Read a note formatted

Files SHALL show a signed-in member a Markdown note of up to 1 MiB formatted, on the web and in Hub, with headings, lists, checkboxes, tables, quotes, code and links, and SHALL offer its source text. Nothing in a note SHALL run, change the page around it or load from another server.

#### Scenario: Read a recipe

- **WHEN** a member opens `Pancakes.md` on the web or in Hub
- **THEN** its headings, lists and checkboxes are shown as such, and **Source** shows the text as typed

#### Scenario: A misleading note

- **WHEN** a note holds a link with the words `https://bank.example` that leads to `evil.example`, and HTML that draws a dialog with a sign-in button
- **THEN** the link shows `evil.example` behind its words, and the HTML is text without any button, field or dialog

#### Scenario: A note that keeps the parser busy

- **WHEN** a note of 1 MiB is nested without end or holds more parts than the page can draw
- **THEN** its source is shown within seconds, and the window can be used meanwhile

#### Scenario: A harmful note

- **WHEN** a note holds a script, an HTML element with a handler, a `javascript:` link and a picture from the internet
- **THEN** nothing runs, the HTML and the link are shown as text, the picture is shown as a link and no request leaves for another server

#### Scenario: Denied

- **WHEN** a member without access opens the address of a note
- **THEN** the content route answers `404` `urn:stube:problem:not-found` and nothing of the note is shown

#### Scenario: A guest

- **WHEN** a guest opens a note through a view link
- **THEN** the share page shows its source text as before

### Requirement: Edit and share from the note

A note's page SHALL offer **Edit note** to people who may edit it and **Share** to people who may share it. Saving SHALL follow the rules for saving a note in place, also for a note shared without its folder.

#### Scenario: Correct a line while reading

- **WHEN** a member with edit access chooses Edit note, changes a line and saves
- **THEN** the note's page shows the new text and the earlier one is among its versions

#### Scenario: Share a list with a partner

- **WHEN** the owner chooses Share, picks a household member and Can edit
- **THEN** that member finds the note in Notes and can edit it, and after the access is removed both reading and saving answer `404` `urn:stube:problem:not-found`

#### Scenario: Two people edit a note shared on its own

- **WHEN** someone else saved the note first and the member cannot see its folder
- **THEN** the save answers `412` `urn:stube:problem:precondition-failed`, nothing is overwritten, the draft stays and Files offers a copy in the member's own Notes folder

#### Scenario: View only

- **WHEN** a member may only view the note
- **THEN** the page offers no Edit note, and a save sent anyway answers `403` `urn:stube:problem:forbidden` and changes nothing

### Requirement: All notes in one place

Files SHALL list every managed Markdown note the member can view, from their Home, shared folders and notes shared with them, newest change first, with the place of each. The same list SHALL be available through REST and MCP for the same person.

#### Scenario: Find a note without knowing its folder

- **WHEN** a member opens Notes on the web, in Hub, or asks an assistant for their notes
- **THEN** all three name the same notes in the same order, and each opens the note

#### Scenario: Another member's private note

- **WHEN** another member keeps a note in their Home without sharing it
- **THEN** it is in none of the three answers, and neither its name nor a count hints at it

#### Scenario: Access ended

- **WHEN** a shared note is taken back or moved to the trash
- **THEN** it leaves the list, and an old address answers `404` `urn:stube:problem:not-found`

#### Scenario: Notes written before the update

- **WHEN** the household had notes before this change was installed
- **THEN** they appear in the list without anyone starting a rebuild, and search keeps answering meanwhile

### Requirement: Search in notes

Notes SHALL search names and words of notes only, with the rules of Files search.

#### Scenario: Look for an ingredient

- **WHEN** a member types `buckwheat` in Notes
- **THEN** only notes with that word are listed, with the text found, while a PDF with the word is not
- **AND** the same `q` and `media` through REST and the same query through `core_search` find the same notes

#### Scenario: Denied

- **WHEN** the only note with the word is one the member cannot view
- **THEN** the result is empty in the same way as for a word nobody wrote

### Requirement: Notes from Hub's Home

Hub SHALL offer Notes on its Home page when Files is on for the household and the member may use it, and SHALL open the list of notes inside Hub.

#### Scenario: One tap on the phone

- **WHEN** a member taps Notes on Home
- **THEN** Files opens on the list of notes, and Back returns to Home

#### Scenario: Files is off or not allowed

- **WHEN** Files is off for the household or the member's account may not read it
- **THEN** Home shows no Notes

### Requirement: Start a note in one step

**New note** in Notes SHALL open an empty note without asking for a folder or a name, SHALL say where it will be saved and who can see it, and SHALL create it in a folder **Notes** in the member's Home unless they choose another folder. The name SHALL come from the first line with text.

#### Scenario: Write down a list

- **WHEN** a member chooses New note, types `# Shopping` and a list, and creates it
- **THEN** `Shopping.md` is in Notes in their Home, visible to nobody else, and the folder was created if it was missing

#### Scenario: The name is taken

- **WHEN** `Shopping.md` exists there
- **THEN** both are kept, and Files tells the new name
- **AND** a retry with the same `Idempotency-Key` creates no third file

#### Scenario: A folder that takes no notes

- **WHEN** the member picks a folder they lost access to meanwhile
- **THEN** the create answers `404` `urn:stube:problem:not-found`, no file is made and the text stays

### Requirement: Tick a checkbox while reading

A member who may edit a note SHALL be able to tick and clear its checkboxes on its page. The save SHALL change only that sign, only for the version that was read, and never overwrite another change or create another file.

#### Scenario: In the shop

- **WHEN** a member taps `Milk` in a shared list
- **THEN** only the sign in that line changes in the file, and the other member sees it ticked when the note is read again

#### Scenario: Someone added a line meanwhile

- **WHEN** the save answers `412` `urn:stube:problem:precondition-failed` and the line is still there exactly once
- **THEN** Files ticks it in the newer text, and the added line stays

#### Scenario: The line is gone

- **WHEN** the line was removed or appears twice in the newer text
- **THEN** nothing is written, and Files shows the newer text and says that the note changed

#### Scenario: Not allowed or offline

- **WHEN** the member may only view the note, lost access, or has no connection
- **THEN** the checkbox cannot be ticked or goes back, Files says why, and the note is unchanged
- **AND** the save answers `403` `urn:stube:problem:forbidden` for a viewer and `404` `urn:stube:problem:not-found` without access

#### Scenario: A lost answer

- **WHEN** a tick was saved, its answer was lost and it is sent again with the same `Idempotency-Key`
- **THEN** no second version is made

### Requirement: Leaving a note saves it

Closing the editor or leaving the app SHALL save a changed note in place and create a new note that has text, under the same checks and conflict rules as saving by hand. Text that could not be saved SHALL stay as a draft.

#### Scenario: Put the phone away

- **WHEN** a member edits a note and closes it without choosing Save note
- **THEN** the change is saved as one version

#### Scenario: Nothing written

- **WHEN** a member opens New note and closes it, or closes an unchanged note
- **THEN** no file and no version is made

#### Scenario: Refused or offline

- **WHEN** the save answers `403` `urn:stube:problem:forbidden`, `404` `urn:stube:problem:not-found` or `507` `urn:stube:problem:insufficient-storage`, or does not reach the server
- **THEN** nothing is overwritten, the draft stays while the window is open and Files says that it is not saved

#### Scenario: Someone else changed it

- **WHEN** another person saved the note meanwhile
- **THEN** both texts are kept as when saving by hand, and Files says so

### Requirement: Pictures and notes beside a note

A formatted note SHALL show pictures and open notes that it names by a relative address, when the member can view them.

#### Scenario: A map beside the directions

- **WHEN** `Directions.md` names `images/map.png` in the folder beside it
- **THEN** the map is shown in the note, and a link to `packing.md` opens that note

#### Scenario: Not visible or not there

- **WHEN** the named file does not exist, is in a folder the member cannot view, or the address leads above what they can see
- **THEN** the description is shown, in the same way for all three, and no name or size of a hidden file is given

### Requirement: Write without knowing the signs

The note editor SHALL offer buttons for a heading, a list, a checkbox, bold text and a link, SHALL continue a list on Enter, and SHALL show the formatted result on request. It SHALL change no text the member did not touch.

#### Scenario: Make a checklist

- **WHEN** a member chooses Checkbox, types `Tent`, presses Enter and types `Stove`
- **THEN** the note holds two checkboxes, and every other line is as it was

#### Scenario: Keyboard and screen reader

- **WHEN** a member uses the buttons with a keyboard or a screen reader
- **THEN** each has a name, and the cursor returns to the text

### Requirement: Move notes in and out as files

A folder of Markdown notes with folders and pictures SHALL keep names, order of folders, dates and bytes when it is uploaded, and again when it is downloaded.

#### Scenario: Leave another service

- **WHEN** a member uploads the unpacked Markdown export of another service with folders and pictures
- **THEN** its notes are in Notes with their dates, and pictures with relative addresses are shown in them

#### Scenario: Take them out

- **WHEN** the member downloads that folder as a ZIP
- **THEN** every note and picture is byte-identical to the uploaded one, and links between them work in another Markdown app

#### Scenario: A folder that is not theirs

- **WHEN** a member without access uploads into the folder or downloads it
- **THEN** the answer is `404` `urn:stube:problem:not-found`, and nothing is written or handed out

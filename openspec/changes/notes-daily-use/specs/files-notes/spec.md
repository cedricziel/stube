# Spec Delta: files-notes

## ADDED Requirements

### Requirement: Read a note formatted

Files SHALL show a Markdown note of up to 1 MiB formatted, on the web, in Hub and to a guest of a view link, with headings, lists, checkboxes, tables, quotes, code and links, and SHALL offer its source text. Nothing in a note SHALL run, change the page around it or load from another server.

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
- **THEN** the share page shows it formatted, with **Source** for the text as typed, and offers nothing in it to tick or change
- **AND** no picture and nothing else the note names is loaded; a picture is its words, or a link to its address when it is on the internet

#### Scenario: A guest follows a link to another note

- **WHEN** a note in a shared folder links to a file beside it, to one in another folder of the shared folder, to one outside the shared folder and to one that does not exist
- **THEN** the first two open on the share page, with the way back to their folder, and the other two are plain text that does not say which of them exists
- **AND** in a note shared on its own every link to another file is plain text

#### Scenario: A guest opens a note with very many links

- **WHEN** a guest opens a note whose links need more than 100 requests to look up, or the server answers one of them with 429
- **THEN** the page asks for no further link, the links it found work, and the others are plain text

### Requirement: Edit and share from the note

A note's page SHALL let people who may edit it write in it directly, and SHALL offer **Share** to people who may share it. Saving SHALL follow the requirement *Save while writing*, also for a note shared without its folder. A download SHALL hold what was typed before it, or Files SHALL say that it does not.

#### Scenario: Correct a line while reading

- **WHEN** a member with edit access changes a line in the note's page and stops
- **THEN** the page says **Saved**, the file holds the new text and the earlier one is among its versions

#### Scenario: The editor cannot be loaded

- **WHEN** the editor does not load
- **THEN** the note can still be read and its checkboxes ticked

#### Scenario: Share a list with a partner

- **WHEN** the owner chooses Share, picks a household member and Can edit
- **THEN** that member finds the note under Shared with me and can edit it, and after the access is removed both reading and saving answer `404` `urn:stube:problem:not-found`

#### Scenario: Two people edit a note shared on its own

- **WHEN** someone else changed the same place first and the member cannot see its folder
- **THEN** the save answers `412` `urn:stube:problem:precondition-failed`, nothing is overwritten, the text stays and Files offers a copy in the member's own Notes folder

#### Scenario: View only

- **WHEN** a member may only view the note
- **THEN** the page only shows the note, and a save sent anyway answers `403` `urn:stube:problem:forbidden` and changes nothing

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

#### Scenario: Leaving with text that was refused

- **WHEN** that save is refused or unanswered while the member goes to another page, closes the preview or closes the window
- **THEN** the page stays and Files asks, names the reason, and the text goes only after **Leave without saving**

#### Scenario: Someone else changed it

- **WHEN** another person saved the note meanwhile
- **THEN** both texts are kept as when saving by hand, and Files says so

### Requirement: Save while writing

Notes, and the page of a Markdown file in Files, SHALL save a changed note by itself after a short pause in typing, at least every 30 seconds while the person writes without a pause, and when they leave it. It SHALL send one save of a note at a time, always for the version that was read, and SHALL say whether the text is saved. Every save SHALL stay a version. Text that did not reach the server SHALL stay with the person, and SHALL be sent again without being asked once the server answers.

#### Scenario: Write and pause

- **WHEN** a member types into a note and stops
- **THEN** Notes shows **Saving…** and then **Saved**, the file holds the text, and one version was added

#### Scenario: Write without a pause

- **WHEN** a member types for a minute without stopping
- **THEN** the text is saved at least every 30 seconds, and no second save of the note starts before the first is answered

#### Scenario: Back as it was

- **WHEN** a member takes back everything they typed before it was saved
- **THEN** no version is made

#### Scenario: Taken back while a save is on its way or unanswered

- **WHEN** a member takes back a change while its save is on its way or unanswered
- **THEN** the note ends with the text taken back, changes others made stay, no separate note is made for it, the saves already made stay as versions, and a copy already made before the undo remains. An unanswered save is sent again before the undo, so a save that never arrived can add two versions. An undo without an answer or space is tried again by itself. A definitive refusal of the replay retires that lost attempt before the undo is kept or dropped; the refused attempt itself is never retried. If the first save reached the file and Notes could not confirm it because the read failed or another edit intervened, the withdrawn words already in the file may remain or be joined into a later save like another writer's change. An uncertain answer keeps the replay for retry. After a refused replay Notes reads once for the exact old bytes and version; only that observed version can be the base for the kept undo. If the read fails or the note moved on, no unseen version is adopted and an equal-base undo is not reported as saved. If the undo is refused while Notes stays open, also after switching notes, Notes names the reason once, drops its draft and its copy on the device, and shows the file as it is. A reload does not send it again. When the refusal comes as the window closes, whether or not the note is still open, the undo is kept and the first close is blocked. Notes says that a note could not be saved. The page does not try the undo again by itself, also not when the page is hidden. Leaving for another note tries once more. The person can choose Save note or type more. Closing again leaves without another try, but the text stays on the device for the next open, or for rescue if the note is gone or cannot be read. Only when the browser has no storage is the text lost. If the note is reopened while the refusal remains, the page tries once more, names the reason once, drops the undo and its copy on the device, and a later reload does not send it again. A retained close undo stays on the device even when its text equals the base, without the retired attempt.

#### Scenario: No connection

- **WHEN** a save gets no answer
- **THEN** Notes shows **Not saved: no connection**, the person goes on writing, and the newest text is saved once the server answers again, without a second file

#### Scenario: Refused while writing

- **WHEN** a save answers `403` `urn:stube:problem:forbidden` or `404` `urn:stube:problem:not-found`
- **THEN** Notes names the reason once, keeps the text, and tries again only when the person asks or leaves, except a refused undo, see above

#### Scenario: No space while writing

- **WHEN** a save answers `507` `urn:stube:problem:insufficient-storage`
- **THEN** Notes names the reason and keeps the text, tries again with the next pause in typing and at least every 30 seconds, and shows **Saved** once there is space, without a second file

#### Scenario: Someone else wrote meanwhile

- **WHEN** another person saved the note since it was read, and both changed the same or neighbouring lines, or the same table, code block or properties
- **THEN** their text stays, the member's text goes into one separate note beside it, and writing goes on there

#### Scenario: Different lines

- **WHEN** another person saved the note since it was read, and at least one unchanged line lies between what each of them changed
- **THEN** the note holds the changes of both, the member's cursor and undo stay with what they typed, Notes says that changes were added, and no separate note is made

#### Scenario: The note keeps moving

- **WHEN** the note changes again each time before the joined text is saved
- **THEN** Notes joins it again a few times, and then keeps the member's text in one separate note

#### Scenario: Name a new note

- **WHEN** a member starts a note and is still in its first line
- **THEN** no file is made until they leave that line or the note, and the file is named after that line and keeps its name when the line changes later

### Requirement: Versions as sittings

Files SHALL keep every save of a note as a version and SHALL list them as sittings: the saves of one person with less than 30 minutes between them are one line with the time it began, the time it ended, the person and the number of saves. A line SHALL open to its single saves. The list of versions SHALL also say when and by whom the present text was saved, over REST and MCP. A sitting SHALL never be shown with a wrong time or number because a part of it is on another page.

#### Scenario: An evening of writing

- **WHEN** a member wrote from 10:40 to 11:05 with pauses of less than 30 minutes and opens **Details**
- **THEN** **Versions** has one line for it, such as "Today, 10:40 – 11:05, Anna · 60 saves", and it opens to the 60 saves

#### Scenario: Back to a sitting

- **WHEN** a member chooses **Restore** on the line of an earlier sitting
- **THEN** the note holds the last text of that sitting, and the text it held before is a version

#### Scenario: Back to before it

- **WHEN** a member opens the line of a sitting
- **THEN** the save from before the sitting is its last entry and can be restored

#### Scenario: Two people in turn

- **WHEN** two members save a note in turn within 30 minutes
- **THEN** each change of the person begins a line of its own

#### Scenario: More than one page

- **WHEN** a sitting goes on in a page of versions that is not read yet
- **THEN** Files reads on or leaves the line out until its beginning is known

#### Scenario: No access

- **WHEN** a person who may not see the history of a note asks for its versions
- **THEN** the answer is `404` `urn:stube:problem:not-found`, and it says nothing about the present text either

### Requirement: Write in the finished text

Notes SHALL show a note to a person who may change it as one page to write in, where headings, bold and italic text, lists, checkboxes, links and code look finished and their Markdown signs show only where the cursor or the selection is. The note SHALL stay the Markdown it is: nothing the person did not touch SHALL change by a single byte. Nothing in a note SHALL run or load while it is written.

#### Scenario: Correct a word

- **WHEN** a member opens a note, clicks into a bold word and types
- **THEN** the signs of that word show while the cursor is in it, everything else looks finished, and only that word differs in the file

#### Scenario: Only looking

- **WHEN** a member opens a note with mixed line ends and unknown syntax, moves the cursor through it, types and takes everything back
- **THEN** the text has the bytes it had before, and no version is made

#### Scenario: Make a checklist

- **WHEN** a member types `- [ ] Tent`, presses Enter and types `Stove`
- **THEN** the note holds two checkboxes, and every other line is as it was

#### Scenario: A link that names another address

- **WHEN** a note holds a link with the words `https://bank.example` that leads to `evil.example`
- **THEN** `evil.example` stands behind the words, and Ctrl or Cmd with a click opens nothing before **Open evil.example** was shown

#### Scenario: Write in a table

- **WHEN** a member types into an empty cell of a table and presses Tab
- **THEN** the cursor is in the next cell, the columns stay under each other, and only that cell differs in the file

#### Scenario: Insert with a word

- **WHEN** a member types `/table` on an empty line and presses Enter
- **THEN** a table stands there with the cursor in its first cell, and one undo takes it away

#### Scenario: Two names

- **WHEN** a note called `Weekend` begins with the heading `Weekend at the lake`
- **THEN** the heading is the title of the page, the header shows `Weekend` with its folders, and the file keeps its name until the member chooses **Name the file "Weekend at the lake"**

#### Scenario: No heading

- **WHEN** a member opens, copies or saves a note that does not begin with a heading
- **THEN** its file name stands above the text as the title, and is not in what is copied or saved

#### Scenario: Only the Markdown

- **WHEN** a member chooses **Show Markdown**
- **THEN** the whole note shows as typed, and can be changed there

#### Scenario: Keyboard and screen reader

- **WHEN** a member uses the note with a keyboard or a screen reader
- **THEN** the note is a named text field, each checkbox is named after its item and can be reached and changed, and undo takes back every kind of change

#### Scenario: View only

- **WHEN** a member may only read the notebook
- **THEN** the note is shown formatted and cannot be changed, a click follows a link, and a save sent anyway answers `403` `urn:stube:problem:forbidden`

### Requirement: Move notes in and out as files

A folder of Markdown notes with folders and pictures SHALL keep names, order of folders, dates and bytes when it is uploaded, and again when it is downloaded.

#### Scenario: Leave another service

- **WHEN** a member uploads the unpacked Markdown export of another service with folders and pictures
- **THEN** its notes are in that folder with their dates

#### Scenario: Take them out

- **WHEN** the member downloads that folder as a ZIP
- **THEN** every note and picture is byte-identical to the uploaded one, and links between them work in another Markdown app

#### Scenario: A browser that can write into a folder

- **WHEN** the member opens the details of that folder in such a browser
- **THEN** **Export folder…** comes first and **Download ZIP** below it, and the ZIP keeps the date of each file

#### Scenario: A name that is taken

- **WHEN** the member uploads a note whose name differs from one in the folder at most in case or in how its letters are encoded
- **THEN** no file is overwritten, and the new one gets a number

#### Scenario: An upload that stopped halfway

- **WHEN** the member uploads the same folder to the same place again
- **THEN** every file is there once, only the bytes of missing files are sent, and Files says how many were added and how many were already there

#### Scenario: What a second upload must not tell

- **WHEN** a member who may add to the folder asks with a name and a hash, and the file is hidden from them, holds other bytes, is in the trash or does not exist
- **THEN** the answer is the same `404` `urn:stube:problem:not-found` each time, and with the bytes sent a hidden name is a taken one

#### Scenario: Settings of the other app

- **WHEN** the export has a folder whose name starts with a dot
- **THEN** it is kept and is in the ZIP, and Notes does not list it

#### Scenario: A folder that is not theirs

- **WHEN** a member without access uploads into the folder or downloads it
- **THEN** the answer is `404` `urn:stube:problem:not-found`, and nothing is written or handed out

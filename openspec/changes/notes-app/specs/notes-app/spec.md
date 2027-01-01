# Spec Delta: notes-app

## ADDED Requirements

### Requirement: Notes is an app of its own

Notes SHALL have its own icon on the web desktop and in Hub whenever Files is on for the household. Reading and editing Markdown in Files SHALL stay.

#### Scenario: Open Notes

- **WHEN** a member opens Notes on the web or in Hub
- **THEN** their notebooks, the folders and notes of the open one and the open note are shown, side by side on a wide window and one after the other on a phone

#### Scenario: Files is off

- **WHEN** the household turned Files off
- **THEN** neither the web nor Hub shows Notes

### Requirement: Notebooks

A member SHALL have any number of notebooks. A notebook SHALL be an ordinary folder in Files, and its people SHALL be the people of that folder. The same notebooks SHALL be answered through REST and MCP for the same person.

#### Scenario: The first visit

- **WHEN** a member without a notebook of their own opens Notes
- **THEN** the folder `Notes` in their Home is their notebook, and nobody else can view it unless their Home was already shared
- **AND** opening Notes in two windows at once makes no second folder
- **AND** the app asks for it with a `POST`, and listing notebooks makes nothing

#### Scenario: An existing folder

- **WHEN** a member who may edit a folder makes it a notebook
- **THEN** its notes are in Notes at once, and no file in it changed

#### Scenario: Share one of two

- **WHEN** the owner of two notebooks shares one with a chosen member
- **THEN** that member sees only the shared one, in Notes, in search, through REST and through MCP

#### Scenario: Access ends

- **WHEN** the owner takes the access back
- **THEN** the notebook leaves the other member's list, and its address answers `404` `urn:stube:problem:not-found`

#### Scenario: Not allowed

- **WHEN** a member who may only view a folder makes it a notebook, or takes it out of Notes
- **THEN** the answer is `403` `urn:stube:problem:forbidden`, and for a folder they cannot view `404` `urn:stube:problem:not-found`

#### Scenario: A repeated request

- **WHEN** the request to make a notebook is sent again with the same `Idempotency-Key`
- **THEN** the first answer is given again and there is one folder

#### Scenario: Take a notebook out of Notes

- **WHEN** a member who may edit it removes a notebook
- **THEN** it leaves Notes, and the folder and every file stay in Files

### Requirement: Find and open notes

Notes SHALL list all folders and Markdown notes of a notebook, SHALL open a note by typing part of its name or words of its text, and SHALL leave out names that start with a dot with everything below them.

#### Scenario: Open by name

- **WHEN** a member presses Mod+O and types `pack`
- **THEN** `Packing list` is offered while they type, and Enter opens it

#### Scenario: Large text

- **WHEN** a member whose text is twice the usual size opens Notes on a phone
- **THEN** each row of the list has room around its name, and a long word in a note's title breaks with a hyphen where the language allows it

#### Scenario: Large text beside the folders

- **WHEN** a member whose text is twice the usual size opens a note in a window less than 1,120 pixels wide
- **THEN** the note has the window alone with a way back to the folders, as in a window of less than 560 pixels with text of the usual size

#### Scenario: Open by a word in the text

- **WHEN** a member types `yeast`, which only the text of `Bread` holds, and typing rests
- **THEN** `Bread` is offered under **In the text** with the words around it, below the notes whose name matches, and the arrow keys and Enter reach it
- **AND** a note that matches by name and by text is offered once, by its name

#### Scenario: The text search fails or saw too much

- **WHEN** the text search fails
- **THEN** the notes found by name stay, and the box says so and offers to try again
- **WHEN** the server says that it did not look at every match
- **THEN** the box says that there may be more and to add a word, and never that nothing was found

#### Scenario: Another person's private notebook

- **WHEN** a member who sees only one of two notebooks searches for a word that both hold, the private one in more than 200 notes
- **THEN** they are offered only the notes of the shared one, without a word about others, and a search in the private one answers `404`

#### Scenario: The list agrees with each item

- **WHEN** a notebook holds a deeper note with a share of its own, a note trashed before the notebook was shared, a note below a trashed folder and a nested notebook
- **THEN** the list holds exactly the folders and notes that the same person gets when asking for each one alone

#### Scenario: In the trash

- **WHEN** a note, or any folder above it, is in the trash
- **THEN** no list, count, link, tag, picture or suggestion shows it, and a rename does not change it
- **AND** a notebook that is itself in the trash or below a trashed folder is not listed

#### Scenario: Settings of another program

- **WHEN** a folder holds `.settings/theme.json` and `.trash/Old.md`
- **THEN** neither is listed, suggested or indexed, and both stay unchanged in the folder

#### Scenario: Denied

- **WHEN** a member without access asks for the notes of a notebook
- **THEN** REST and MCP both answer `404` `urn:stube:problem:not-found`

### Requirement: Start a note in one step

**New note** SHALL open an empty note at once in the open notebook, SHALL say who can see it, and SHALL take its name from the first line with text.

#### Scenario: Write down a list

- **WHEN** a member chooses New note, types `# Shopping` and a list, and leaves the note
- **THEN** `Shopping.md` is in the notebook with that text

#### Scenario: The name is taken

- **WHEN** `Shopping.md` exists there
- **THEN** both are kept and Notes shows the new name
- **AND** a retry with the same `Idempotency-Key` makes no third file

#### Scenario: Nothing written

- **WHEN** the member leaves the empty note
- **THEN** no file is made

#### Scenario: Refused

- **WHEN** the member lost access to the notebook meanwhile
- **THEN** the create answers `404` `urn:stube:problem:not-found`, no file is made and the text stays in the window

### Requirement: Links between notes

Notes SHALL turn `[[name]]`, `[[name#heading]]` and `[[name|text]]` into links to notes of the same notebook that the reader may view, and SHALL suggest names after `[[`. An ordinary link with a relative address SHALL open the file it names in the notebook, by the same rule as a rename and a move, when the reader may view it. A link with a scheme that is not for the web, mail or a phone number SHALL never open.

#### Scenario: Follow a link

- **WHEN** a member opens `[[Packing list#Shoes]]`
- **THEN** the note `Packing list` opens at the heading `Shoes`

#### Scenario: No such note

- **WHEN** no note of that name exists, or the reader may not view it
- **THEN** the words look the same in both cases, and nothing says which it is

#### Scenario: Suggestions

- **WHEN** a member types `[[pa`
- **THEN** only notes of this notebook are suggested, and Enter puts the chosen name in

#### Scenario: Follow an ordinary link

- **WHEN** a member opens `[the list](../Trips/Packing%20list.md#Shoes)`
- **THEN** the note `Packing list` in `Trips` opens at the heading `Shoes`, and what they typed before is saved

#### Scenario: Another file of the notebook

- **WHEN** a member opens `[the plan](Trips/Plan.pdf)`
- **THEN** the file opens in Files

#### Scenario: An ordinary link that leads nowhere

- **WHEN** the address leads out of the notebook, or names a file that is missing or that the reader may not view
- **THEN** nothing opens and no note is started, and a message says so with the same words for a missing and a hidden file

#### Scenario: Inside code

- **WHEN** a note holds `[[name]]` inside code
- **THEN** it stays text and is no link in any answer

### Requirement: Linked from

A note SHALL name the notes that link to it, as far as the reader may view them. REST and MCP SHALL answer the same.

#### Scenario: What links here

- **WHEN** `Trip` holds `[[Packing list]]` and a member opens `Packing list`
- **THEN** `Trip` is named under Linked from

#### Scenario: A private note links to a shared one

- **WHEN** a note that the reader may not view links to the note they read
- **THEN** it is not named, and no number or other sign tells that it exists

#### Scenario: Denied

- **WHEN** a member without access asks for the links of a note
- **THEN** REST and MCP both answer `404` `urn:stube:problem:not-found`

### Requirement: Tags

Notes SHALL list the tags of a notebook with the number of notes that have them, and the notes of a tag, counting only notes the reader may view.

#### Scenario: A tag

- **WHEN** two notes of a notebook hold `#garden`
- **THEN** the tag is listed with 2, and choosing it lists both

#### Scenario: Denied

- **WHEN** a member without access asks for the tags of a notebook
- **THEN** REST and MCP both answer `404` `urn:stube:problem:not-found`

### Requirement: Pictures in a note

A note SHALL show a picture it names with `![[name]]` or by a relative address when the reader may view it. Nothing SHALL be loaded from the internet.

#### Scenario: A picture

- **WHEN** a note holds `![[map.png]]` and the picture is in the notebook
- **THEN** the picture is shown in the note when it comes into view

#### Scenario: Not visible or not there

- **WHEN** the picture does not exist or the reader may not view it
- **THEN** its name is shown, in the same way for both

#### Scenario: A photo few browsers can draw

- **WHEN** a note names a HEIC picture of the notebook
- **THEN** the note shows the preview the server makes of it

### Requirement: Add a picture to a note

A person who may edit a note SHALL be able to add pictures to it by pasting, dropping or choosing them. A picture SHALL go into the folder of the note through the resumable uploads of Files, and SHALL never replace a file. The note SHALL get its link only once the file is there.

#### Scenario: A pasted screenshot

- **WHEN** a member pastes a screenshot without a name into the note Garden
- **THEN** its place in the note shows at once that it is uploading, then the picture, and the file is named after the note and the date

#### Scenario: An upload fails

- **WHEN** the server refuses a picture or the connection ends for good
- **THEN** the note says why at that place, offers to remove it, and to try again unless that cannot help, and keeps the text around it

#### Scenario: The note is left meanwhile

- **WHEN** the member opens another note before the upload has ended
- **THEN** the text is saved as always, and the link is added to the note once the picture is there, beside what anybody else changed

#### Scenario: Several, and other files

- **WHEN** the member adds several pictures and a PDF
- **THEN** the pictures keep their order, and the member is told that the PDF was left out

#### Scenario: Denied

- **WHEN** a person who may only view the notebook opens the note
- **THEN** it offers no way to add a picture, and the server answers `403` to one whose right ended meanwhile

### Requirement: A note for today

Notes SHALL open the note for the person's local date with one action, and SHALL make it when something is first written in it.

#### Scenario: Twice on one day

- **WHEN** a member chooses Today, writes a line, and chooses Today again
- **THEN** the same note opens, and there is one file for the day

#### Scenario: Refused

- **WHEN** the member may only view the notebook
- **THEN** Today opens an existing note for the day and offers to write none

### Requirement: Delete a note and take it back

A person who may edit a note SHALL be able to delete it in Notes. The note SHALL go to the trash of Files with everything typed in it and with its versions. Notes SHALL offer to undo that in the same window, in every app that shows Notes, until the person closes the offer, deletes another note or leaves. Links to the note SHALL stay as they are written.

#### Scenario: Delete and undo

- **WHEN** a member types a line into the note Garden, deletes it at once and chooses Undo
- **THEN** Garden is open again in its folder with that line, and the links to it work as before

#### Scenario: Read before restoring

- **WHEN** a member selects **Show** beside a version
- **THEN** its text shows, and nothing changes until they select **Restore**

#### Scenario: A version that is not shown

- **WHEN** a person asks for the text of a version that the list does not show them, or that never was
- **THEN** both are answered `404` through REST and MCP

#### Scenario: Not saved

- **WHEN** the text typed last cannot be saved, or a picture is not in the note yet
- **THEN** the note is not deleted, and the member is told why

#### Scenario: The place has changed

- **WHEN** another note has the name by the time of Undo, or the folder is gone
- **THEN** nothing is written over, and the member is told the new name, or to look for the note in Files

#### Scenario: Denied

- **WHEN** a person who may only view the notebook opens the note
- **THEN** it offers no way to delete it, and the server answers `403` to one whose right ended meanwhile

### Requirement: Earlier versions in Notes

A person who may see the versions of a note in Files SHALL be able to see and restore them in Notes, on the web and in Hub. Notes SHALL show the same list as Files and SHALL save everything typed before it opens the list, so that a restore loses no text. A person SHALL be able to read the text of a version before restoring it, through REST, MCP and the list, and only of the versions that the list shows them.

#### Scenario: Back to an earlier text

- **WHEN** a member types a line into Garden, opens **Versions** at once and restores the version from yesterday
- **THEN** the page shows the text from yesterday, and the text with that line is among the versions

#### Scenario: Not saved

- **WHEN** the text typed last cannot be saved
- **THEN** the list does not open, and the page says that the text is not saved

#### Scenario: Somebody else saved meanwhile

- **WHEN** another member saves the note while the list is open, and the first restores a version
- **THEN** nothing changes, and the member is asked to load the list again

#### Scenario: No access to the history

- **WHEN** a person who may edit the note may not see its versions, or the note is gone
- **THEN** Notes says in the same words for both that there are no versions to see

### Requirement: Renaming keeps links working

Renaming a note in Notes SHALL change the links to it in the notes of the notebook that the person may edit, and nothing else in them, when the person may view the whole notebook. Otherwise it SHALL rename only the file. REST and MCP SHALL do the same.

#### Scenario: Rename

- **WHEN** a member renames `Packing list` to `What to pack` and `Trip` holds `[[Packing list#Shoes|shoes]]`
- **THEN** `Trip` holds `[[What to pack#Shoes|shoes]]`, every other byte is as it was, and the earlier text is among its versions

#### Scenario: Ordinary links

- **WHEN** a member renames `Recipes/Bread.md` to `Rye bread` and `Trip` holds `[the recipe](Recipes/Bread.md#oven "Bake")`
- **THEN** `Trip` holds `[the recipe](Recipes/Rye%20bread.md#oven "Bake")`, and a link to `Bread.md` in another folder is unchanged

#### Scenario: Right after the update

- **WHEN** the background job has not read a note again since the update that brought ordinary links
- **THEN** a rename changes its `[[links]]` as before, leaves its ordinary links as they are, and does not count them
- **AND** the job goes on where it stopped after a restart, and keeps nobody waiting

#### Scenario: Notes of others

- **WHEN** another member's note in the shared notebook links to it and the person may only view that note
- **THEN** the note stays unchanged, and the answer says that one note was not changed

#### Scenario: Only single notes

- **WHEN** a person who may edit the note, but may not view the whole notebook, renames it, or the note is in no notebook
- **THEN** only the file is renamed, no other note changes, and the answer says that links were not checked, in the same words for both cases
- **AND** it does not say whether a link to the note exists

#### Scenario: Too many links

- **WHEN** more than 200 notes that the person may edit link to the note
- **THEN** the answer is `409` `urn:stube:problem:files:too-many-links` with their number, and neither the note nor any link changes
- **AND** the question before the rename gives the number and says that links to the old name stop working when only the note is renamed
- **AND** when the person chooses that (`change_links` false), only the note is renamed

#### Scenario: A rename that is cut off

- **WHEN** the request ends before the rename is done
- **THEN** the note, the other notes and their versions are as before, and the same request sent again renames once

#### Scenario: An assistant renames

- **WHEN** an app without a standing approval calls `files_rename_note`
- **THEN** the person is asked first, and nothing changes until they agree
- **AND** the question says whether the links to the note change too or stop working

#### Scenario: Denied

- **WHEN** a member who may only view the note renames it
- **THEN** the answer is `403` `urn:stube:problem:forbidden`, and without access `404` `urn:stube:problem:not-found`, and no file changes

#### Scenario: A repeated request

- **WHEN** the rename is sent again with the same `Idempotency-Key`
- **THEN** the first answer is given again and no further version is made

### Requirement: Moving a note keeps links working

A person SHALL be able to move a note to another folder of its notebook in Notes. When the person may view the whole notebook, every link in the notes they may edit, and every link and relative address in the moved note, SHALL lead to the same note or file as before, and nothing else in those notes SHALL change. Otherwise only the file SHALL be moved. Each changed note SHALL keep its earlier version. REST and MCP SHALL do the same.

#### Scenario: A link that names the folder

- **WHEN** `Bread` moves from `Recipes` to `Baking`, and `Trip` holds `[[Recipes/Bread#Oven|bake]]`, `[[Bread]]` and `[x](Recipes/Bread.md)`
- **THEN** `Trip` holds `[[Baking/Bread#Oven|bake]]`, `[[Bread]]` and `[x](Baking/Bread.md)`, every other byte is as it was, and the earlier text is among its versions

#### Scenario: Another note would be nearer

- **WHEN** after the move `[[Bread]]` in a note would lead to another note called Bread
- **THEN** that link gets the folder of the moved note, and still leads to it

#### Scenario: The moved note would be nearer

- **WHEN** `[[Bread]]` in a note of `Baking` leads to `Cakes/Bread`, and another Bread moves into `Baking`
- **THEN** that link becomes `[[Cakes/Bread]]`

#### Scenario: Links and pictures in the moved note

- **WHEN** the moved note holds `![x](Map.png)`, `[y](Yeast.md)`, `![[Map.png]]` and `[z](https://example.org)`, and `Map.png` and `Yeast.md` are in `Recipes`
- **THEN** it holds `![x](../Recipes/Map.png)`, `[y](../Recipes/Yeast.md)`, `![[Map.png]]` and `[z](https://example.org)`, the picture shows, and both files are where they were

#### Scenario: No folder to name

- **WHEN** a link would need the folder of a note that is directly in the notebook
- **THEN** the link stays as written, and the question before the move names its note as one whose links do not change

#### Scenario: Undo

- **WHEN** a member moves a note, another member then saves one of the changed notes, and the first chooses Undo
- **THEN** in one step the note is in its old folder and the other changed notes have their text from before
- **AND** the note saved meanwhile keeps every word of the other member, and its links lead where they led

#### Scenario: A list that no move gave

- **WHEN** an Undo lists a note whose last save was an ordinary edit, a note of another notebook or a file that is no note
- **THEN** its text stays, and in a note of this notebook only links change as in any move

#### Scenario: The old place has changed

- **WHEN** the old folder is gone, or another file has the name there, by the time of Undo
- **THEN** nothing changes, and the member is told why

#### Scenario: Another notebook

- **WHEN** a person who may view the whole notebook moves the note to a folder outside it
- **THEN** the answer is `409` `urn:stube:problem:files:other-notebook`, and nothing changes

#### Scenario: Only single notes

- **WHEN** a person who may not view the whole notebook moves a note they may move, or the note is in no notebook
- **THEN** only the file is moved, and the answer says that links were not checked, in the same words for both cases
- **AND** it does not say whether other notes, or links to the note, exist

#### Scenario: Too many links

- **WHEN** more than 200 other notes that the person may edit would change
- **THEN** the answer is `409` `urn:stube:problem:files:too-many-links` with their number, nothing changes, and the person can choose to move only the note

#### Scenario: Cut off or repeated

- **WHEN** the request ends before the move is done, or is sent again with the same `Idempotency-Key`
- **THEN** the note and its links have moved once or not at all

#### Scenario: Denied

- **WHEN** a member who may only view the note, or may not edit the new folder, moves it
- **THEN** the answer is `403` `urn:stube:problem:forbidden`, and without access to the note or the folder `404` `urn:stube:problem:not-found`, and no file changes
- **AND** an Undo that lists a note this person may not edit changes nothing in that note

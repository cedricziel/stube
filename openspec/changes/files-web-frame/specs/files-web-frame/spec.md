## ADDED Requirements

### Requirement: The toolbar names what adds things

A wide Files window SHALL show the path with its last part bold and, in a folder, a "New folder" button, a primary "Upload" button and a two-part list and grid switch that says which is on. Search and Details SHALL be icon buttons with a tooltip. A control the person may not use SHALL be disabled.

#### Scenario: A folder

- **WHEN** a person opens a folder they may write to in a wide window
- **THEN** "New folder" and "Upload" are named in words and the switch shows the current view

#### Scenario: Read only

- **WHEN** the folder cannot be written to
- **THEN** "New folder" is disabled and no upload can start

### Requirement: Rows that can be told apart

A list row SHALL be 48 px with a 32 px tile: a folder on the accent colour, else an icon for the file's type. A wide list SHALL show Name, Modified and Size; a folder's size is left empty. A screen reader SHALL still hear name, kind, size and date.

#### Scenario: Selecting

- **WHEN** a person selects a row
- **THEN** the whole row has the soft accent background

#### Scenario: Kind

- **WHEN** a person wants an item's kind
- **THEN** Details says it, and there is no Kind column

### Requirement: The footer

Under a folder the window SHALL say how many items it shows and, when some are selected, how many. While files upload it SHALL also say how many, with a bar and a percentage; pausing, cancelling and retrying SHALL stay reachable there.

#### Scenario: Selection and upload

- **WHEN** one of nine items is selected while three files upload
- **THEN** the footer says "9 items · 1 selected" and "Uploading 3 files" with the percentage

### Requirement: Between a phone and a desktop

The toolbar SHALL be laid out by the room its own pane has, not the window's. Every toolbar button SHALL be inside the window and the current folder's name readable at any width. Where the selection's actions do not fit beside the folder's, they SHALL be in the footer; where named buttons do not fit, the toolbar SHALL offer "+" and "More". Where Details leave no room for the sidebar, its places SHALL be in "More".

#### Scenario: The default window

- **WHEN** a person selects a note in an 880 px window
- **THEN** "New folder" and "Upload" stay named and the footer offers the note's actions

#### Scenario: Details in a narrow window

- **WHEN** a person opens Details in a 600 px window
- **THEN** the sidebar gives way, its places are in "More" and the folder's name can be read

### Requirement: The phone layout

A list narrower than 560 px, and so every list in a window below that width, SHALL show the date and size under the name; its header SHALL name the active sort, and a window with a "More" menu SHALL offer sorting by name, date modified and size there, a second choice reversing the order. Below 560 px the toolbar SHALL offer one "+" button for new folders and uploads, and the other actions SHALL be in a "More" menu. Nothing SHALL scroll sideways at 320 px.

#### Scenario: Adding on a phone

- **WHEN** a person presses "+"
- **THEN** they can make a folder or upload files or a folder

### Requirement: The list says who else can see an item

Where the caller holds `share` on the root of the space, and the folder's path reaches that root, a wide list SHALL have a Shared column. A row SHALL show initials for up to three of those the item itself is shared with, a count of the rest, and a link mark spoken and titled "Anyone with the link" for a live link that lets someone view or edit. Anywhere else there SHALL be no column, and a list narrower than 560 px SHALL have none.

#### Scenario: A shared file with a link

- **WHEN** a person opens a folder of their home holding a file shared with Mila that also has a view link
- **THEN** its row shows Mila's initial and the link mark, and a screen reader hears both

#### Scenario: An upload link

- **WHEN** a folder has only a link that takes uploads
- **THEN** it has no link mark, because the link shows nothing

#### Scenario: Sharing a subfolder but not its parent

- **WHEN** a person may share a subfolder but not the space's root, or their path to it stops short of the root
- **THEN** there is no column, because a share further up could not be seen

### Requirement: Access from above is said once

The folder and its ancestors SHALL be asked together. When any of them is shared or has such a link, one line above the list SHALL say so, naming the first of those shared with and counting the others, and rows SHALL show only what an item adds. In a shared space the line SHALL say "Everyone at home can see what's in here", whether or not the caller may share there.

#### Scenario: A shared parent

- **WHEN** a person opens a folder inside one shared with Mila and Ben
- **THEN** the line says "Everything in here is shared with Mila and 1 other"

#### Scenario: A link on a parent

- **WHEN** an ancestor has a view link
- **THEN** the line says that anyone with the link can see what is in the folder

#### Scenario: Family

- **WHEN** a person who may not share opens the Family space
- **THEN** the line says "Everyone at home can see what's in here" and there is no column

### Requirement: Never an empty cell for an unknown answer

Rows SHALL be asked about at most 100 at a time, those in view first, following each answer to its last page. A row not answered yet SHALL say it is loading. If a request fails there SHALL be no column and no line about shares or links. A change of sharing in Details SHALL be reflected without reloading the window.

#### Scenario: A long folder

- **WHEN** a folder holds 250 items
- **THEN** only the rows in view and their hundred are asked about, and the rest when scrolled to

#### Scenario: A failed request

- **WHEN** a request for shares or links fails
- **THEN** the column and the line are not shown

#### Scenario: Sharing changes

- **WHEN** a person shares a file or makes a link for it in Details
- **THEN** its row shows it

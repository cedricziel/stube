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

A list row SHALL be 48 px with a 32 px tile: a folder on the accent colour, else an icon for the file's type. A wide list SHALL show Name, Modified and Size; a folder shows what it holds there. A screen reader SHALL still hear name, kind, size and date.

#### Scenario: Selecting

- **WHEN** a person selects a row
- **THEN** the whole row has the soft accent background

#### Scenario: Kind

- **WHEN** a person wants an item's kind
- **THEN** Details says it, and there is no Kind column

### Requirement: The grid shows large pictures

The grid SHALL show at least two items in a row, each with an area four wide to three high that fills its column, and up to two lines of its name below. The area SHALL show the preview, with the type's icon at its corner, or else a large icon: a folder on the accent colour, another file on the quiet one. It SHALL keep its size while a preview loads or fails. On a selected item it SHALL stand out from the selection.

#### Scenario: A phone

- **WHEN** a person or a guest opens a folder as a grid in a window 320 px wide
- **THEN** two items share a row and each area is more than 120 px wide

#### Scenario: Large text

- **WHEN** the text is twice as large
- **THEN** names and notes stay inside their own item

### Requirement: The footer

Under a folder the window SHALL say how many items it shows and, when some are selected, how many. While files upload it SHALL also say how many, with a bar and a percentage; pausing, cancelling and retrying SHALL stay reachable there. Where text more than a quarter larger than usual meets a pane too narrow for named buttons, what stands below the list SHALL come after its end, and the arrow keys and End SHALL reach it with the last item; buttons and uploads SHALL stay in view.

#### Scenario: Selection and upload

- **WHEN** one of nine items is selected while three files upload
- **THEN** the footer says "9 items · 1 selected" and "Uploading 3 files" with the percentage

#### Scenario: Large text on a phone

- **WHEN** a person with twice the usual text size opens a shared folder on a 320 px wide phone
- **THEN** the list reaches the lower edge, and who can see the folder and how many items it has follow after the last item

### Requirement: Between a phone and a desktop

The toolbar SHALL be laid out by the room its own pane has, not the window's. Every toolbar button SHALL be inside the window and the current folder's name readable at any width. Where the selection's actions do not fit beside the folder's, they SHALL be in the footer; where named buttons do not fit, the toolbar SHALL offer "+" and "More". Where Details leave no room for the sidebar, its places SHALL be in "More".

#### Scenario: The default window

- **WHEN** a person selects a note in an 880 px window
- **THEN** "New folder" and "Upload" stay named and the footer offers the note's actions

#### Scenario: Details in a narrow window

- **WHEN** a person opens Details in a 600 px window
- **THEN** the sidebar gives way, its places are in "More" and the folder's name can be read

### Requirement: A larger font in the browser

Every width in this specification SHALL be read for a browser font of 16 px. With a larger font the window SHALL change its layout at widths larger by the same factor, so that a file's name keeps room for about twelve letters: the date and size move under the name and the sidebar gives way first. Details SHALL NOT cover the list; where both do not fit, Details SHALL be a page of their own. With a font of 16 px or less nothing SHALL change.

#### Scenario: Twice the font size

- **WHEN** a person with a browser font of 32 px opens Files in a 768 px window
- **THEN** the date and size are under the names, the folder's name can be read and nothing scrolls sideways

#### Scenario: Details with a larger font

- **WHEN** a person with a browser font of 24 px opens Details in a 768 px window
- **THEN** Details fill the window instead of covering the names

### Requirement: Details as a page of their own

Where Details fill the window, opening them SHALL move focus into them. Closing them SHALL return to the folder at the same scroll position, with focus on the list or the button they were opened from.

#### Scenario: Back to the same file

- **WHEN** a person scrolls a long folder in a narrow window, opens a file's details from its menu and closes them
- **THEN** the same files are in view and focus is on the list, at that file

### Requirement: The phone layout

A list narrower than 560 px, and so every list in a window below that width, SHALL show the date and size under the name; its header SHALL name the active sort alone. Below 560 px the toolbar SHALL offer one "+" button for new folders and uploads, and the other actions SHALL be in a "More" menu. Nothing SHALL scroll sideways at 320 px.

#### Scenario: Adding on a phone

- **WHEN** a person presses "+"
- **THEN** they can make a folder or upload files or a folder

### Requirement: The listing counts what a folder holds

A folder listing SHALL give each folder in it `child_count`: `shown` and `hidden`, its live entries without and with a leading dot, the trash left out, each stopping at 1000 for 1000 or more. When `shown` is 1000, `hidden` SHALL be left out and not counted. No count SHALL cover anything the caller cannot open. An empty folder of an external mount SHALL have none.

#### Scenario: A shared subfolder

- **WHEN** a person may view only a subfolder
- **THEN** they get counts for the folders in it and none for its parent

#### Scenario: A very full folder

- **WHEN** a folder holds 1000 or more entries without a leading dot
- **THEN** its count has `shown` 1000 and no `hidden`

#### Scenario: A mount not read yet

- **WHEN** an external folder has no entries
- **THEN** it has no `child_count`

### Requirement: A row says what a folder holds

A folder's row SHALL say "Empty", "1 item", "128 items" or, from 1000, "999+ items", in the Size column and after the date under the name. Hidden entries SHALL count only for a person who shows them.

#### Scenario: A folder with files

- **WHEN** a person lists a folder holding a folder with 128 entries
- **THEN** its row says "128 items"

#### Scenario: Back up

- **WHEN** a person adds to a folder and goes back up
- **THEN** the row gives the new number

### Requirement: Sorting from More

A window with a "More" menu SHALL offer sorting by name, date modified and size there, a second choice reversing the order. The active sort's label SHALL name its direction in words.

#### Scenario: Reversing

- **WHEN** a person chooses "Sort by size (smallest first)" again
- **THEN** it reads "Sort by size (largest first)"

#### Scenario: A guest on a phone

- **WHEN** a guest opens a shared folder in a list narrower than 560 px
- **THEN** the header names the active sort alone, and "More" offers all three

### Requirement: F6 goes round what is on screen

F6 and Shift+F6 SHALL move between the parts of the window that are shown, and SHALL skip one the layout hides.

#### Scenario: Details leave no room for the sidebar

- **WHEN** a person presses F6 in a 600 px window with Details open
- **THEN** focus goes from the list to Details, the path and the list again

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

The folder and its ancestors SHALL be asked together. When any of them is shared or has such a link, one line below the list SHALL say so, naming the first of those shared with and counting the others, and rows SHALL show only what an item adds. The answer comes after the rows, so the line SHALL NOT move them.

#### Scenario: A shared parent

- **WHEN** a person opens a folder inside one shared with Mila and Ben
- **THEN** the line says "Everything in here is shared with Mila and 1 other"

#### Scenario: A link on a parent

- **WHEN** an ancestor has a view link
- **THEN** the line says that anyone with the link can see what is in the folder

#### Scenario: The answer comes late

- **WHEN** the line comes while a person presses a row
- **THEN** every row stays where it is, and the press selects that row

#### Scenario: The answer comes late at the end of the list

- **WHEN** a person with large text on a phone pressed End before the line came
- **THEN** the line and the count are in view once it is there

### Requirement: A shared space says who it is for

In a shared space the line SHALL say who the space is for, "Household members can see what's in here" or "Everyone at home can see what's in here", whether or not the caller may share there, but only once it is known that the caller may not share, or the first read of the folder and its ancestors has answered.

#### Scenario: Family

- **WHEN** a person who may not share opens the Family space
- **THEN** the line says "Everyone at home can see what's in here" and there is no column

### Requirement: Never an empty cell for an unknown answer

Where no column shows, in the grid and in a list narrower than 560 px, no row SHALL be asked about. Rows SHALL be asked about at most 100 at a time, those in view first, following each answer to its last page. A row not answered yet SHALL say it is loading. If the permission check or a read fails there SHALL be no column and no line at all, in a shared space too. A change of sharing in Details SHALL be reflected without reloading the window.

#### Scenario: A long folder

- **WHEN** a folder holds 250 items
- **THEN** only the rows in view and their hundred are asked about, and the rest when scrolled to

#### Scenario: Family while still reading

- **WHEN** a person who may share opens the Family space and the first read has not answered
- **THEN** there is no line yet

#### Scenario: A failed request

- **WHEN** a request for shares or links fails
- **THEN** the column and the line are not shown

#### Scenario: Sharing changes

- **WHEN** a person shares a file or makes a link for it in Details
- **THEN** its row shows it

#### Scenario: A narrow list

- **WHEN** a person opens a shared folder in a list narrower than 560 px
- **THEN** only the folder and its ancestors are asked about

### Requirement: A wider share is still said

A share that reaches further than the line says, or than a share above it, SHALL still be said. Of a household's members and everyone at home, the wider one SHALL count.

#### Scenario: A members-only space

- **WHEN** a person opens a space made for members, holding a folder shared with everyone at home
- **THEN** the line says "Household members can see what's in here. Also shared with everyone at home"

#### Scenario: A wider share inside

- **WHEN** a folder shared with household members holds a file shared with everyone at home
- **THEN** the file's row says so

### Requirement: The space listing says who a shared space is for

`GET /api/files/v1/spaces` SHALL give each shared space `audience`, `members` or `everyone`, as it was made, and the wider one where both grants stand. A home SHALL have none.

#### Scenario: A guest

- **WHEN** a guest lists spaces
- **THEN** each shared space they see says `everyone`

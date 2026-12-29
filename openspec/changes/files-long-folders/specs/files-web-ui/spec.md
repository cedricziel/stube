# Spec Delta: files-long-folders (web)

## ADDED Requirements

### Requirement: A long folder opens with its first page

The Files window and the window of a view link SHALL show a folder when its first page has arrived, SHALL request the next page only when the person nears the end of the loaded rows, and SHALL have at most one page request running for a folder. Leaving the folder or changing the sort SHALL cancel it. A page whose rows are all hidden SHALL NOT stop loading.

#### Scenario: Open and do nothing

- **WHEN** a member opens a folder with 20,000 files and does not scroll
- **THEN** the window makes one listing request and shows its rows

#### Scenario: A page fails

- **WHEN** the next page cannot be loaded
- **THEN** the loaded rows stay and the end of the list offers **Try again**

### Requirement: A long trash opens with its first page

The Files window SHALL show a space's trash when its first page has arrived, what was trashed last first, and SHALL request the next page only when the person nears the end of the loaded rows, one at a time. Leaving the trash SHALL drop a page that is on its way. A page whose rows are all hidden SHALL NOT stop loading.

#### Scenario: Open and do nothing

- **WHEN** a member opens a trash with 1,000 files and does not scroll
- **THEN** the window makes one trash request and shows its rows

#### Scenario: A page of the trash fails

- **WHEN** the next page of the trash cannot be loaded
- **THEN** the loaded rows stay and the end of the list offers **Try again**

### Requirement: The server sorts a long folder

The window SHALL ask the server for a new first page when the sort of a folder of more than one page changes, and SHALL show the list from its top. If that fails, the rows and the shown sort SHALL stay as they were.

#### Scenario: Smallest file

- **WHEN** a member sorts a folder with 1,000 files by size and the smallest is not loaded
- **THEN** the smallest file is the first row

### Requirement: A change updates its rows

After an upload, a new folder, a rename or a change by someone else, the window SHALL update the affected rows without listing the folder again, and keep the scroll position and the selection of items that are still listed. When it cannot tell where a row belongs, or asking takes more requests than were pages loaded, it SHALL read as many pages again as were loaded.

#### Scenario: Upload into a long folder

- **WHEN** a member has loaded two pages of a long folder and an upload finishes
- **THEN** the window asks for the changes and for the place of the new file, and reads no page

#### Scenario: Further down

- **WHEN** a member renames a file so that it belongs behind the loaded rows
- **THEN** the row leaves the list, a message says that it is further down, and it comes with its page

### Requirement: Going back returns to the place

The window SHALL return to a folder at the scroll position it was left at, for the last eight folders. It SHALL keep their rows only in the memory of the window, SHALL show them only after the server confirmed access to the folder, and SHALL then update what changed meanwhile.

#### Scenario: Back from another folder

- **WHEN** a member scrolls to row 300 of a long folder, opens a folder or a file and goes back
- **THEN** row 300 is in view again and no page is read

#### Scenario: Access withdrawn meanwhile

- **WHEN** a member goes back to a folder that they may no longer view
- **THEN** the window says that it is not available and shows none of its rows

### Requirement: A long selection is sent a few at a time

Moving a selection, also to the trash, SHALL send at most four requests at once, SHALL not send an item again while it is on its way, SHALL wait and go on when the server answers that there are too many requests, and SHALL say at the end how many items moved and how many did not.

#### Scenario: Whole folder to the trash

- **WHEN** a member selects all of a folder with 1,000 files and deletes them
- **THEN** no more than four requests run at a time and the message says that 1,000 items moved to the trash

### Requirement: Select all means the whole folder

**Select all** in a folder that is not fully loaded SHALL load the rest first, show the number of items loaded so far and offer **Cancel**. It SHALL select nothing until every row is loaded.

#### Scenario: Cancelled

- **WHEN** a member cancels while the rest loads
- **THEN** nothing is selected and the loaded rows stay

### Requirement: Rows that are not loaded count

A question about a folder that is not fully loaded SHALL be answered for the whole folder: whether an item to move is already there, whether a name exists, which note a link means, and whether a search hit is in it. The window SHALL ask the server for this without reading every page. When it cannot find out whether items are already in the folder, it SHALL move nothing and say why.

#### Scenario: Pasted back

- **WHEN** a member cuts a file and pastes it into the long folder it is in, where its row is not loaded
- **THEN** the window says that it is already in this folder and moves nothing

#### Scenario: Search hit further down

- **WHEN** a member shows a search hit in its folder and its row is not on the first page
- **THEN** the pages up to the hit load, the hit is selected and the list scrolls to it

#### Scenario: Hit that moved away

- **WHEN** a member shows a search hit in a folder that no longer holds it
- **THEN** the folder shows its first page and nothing more is read

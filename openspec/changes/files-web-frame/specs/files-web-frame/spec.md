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

### Requirement: The phone layout

Below 560 px a row SHALL show the date and size under the name, the toolbar SHALL offer one "+" button for new folders and uploads, and the other actions SHALL be in a "More" menu. Nothing SHALL scroll sideways at 320 px.

#### Scenario: Adding on a phone

- **WHEN** a person presses "+"
- **THEN** they can make a folder or upload files or a folder

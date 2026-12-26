## ADDED Requirements

### Requirement: Rows by day

The web timeline SHALL group a month's items by the day they were taken, under a heading that stays in view while the day scrolls. A window wider than 720 px SHALL lay them in rows of at most 176 px, each in its own proportions, without stretching the last row of a day. A narrower window SHALL lay squares, three across below 560 px. A proportion beyond three to one, or below one to two, SHALL be cropped to that.

#### Scenario: A panorama

- **WHEN** a day holds a photo nine times as wide as tall
- **THEN** it is drawn three times as wide as tall and the row keeps its height

#### Scenario: Arrow keys

- **WHEN** a member presses the down arrow on a photo
- **THEN** the photo nearest below it, in the next row, becomes the active one

### Requirement: The place is kept

The timeline SHALL give a month whose items are not yet read a height estimated from its count. When the real height is known, what the member sees SHALL stay where it is.

#### Scenario: Jumping to a month not yet read

- **WHEN** a member jumps to a month and it and its neighbours are read afterwards
- **THEN** the month still starts at the top of the timeline

### Requirement: Marks on an item

A video SHALL show a play mark and, when known, its length; a favourite SHALL show a heart. A chosen item SHALL show a frame and a check, so the choice does not rest on colour alone. A screen reader SHALL hear the length and "favourite" in the item's name.

#### Scenario: A favourite video

- **WHEN** a favourite video of 65 seconds is shown
- **THEN** it carries a heart and the length 1:05

### Requirement: A part that cannot be loaded is said

The web module SHALL say in words when a part it fetches on demand cannot be loaded, and SHALL offer to reload the page unless files wait to be uploaded. It SHALL fetch the part again the next time it is asked for, and SHALL show that it is loading meanwhile.

#### Scenario: A part fails and is asked for again

- **WHEN** a part cannot be loaded and the member asks for it again
- **THEN** the first try is said with a way on, and the second try shows the part

#### Scenario: Files wait

- **WHEN** a part cannot be loaded while dropped files wait to be uploaded
- **THEN** no reload button is offered and the member is told the files are not uploaded yet

### Requirement: One bar while selecting

While a selection is being made in the timeline, one selection bar SHALL take the toolbar's place without moving the grid: a control to leave, the count, the actions on the selection and the month's selection. It SHALL keep one line, with what does not fit in "More". On a wide window the month jump SHALL stay. Escape and the leave control SHALL end the selection and give focus to Select.

#### Scenario: A phone

- **WHEN** two photos are selected at 390 px
- **THEN** the bar is one line, the rest is in "More" and the grid has not moved

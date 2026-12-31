## ADDED Requirements

### Requirement: Browse the photo library by month

The TV SHALL list the local months of the viewer's own photo library, newest first with their counts, and SHALL show the photos and videos of the selected month.

#### Scenario: Open All photos

- **WHEN** a viewer opens All photos
- **THEN** the months appear and the newest one shows its photos

#### Scenario: Jump to a month

- **WHEN** the viewer selects another month and opens a photo
- **THEN** the remote and the slideshow move through that month, and Back returns to the photo last viewed

#### Scenario: Archived and hidden photos

- **WHEN** a photo is archived, hidden or in the trash
- **THEN** it does not appear in any month

#### Scenario: Access refused

- **WHEN** the server refuses the timeline
- **THEN** the TV clears the photos and asks to sign in again

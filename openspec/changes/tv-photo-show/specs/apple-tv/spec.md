## ADDED Requirements

### Requirement: Show photos in random order

The TV SHALL show every photo of an album or month once in random order before it repeats any, and SHALL continue until the viewer pauses or leaves.

#### Scenario: Start a show

- **WHEN** a viewer selects Shuffle in an album or month with several photos
- **THEN** the slides start without another press, leave out videos, and music that is on continues

#### Scenario: Album with more pages

- **WHEN** the album holds more photos than the grid has loaded
- **THEN** the others join the show while it runs

#### Scenario: Reach the end

- **WHEN** every photo was shown
- **THEN** a new random order starts with a different photo

#### Scenario: Screen saver

- **WHEN** a slideshow is running
- **THEN** the Apple TV screen saver does not cover it, and it may appear again once the slideshow is paused or closed

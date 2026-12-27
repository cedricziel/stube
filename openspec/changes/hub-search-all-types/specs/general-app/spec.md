## ADDED Requirements

### Requirement: Search results of every hosted type

Hub household search SHALL show and open photo albums and music tracks, albums and artists, and SHALL NOT report no matches while the server returned results.

#### Scenario: Open an album
- **WHEN** a member opens a photo or music album from the results
- **THEN** Hub shows it in Photos or Music, which reads it again as that member

#### Scenario: Denied open
- **WHEN** the member's access ended before the result is opened
- **THEN** the viewer shows the denial and none of the content

#### Scenario: Result Hub cannot open
- **WHEN** the search returns a playlist or a type whose module Hub does not host
- **THEN** Hub says that some results cannot be opened and shows no "No matches"

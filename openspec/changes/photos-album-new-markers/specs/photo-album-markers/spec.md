## ADDED Requirements

### Requirement: What is new in an album

The album list SHALL tell the caller whether an album shared with them was never opened and how many photos others added that the album first passed on to viewers since they last looked, up to 100. A photo they added or hid, or one removed or trashed, SHALL NOT count. Only the caller SHALL learn when they looked.

#### Scenario: A shared album not yet opened

- **WHEN** a person lists an album shared with them that they never marked seen
- **THEN** it is reported as never opened

#### Scenario: Others add photos

- **WHEN** a person marked an album seen and others then add two photos it shows them
- **THEN** the list reports two new photos, and none to who added them

#### Scenario: Looked before a photo was passed on

- **WHEN** a person marks an album seen after a photo was added but before viewers can see it
- **THEN** the photo counts as new once they can

#### Scenario: Passed on again

- **WHEN** a photo a person has seen is trashed and restored, or the album is unshared and shared again for others
- **THEN** it does not count as new again

#### Scenario: The owner of a shared album

- **WHEN** another person adds photos to the caller's own album
- **THEN** the caller's list counts them, and never reports the album as never opened

#### Scenario: Shared again

- **WHEN** a person's access ends and the album is later shared with them again
- **THEN** it is reported as never opened

### Requirement: Mark an album seen

`POST /api/photos/v1/albums/{id}/seen` SHALL record that the caller saw the album as of the `through` time they send, never moving back or past now. Who cannot view the album SHALL get `not-found`. There SHALL be no MCP tool for it, and reading an album SHALL NOT mark it.

#### Scenario: Photos arrive while the person looks

- **WHEN** photos are added after the album was read and the person marks it seen with that read's time
- **THEN** those photos still count as new

#### Scenario: Not their album

- **WHEN** a person who cannot view the album marks it seen
- **THEN** the answer is `not-found`

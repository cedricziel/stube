## ADDED Requirements

### Requirement: Albums on the home screen

The TV SHALL show albums on the Apple TV home screen only after a person turns that on in Account. It SHALL save only the names, IDs and small covers of at most eight albums, and SHALL give the home screen no sign-in. Choosing an album SHALL open it in Stube.

#### Scenario: Turn on

- **WHEN** a person turns on **Show albums on the home screen**, and Stube is selected in the top row
- **THEN** the home screen shows albums with their covers, and choosing one opens that album

#### Scenario: Never turned on

- **WHEN** nobody turned the setting on
- **THEN** the TV saves no album, and the home screen shows only the picture of Stube

#### Scenario: Sign out

- **WHEN** a person signs out on the TV, or the server refuses its sign-in
- **THEN** the saved albums are deleted, the home screen no longer shows them, and the setting is off

#### Scenario: Server away

- **WHEN** the app cannot reach the server
- **THEN** the home screen keeps the albums of the last time

#### Scenario: Link from elsewhere

- **WHEN** another app opens a link to an album that is not on the home screen
- **THEN** Stube does not open that album

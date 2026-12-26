## ADDED Requirements

### Requirement: Save an offline folder in Hub

Hub SHALL offer Download ZIP in Details for an available managed folder. Files SHALL send only its global ID to the host, which SHALL resolve the name and stream the signed-in archive to a private temporary file, offer the platform save dialog and remove temporary data after every outcome.

#### Scenario: Take a trip folder offline without a browser

- **WHEN** a member chooses Download ZIP for Trip
- **THEN** the platform offers Trip.zip with the server archive bytes and the hosted page stays open without receiving those bytes
- **AND** cancellation shows no success and starts no browser download

#### Scenario: Lose access before downloading

- **WHEN** the archive returns HTTP 404 `urn:stube:problem:not-found` after lookup or the household changes before the dialog opens
- **THEN** no dialog opens and no copy is offered through a browser

#### Scenario: An older app saves individual files only

- **WHEN** a host provides objects.save without declaring objects.folderArchives
- **THEN** Files hides Download ZIP and still offers individual file saves

#### Scenario: Long names

- **WHEN** the archive name would exceed 255 UTF-8 bytes
- **THEN** the app shortens the folder name at a character boundary and keeps the .zip extension

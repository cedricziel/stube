# Spec Delta: photos-previews

## ADDED Requirements

### Requirement: Photos hands over its previews

Photos SHALL offer the `thumb` of each picture it processes to the thumbnail service, so Files shows it without decoding the picture again. Photos SHALL keep its own rows, blobs and routes.

#### Scenario: A picture Photos processed

- **WHEN** a member opens a folder with a picture whose Photos preview exists
- **THEN** Files shows it at once and no decoder runs

#### Scenario: Denied

- **WHEN** a member cannot view the file in Files but can see the picture in Photos through an album
- **THEN** the Files preview route answers not found

### Requirement: Old previews are handed over without rewriting

A household job SHALL offer existing previews in batches. It SHALL only insert, continue after an interruption, and let the server start and work while it runs.

#### Scenario: Interrupted

- **WHEN** the server stops during the handover and starts again
- **THEN** the job continues and no preview is recorded twice

#### Scenario: A missing blob

- **WHEN** an old `thumb` is recorded but its blob is not there
- **THEN** it is skipped and no preview is recorded as ready

#### Scenario: Existing data

- **WHEN** the handover has run
- **THEN** every Photos row and file is as it was before

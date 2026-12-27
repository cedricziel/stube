# Spec Delta: photos-previews

## ADDED Requirements

### Requirement: Photos hands over its previews

Photos SHALL offer the `thumb` of each picture it processes for the Files file the asset came from, so Files shows it without decoding that file again, and for no file Photos holds no grant for. Photos SHALL keep its own rows, blobs and routes.

#### Scenario: A picture Photos processed

- **WHEN** a member opens a folder with a picture whose Photos preview exists
- **THEN** Files shows it at once and no decoder runs

#### Scenario: An identical file Photos does not read

- **WHEN** another file has the same bytes as a processed picture
- **THEN** that file's preview is not ready because of the offer

#### Scenario: Denied

- **WHEN** a member cannot view the file in Files but can see the picture in Photos through an album
- **THEN** the Files preview route answers not found

### Requirement: Old previews are handed over without rewriting

A household backfill SHALL offer existing previews, one low-priority job per picture. It SHALL only insert, continue after an interruption, and let the server start and work while it runs.

#### Scenario: Interrupted

- **WHEN** the server stops during the handover and starts again
- **THEN** the handover continues and no preview is recorded twice

#### Scenario: A missing blob

- **WHEN** an old `thumb` is recorded but its blob is not there
- **THEN** it is skipped and no preview is recorded as ready

#### Scenario: Existing data

- **WHEN** the handover has run
- **THEN** every Photos row and file is as it was before

# Spec Delta

## ADDED Requirements

### Requirement: The lookup names the caller's own copies

`POST /api/photos/v1/assets/lookup` and `photos_lookup` SHALL also answer `own`, which maps each hash that has a live copy of managed origin in the caller's home space to that asset. The video of a Live Photo SHALL map to its photo when the caller can view that photo. A copy outside the caller's home space, one on an external mount inside it, a trashed one, one the caller has hidden and the video of a photo they have hidden SHALL NOT be in `own`. `found` SHALL stay as it is.

#### Scenario: A Live Photo in the caller's home

- **WHEN** a member looks up the hashes of both halves of their Live Photo, over REST or MCP
- **THEN** `found` holds the photo only, and `own` maps both hashes to the photo

#### Scenario: Shared by someone else

- **WHEN** another member shares a picture and the caller has a copy of it at home as well
- **THEN** `own` names the caller's copy, whichever `found` names

#### Scenario: On an external mount

- **WHEN** the only copy lies on an external mount attached inside the caller's home space
- **THEN** `found` names it and `own` does not

#### Scenario: Denied

- **WHEN** a member looks up a Live Photo that another member shares with them
- **THEN** `own` is empty, over REST and MCP

### Requirement: An XMP file can only fill gaps

When the XMP file paired with a photo has `stube:supplement` set to `True`, Photos SHALL use its capture time, location and description only for a field that no override, embedded XMP or EXIF states. Its capture time SHALL come before the file name pattern and the file time. Without the property the order SHALL stay as it is.

#### Scenario: The photo has its own values

- **WHEN** a photo has an EXIF capture time and location, and its supplement XMP file states others and a description
- **THEN** the asset keeps the EXIF capture time and location and shows the description

#### Scenario: The photo has none

- **WHEN** a photo without metadata has a supplement XMP file with a capture time, a location and a description
- **THEN** the asset shows all three, and `taken_source` is `sidecar`

#### Scenario: The person's edit wins

- **WHEN** a photo has an override of its description and a supplement XMP file with another one
- **THEN** the asset shows the override

#### Scenario: An editor's XMP file still wins

- **WHEN** an XMP file without the property states another capture time than the EXIF data
- **THEN** the asset shows the XMP file's capture time

#### Scenario: Denied

- **WHEN** a person who may not view the photo reads its asset
- **THEN** the response is 404 `urn:stube:problem:not-found` and states nothing from the XMP file

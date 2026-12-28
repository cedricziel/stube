# Spec Delta

## ADDED Requirements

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

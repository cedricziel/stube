# Spec Delta: files-previews

## ADDED Requirements

### Requirement: Preview route checks access by file

`GET /api/files/v1/files/{id}/thumbnail` SHALL require a signed-in member and the same `view` permission as the content route on every request. It SHALL answer `200` with `image/webp`, `ETag` and `Cache-Control: private, no-cache`, or `202` with `Retry-After: 3` while the preview is being made.

#### Scenario: A viewer

- **WHEN** a member who can view the file asks and the preview exists
- **THEN** the answer is the preview, and a repeat with `If-None-Match` answers `304`

#### Scenario: Denied

- **WHEN** a member without `view`, a member of another household, or someone whose share was just removed asks, even with an `ETag`
- **THEN** the answer is `404` `urn:stube:problem:not-found`, the same as for an unknown file

#### Scenario: A public link

- **WHEN** a link visitor asks
- **THEN** no preview is served and nothing is queued

### Requirement: No preview is an answer

The route SHALL answer `404` `urn:stube:problem:files:no-preview` for a type without previews, a file in a mounted folder and a remembered failure, and `507` `urn:stube:problem:insufficient-storage` when the disk is too full to make one.

#### Scenario: A song

- **WHEN** a viewer asks for the preview of a song
- **THEN** the answer is `no-preview` and nothing is queued

### Requirement: The web asks gently

The web client SHALL ask for a preview once its row stayed in view for 150 ms, with at most 12 waiting, top of the view first. It SHALL ask again only after `Retry-After`, and pause previews on `429` without showing an error. Only `404` and `507` are final for a picture. Any other failure, a lost connection included, SHALL pause previews for 30 seconds, or for `Retry-After` when named. A picture SHALL be tried at most 3 times while in view.

#### Scenario: A screen of new pictures

- **WHEN** 60 pictures without previews are in view
- **THEN** 12 are asked about, and the next ones follow as these are answered

#### Scenario: Rows that fly past

- **WHEN** a person scrolls fast through a long list
- **THEN** rows in view for less than 150 ms are not asked about

#### Scenario: Too many requests

- **WHEN** a preview request answers `429`
- **THEN** previews pause for `Retry-After`, the icons stay and no error is shown

#### Scenario: A request fails

- **WHEN** a preview request fails on a dropped connection or a server error, and the next one succeeds
- **THEN** the picture is shown without reopening Files

### Requirement: Pictures in the web list and grid

The web list and grid SHALL show the preview in place of the icon for pictures, PDFs and videos in view, ask only for rows in view, keep the icon until the preview is there or when there is none, and stop asking for rows that left the view. Rows SHALL NOT change size.

#### Scenario: A folder of pictures

- **WHEN** a member opens a folder with pictures at 1440 or 390 pixels, by day or evening
- **THEN** icons are replaced by previews as they become ready, without the list moving

#### Scenario: Access ends while open

- **WHEN** a preview request answers not found
- **THEN** the icon stays and that row is not asked again

### Requirement: Lines on a transparent ground can be seen

In the dark theme the web SHALL show pictures on a grey ground, in the list, in the grid, on a share page and when opened, on which black lines and white lines both have a contrast of at least 3:1. In the light theme the window's own ground SHALL show through. The ground SHALL end where the picture ends, and SHALL NOT show around a picture without transparent parts.

#### Scenario: A scan and a logo in the evening

- **WHEN** a member with the dark theme sees or opens a PNG with black lines, or one with white lines, on a transparent ground
- **THEN** the lines can be seen, and the rest of the window stays dark

#### Scenario: A dark photo in the evening

- **WHEN** the same member sees or opens a dark photo
- **THEN** no light line is around it

### Requirement: The type of a file stays visible on its preview

A preview SHALL keep the icon of the file's type at its corner, readable on light and dark pictures and in both themes. The icon SHALL cover at most a fifth of the preview. A PDF SHALL have an icon of its own, different from a text's, wherever Files shows its type. A screen reader SHALL hear the type of each file once.

#### Scenario: Tell a photo of a letter from a scan

- **WHEN** a list or grid shows a preview
- **THEN** the icon of the file's type is at its corner, and the row says the type once to a screen reader

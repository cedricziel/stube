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

### Requirement: An owner learns whether a picture is seen by others

`GET /api/photos/v1/assets/{id}` and `photos_get_asset` SHALL answer `seen_by_others` for a copy of managed origin in the caller's own home space. It SHALL be `true` when any other person or any link can view the asset: through its file or a folder above it, an album, or a share of the asset itself. A link that is revoked or expired SHALL NOT count. It SHALL NOT say who. For every other asset and every other caller the field SHALL be absent.

#### Scenario: Every kind of share

- **WHEN** the owner reads a picture whose file is shared, or that lies in an album another member can see, or that has a link of its own
- **THEN** `seen_by_others` is `true`, over REST and MCP

#### Scenario: Private

- **WHEN** the picture is only in albums that nobody else can see
- **THEN** `seen_by_others` is `false`

#### Scenario: A dead link

- **WHEN** the only share of the picture is a link that was revoked, also because its creator left the household
- **THEN** `seen_by_others` is `false`

#### Scenario: Denied

- **WHEN** a member or link visitor who sees the picture through a share reads it
- **THEN** the field is absent, and a member who does not see it gets 404 `urn:stube:problem:not-found`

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

### Requirement: An editor's XMP file comes first

When a photo has several XMP files, one without `stube:supplement` that a signed-in account wrote SHALL win over one with it, under either name and in either order. A file from an upload link, or whose writer is unknown, SHALL NOT gain that precedence, also after a rename, move or copy; only new content written by an account gives it. Otherwise the file with the full name SHALL come first.

#### Scenario: An editor's file under the other name

- **WHEN** `IMG_1.JPG` has a supplement `IMG_1.JPG.xmp`, and an editor stores `IMG_1.xmp` before or after it
- **THEN** the asset shows the values of `IMG_1.xmp`

#### Scenario: Denied for an upload link

- **WHEN** someone adds `IMG_1.xmp` through an upload link, before or after the supplement `IMG_1.JPG.xmp` arrives, and the owner later renames, moves or copies it
- **THEN** the asset keeps the values of `IMG_1.JPG.xmp`

#### Scenario: A person who may edit rewrites the link's file

- **WHEN** an editor of the folder replaces the content of that `IMG_1.xmp`
- **THEN** the asset shows the editor's values

#### Scenario: Denied for a viewer

- **WHEN** a member who may only view the folder stores `IMG_1.xmp`
- **THEN** the response is 403 and the asset keeps its values

#### Scenario: Denied for a hidden editor's file

- **WHEN** a person who may not view the photo reads its asset
- **THEN** the response is 404 `urn:stube:problem:not-found`, whichever XMP file won

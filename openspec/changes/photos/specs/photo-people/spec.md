# Spec Delta

## Purpose

Gives households that opt in a "People" view: persons built from faces that photo-intelligence detects and clusters, which members can name, merge, hide and correct, and which the household can delete entirely, over REST and MCP.

## ADDED Requirements

### Requirement: Face recognition is opt-in per household

Household setting `face_recognition` SHALL default to false and be changed only by principals with `core/household#manage` through core settings. While it is false, or no intelligence implementation is compiled in, Photos SHALL not request face analysis, `GET /api/photos/v1/people` SHALL return `enabled: false` with no items, and face and person mutations SHALL answer 409 with problem type `urn:stube:problem:photos:faces-disabled`.

#### Scenario: Default off

- **WHEN** a new household indexes 500 photos
- **THEN** no face analysis is requested and the people list reports `enabled: false`

#### Scenario: Member cannot turn it on

- **WHEN** a member without `manage` patches the household setting `face_recognition` to true
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Mutation while off

- **WHEN** a member renames a person while `face_recognition` is false
- **THEN** the response is 409 with problem type `urn:stube:problem:photos:faces-disabled`

### Requirement: Persons are visible through visible faces

`photos/person` SHALL give household viewers `view` and members `edit`, and a person SHALL be readable by a principal only when one of its faces is on an asset the principal can view (else 404). Share-link principals SHALL never see persons or faces. The people and faces endpoints and tools SHALL apply the same rules, and list the caller's hidden persons only with `include_hidden=true`.

#### Scenario: Person from a shared photo

- **WHEN** member B can view one photo containing "Grandma" and the household has 300 photos of her
- **THEN** B sees the person "Grandma", and listing her assets returns only the photos B can view

#### Scenario: Person only on private photos

- **WHEN** a person's faces are all on member A's private photos
- **THEN** member B's people list does not contain the person and `GET /api/photos/v1/people/{id}` answers B with 404 `urn:stube:problem:not-found`

#### Scenario: Link principal

- **WHEN** a share-link principal requests `/api/photos/v1/people`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Hidden persons

- **WHEN** a member hid a person and lists people without `include_hidden=true`
- **THEN** the person is absent for that member and still present for others

#### Scenario: REST and MCP agree

- **WHEN** a member calls `photos_list_people` and `GET /api/photos/v1/people`
- **THEN** both return the same persons in the same order

### Requirement: Rename, hide and choose a cover

`PATCH /api/photos/v1/people/{id}` and `photos_update_person` SHALL set `name` (at most 100 characters, empty for unnamed) and `cover_face` for principals with person `edit`, with `If-Match` on the person revision, and `hidden` for the caller only for any principal that can see the person. A rename SHALL bump the revision, re-submit search documents of the person's assets, enqueue sidecar writes for them and publish `dev.stube.photos.person.updated`.

#### Scenario: Name a person

- **WHEN** a member renames an unnamed person to "Grandma"
- **THEN** the response is 200, searching "Grandma" finds her photos, and their Stube sidecars gain an MWG face region named "Grandma"

#### Scenario: Guest cannot rename

- **WHEN** a guest renames a person they can see
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Guest can hide for themselves

- **WHEN** a guest sends `{"hidden": true}`
- **THEN** the person is hidden for the guest only

#### Scenario: Cover from an invisible face

- **WHEN** the cover face is on an asset the caller cannot view
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Stale revision

- **WHEN** the `If-Match` revision is outdated
- **THEN** the response is 412 with problem type `urn:stube:problem:precondition-failed`

#### Scenario: Retried rename

- **WHEN** the rename is sent twice with the same `Idempotency-Key`
- **THEN** the revision increased once

### Requirement: Merge persons

`POST /api/photos/v1/people/{id}/merge` and `photos_merge_people` SHALL move all faces of up to 50 source persons into the target for principals with person `edit` who can see every person named, keep the target's name unless it is empty (then the first non-empty source name), delete the sources with their authorization tuples, and publish `dev.stube.photos.person.merged` with `into` for each source. The MCP tool SHALL be destructive.

#### Scenario: Merge two clusters

- **WHEN** a member merges unnamed person P2 into "Grandma"
- **THEN** P2's faces belong to "Grandma", P2 answers 404, and a `person.merged` event names "Grandma"'s id as `into`

#### Scenario: Merge into itself

- **WHEN** the source list contains the target id
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Source not visible

- **WHEN** one source person is not visible to the caller
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and nothing is merged

#### Scenario: Retried merge

- **WHEN** the merge is retried with the same `Idempotency-Key`
- **THEN** the response replays the first result

#### Scenario: Parity

- **WHEN** an agent merges persons with `photos_merge_people` after confirmation
- **THEN** the result equals the REST representation of the target person

### Requirement: Assign, correct and reject faces

`PUT /api/photos/v1/faces/{id}/person` and `photos_assign_face` SHALL let a principal with `edit` on the face's asset and person `edit` assign the face to an existing person, to a new person (optionally named), or to no one. Assigned faces SHALL be marked `manual`; unassigned faces `rejected`. Automatic clustering SHALL never change manual or rejected faces. A person left with no faces SHALL be deleted.

#### Scenario: Not this person

- **WHEN** a member sets a face's person to `null`
- **THEN** the face no longer counts for that person and later clustering runs do not reassign it

#### Scenario: New person

- **WHEN** a member assigns a face to `{"new": {"name": "Ana"}}`
- **THEN** a person "Ana" exists with that face and `dev.stube.photos.person.created` is published

#### Scenario: Album viewer cannot tag

- **WHEN** a member who sees the asset only through a shared album assigns a face
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried assignment

- **WHEN** the assignment is retried with the same `Idempotency-Key`
- **THEN** one person was created

### Requirement: Household can delete all face data

`DELETE /api/photos/v1/faces` SHALL, for principals with `core/household#manage`, enqueue a job that deletes every face, person, per-account person state and face crop of the household and answer 202 with the job id. It SHALL be available over REST only.

#### Scenario: Purge

- **WHEN** a household admin deletes face data
- **THEN** after the job runs the household has no faces, persons or face-crop blob references, and `dev.stube.photos.person.deleted` was published for each person

#### Scenario: Member denied

- **WHEN** a member without `manage` sends the request
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried purge

- **WHEN** the request is retried with the same `Idempotency-Key`
- **THEN** the same job id is returned

#### Scenario: Not an MCP tool

- **WHEN** an agent lists tools
- **THEN** no tool deletes all face data

### Requirement: Faces from sidecars and from photo-intelligence

When face recognition is on, Photos SHALL import named MWG face regions from XMP as manual faces (reusing a person with the exact name or creating one) and SHALL accept detected faces and automatic assignments from the photo-intelligence implementation only through the Photos store API, which preserves manual and rejected faces overlapping a new detection.

#### Scenario: Lightroom face names

- **WHEN** an image's sidecar has an MWG region named "Ana"
- **THEN** the asset has a manual face assigned to person "Ana"

#### Scenario: Re-detection keeps corrections

- **WHEN** photo-intelligence replaces an asset's faces with a newer model and a new box overlaps a manually assigned face
- **THEN** the manual assignment is kept

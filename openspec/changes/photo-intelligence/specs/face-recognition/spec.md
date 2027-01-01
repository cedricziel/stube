# Spec Delta

## Purpose

Lets a household that opts in browse its photos by the people in them: faces are found and grouped on the household's own server, members name, merge and split people, and the household can delete any person or all face data at any time.

## ADDED Requirements

### Requirement: Face recognition is opt-in per household

Face detection SHALL run for a household only while its photos household setting `face_recognition` is `true` (default `false`). Only principals with `manage` on `core/household` SHALL be able to change it, through the core settings endpoint. Within 10 minutes of the setting becoming `true`, the household's existing photos SHALL be queued for face detection. While it is `false`, no image of the household SHALL be sent to a face model.

#### Scenario: Off by default

- **WHEN** a new household uploads 100 photos with faces
- **THEN** no face is detected, no face row exists, and `GET /api/photos/v1/persons` returns an empty list

#### Scenario: Opt in

- **WHEN** household admin Alice sets `face_recognition` to `true`
- **THEN** within 10 minutes every asset with a ready preview is queued for face detection, and `faces.pending` in the status counts them

#### Scenario: Member cannot opt in

- **WHEN** Bob, a member without `manage`, patches `face_recognition` to `true`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no detection is queued

#### Scenario: Mutation while off

- **WHEN** face recognition is off and Alice posts to `/api/photos/v1/intelligence/recluster`
- **THEN** the response is 409 with problem type `urn:stube:problem:photos:faces-disabled`

### Requirement: Switching face recognition on the web

System → Search SHALL offer people who manage the household, and nobody else, a switch for `face_recognition`. Before switching on it SHALL say that all photos of the household are looked at, what is stored and where, who sees people, and that all of it can be deleted. While the switch is off and face data is stored, it SHALL offer to delete all face data, ask first, and say when the deletion has ended.

#### Scenario: Alice switches it on

- **WHEN** Alice, a household admin, turns the switch on
- **THEN** nothing changes until she confirms the question, and then `face_recognition` is `true`

#### Scenario: Alice deletes what was found

- **WHEN** Alice has switched it off and confirms the deletion
- **THEN** the page says that the data is being deleted, and after the job ended that it was deleted

#### Scenario: Bob looks for the switch

- **WHEN** Bob, a member without `manage`, opens System → Search
- **THEN** there is no switch and nothing about face data

### Requirement: Turning face recognition off stops face processing

When `face_recognition` becomes `false`, photo-intelligence SHALL stop sending the household's images to face models within 10 minutes, discard detection results that arrive after the switch, and answer person and face reads as for a household that never opted in. Existing face data SHALL stay until it is deleted with `DELETE /api/photos/v1/faces`.

#### Scenario: Detection in flight

- **WHEN** a detection batch for the household is running at the moment the setting turns off
- **THEN** its results are discarded and no face row from it is stored

#### Scenario: Reads while off

- **WHEN** face recognition is off and data from before still exists
- **THEN** `GET /api/photos/v1/persons` returns an empty list and the rows remain until deleted

### Requirement: Deleting all face data

`DELETE /api/photos/v1/faces` SHALL require `manage` on `core/household`, `photos:write` and `core:admin`, support `Idempotency-Key`, refuse while `face_recognition` is `true`, and answer 202 with a job that deletes every face, face embedding, person, name and rejection of the household, publishes `dev.stube.photos.person.deleted` per person, and resubmits the affected person documents. Suppressions SHALL be kept. It is REST only.

#### Scenario: Opt out

- **WHEN** Alice, a household admin, has turned face recognition off and deletes all face data for a household with 40 persons and 5,000 faces
- **THEN** the response is 202 with `job`; after it completes the household has no face or person rows, 40 `dev.stube.photos.person.deleted` events were published, and searching a former person's name returns none of their photos

#### Scenario: Still enabled

- **WHEN** Alice deletes all face data while face recognition is on
- **THEN** the response is 409 with problem type `urn:stube:problem:photos:faces-enabled` and nothing is deleted

#### Scenario: Member denied

- **WHEN** Bob, a member without `manage`, deletes all face data
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried request

- **WHEN** Alice repeats the delete with the same `Idempotency-Key`
- **THEN** the first 202 with the same job is replayed

#### Scenario: Switched on again too early

- **WHEN** Alice turns face recognition on again while the deletion still runs
- **THEN** the deletion goes on, and photos are looked at again only after it has ended

#### Scenario: Not an MCP tool

- **WHEN** an agent lists the photos MCP tools
- **THEN** no tool deletes all face data

### Requirement: Faces are detected, embedded and stored

When Photos calls `preview_ready()` with `wants.faces` set, photo-intelligence SHALL detect faces with the active face model (`[modules.photos] face_model`, default `faces-yunet-sface`) and store each face with its asset, box, landmarks, scores, embedding and model key. Detections overlapping a suppression of the same asset with IoU ≥ 0.5 SHALL be discarded. A new asset revision SHALL trigger detection again.

#### Scenario: Faces stored

- **WHEN** an opted-in household uploads a photo of two people
- **THEN** two faces are stored for the asset with model key `faces-yunet-sface@1`, and `GET /api/photos/v1/assets/{id}/faces` lists both boxes

#### Scenario: Suppressed face not re-created

- **WHEN** person "Ex" was deleted and their photo is later rotated (new revision)
- **THEN** the face at the suppressed position is discarded and no new person appears for it

#### Scenario: Asset deleted

- **WHEN** an asset with three faces is deleted
- **THEN** Photos calls `asset_deleted()` in the deleting transaction, its faces, embeddings and suppressions are deleted in that transaction, persons left with no faces and no name are deleted with a `dev.stube.photos.person.deleted` event, and named persons left without faces remain

### Requirement: A changed photo keeps its people

When faces are detected again in a changed photo, each new face that overlaps an old face with IoU ≥ 0.5 SHALL keep its person, assignment kind and rejections. This SHALL also hold when the photo was turned by a quarter, half or three quarters and is read with the same face model. Suppressions SHALL turn with the photo.

#### Scenario: Turned photo keeps its people

- **WHEN** a photo of the named persons "Anna" and "Ben", who stand side by side, is turned upside down
- **THEN** Anna's face is still Anna's and Ben's is still Ben's

### Requirement: Faces are clustered into persons incrementally

After new faces are stored, the photos module SHALL assign a pending face to an existing person when its nearest assigned faces of the same model agree on that person within the model's `assign_distance`, and SHALL create a new person from at least `min_faces` (default 3) pending faces that are dense within `cluster_distance`. Low-quality faces SHALL NOT seed persons. Clustering SHALL NOT change manual assignments or assign a face to a person it was rejected from. Unmatched faces stay pending.

#### Scenario: New person emerges

- **WHEN** an opted-in household adds five photos of the same, previously unseen face
- **THEN** one new unnamed person exists with those five faces and `dev.stube.photos.person.created` was published

#### Scenario: New photo joins a known person

- **WHEN** a person "Anna" has 20 faces and a new photo of Anna is uploaded
- **THEN** the new face is assigned to "Anna" automatically and the person's `updated` event is published

#### Scenario: Single unknown face

- **WHEN** a stranger appears in one photo only
- **THEN** the face stays pending and no person is created

#### Scenario: Rejection respected

- **WHEN** a member removed a face from "Anna" and clustering runs again
- **THEN** that face is never assigned to "Anna" automatically

#### Scenario: Deterministic

- **WHEN** the same fixture embeddings are clustered twice from an empty state
- **THEN** both runs produce the same persons with the same members

### Requirement: Persons are household objects visible through visible photos

The `photos/person` type SHALL grant `view` and `edit` to household owners, admins and members (not guests), and `delete` to principals with `manage` on `core/household`. A person SHALL be listed to a caller only if the caller sees at least one of its faces; its cover SHALL be the highest-quality face that the caller sees, and face lists SHALL contain only those. Requests for persons the caller may not see SHALL answer 404.

#### Scenario: List persons

- **WHEN** Alice reads `GET /api/photos/v1/persons`
- **THEN** she gets the persons she may see, ordered by the number of photos in which she sees them (descending) then ID, each with `id`, `name` (or null), `hidden`, `cover {face, asset, box {x, y, width, height}}` and `revision`, paginated with `next_cursor`

#### Scenario: Order does not reveal hidden faces

- **WHEN** Anna is in 5 photos Bob may view and in 50 of Alice's private photos, and Ben is in 10 photos, all of which Bob may view
- **THEN** Bob's list orders Ben before Anna

#### Scenario: Person only in private photos

- **WHEN** every face of person "Dr. X" is on assets only Alice may view, and Bob lists persons
- **THEN** Bob's list does not contain "Dr. X", and `GET /api/photos/v1/persons/{id}` for it returns 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Guest denied

- **WHEN** a guest of the household lists persons
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Link visitor denied

- **WHEN** a link principal of a shared album lists persons
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Faces of a person

- **WHEN** Bob reads `GET /api/photos/v1/persons/{id}/faces` for a person with 10 faces, 4 on assets he may view
- **THEN** he gets exactly those 4 faces, each with `id`, `asset`, `box` and `assignment` (`auto` or `manual`)


#### Scenario: Same result over REST and MCP

- **WHEN** Alice lists persons through REST and through `photos_list_persons`, reads one through `GET /persons/{id}` and `photos_get_person`, and lists its faces through `GET /persons/{id}/faces` and `photos_list_person_faces`
- **THEN** each pair returns the same items in the same order

#### Scenario: Face recognition off

- **WHEN** face recognition is off and a member lists persons
- **THEN** the response is 200 with an empty list

### Requirement: Faces a caller sees

A caller SHALL see the faces of people only on assets that they may `view` and that are not in the trash, not hidden by the caller and not the withheld clip of a Live Photo.

#### Scenario: Photos the caller has hidden

- **WHEN** Anna's clearest face is in a photo that Alice has hidden, and another is in one she has not
- **THEN** Alice's list shows Anna with the other face as cover, and Anna's faces leave out the hidden photo

### Requirement: Faces on an asset

`GET /api/photos/v1/assets/{id}/faces` and MCP `photos_list_asset_faces` SHALL require `view` on the asset and `view` on `photos/person` (household owners, admins and members). Guests SHALL get 403 and link principals 404, so faces and persons are never shown to either. Each face lists its box and its person (`id`, `name`) or `null`.

#### Scenario: Member reads faces

- **WHEN** Bob, a member, reads the faces of an asset he may view
- **THEN** he gets each face with its box and its person or `null`

#### Scenario: Asset not visible

- **WHEN** Bob reads the faces of Alice's private asset
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Guest denied

- **WHEN** a guest who may view the asset reads its faces
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no box or person is returned

#### Scenario: Link visitor denied

- **WHEN** a link principal of a shared album reads the faces of an asset in that album
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Same result over REST and MCP

- **WHEN** Bob reads the faces of the same asset through REST and `photos_list_asset_faces`
- **THEN** both return the same faces

### Requirement: Face thumbnails

`GET /api/photos/v1/faces/{id}/thumbnail?size=160|320` SHALL return a square JPEG crop of the face from the asset's preview, generated on request and not stored, with `Cache-Control: private, no-cache` and an `ETag` that changes with the picture and the place of the face. While face recognition is off it SHALL answer 404. It SHALL require `view` on the face's asset and `view` on `photos/person`; guests get 403 and link principals 404.

#### Scenario: Thumbnail

- **WHEN** Alice requests a thumbnail of a face on an asset she may view
- **THEN** the response is 200 `image/jpeg`, 160 × 160 pixels

#### Scenario: Changed photo

- **WHEN** a photo was turned and its faces are not found again yet
- **THEN** a thumbnail of its faces answers 404, and never shows another person

#### Scenario: Thumbnail the client has

- **WHEN** Alice requests it again with its `ETag` in `If-None-Match`
- **THEN** the response is 304 if she may still view the asset, and 404 if not

#### Scenario: Asset not visible

- **WHEN** Bob requests the thumbnail of a face on Alice's private asset
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Guest denied

- **WHEN** a guest requests the thumbnail of a face on an asset the guest may view
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Link visitor denied

- **WHEN** a link principal requests a face thumbnail
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Person filter for Photos

`PhotoIntelligence::person_assets` SHALL return the IDs of the assets with a face of the person that the principal may view, with identical copies as one, without the trash and without what the principal has hidden, and `not-found` when the person is not visible to the principal (person `view` and the visible-face rule) or face recognition is off. Photos' `person=` filter SHALL be answered only through it.

#### Scenario: Filter by person

- **WHEN** Bob reads the timeline with `person=<Anna>` and Anna's faces are on 30 assets, 12 of them visible to Bob, some only through an album shared with him
- **THEN** he gets exactly those 12 assets

#### Scenario: Guest denied

- **WHEN** a guest reads the timeline with `person=<Anna>`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Invisible person

- **WHEN** Bob filters by a person whose faces are all on assets he may not view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Named face regions round-trip through XMP

Named MWG face regions that Photos parses from a photo's XMP SHALL be stored through `imported_regions`, replacing earlier imported regions of the asset. When faces are detected, a face overlapping an imported region with IoU ≥ 0.5 SHALL be assigned `manual` to the household's person with that name, created if none exists. `named_regions` SHALL return the boxes and names of faces of named persons, for sidecars and export.

#### Scenario: Imported name becomes a person

- **WHEN** a photo whose XMP names a region "Lena" is indexed in an opted-in household and a face is detected in that region
- **THEN** the face is assigned `manual` to a person named "Lena"

#### Scenario: Faces off keeps regions only

- **WHEN** the same photo arrives while face recognition is off
- **THEN** the region is stored, no face is detected, and no person is created until the household opts in

#### Scenario: Rename reaches the sidecar

- **WHEN** person "Lena" is renamed "Lena M."
- **THEN** photo-intelligence asks Photos to rewrite the sidecars of her assets, and `named_regions` returns "Lena M." for them

#### Scenario: Deleted face data leaves the sidecars

- **WHEN** a household admin deletes all face data
- **THEN** imported regions are deleted too, and the affected assets' sidecars are rewritten without face regions

### Requirement: Naming and hiding persons

`PATCH /api/photos/v1/persons/{id}` and MCP `photos_update_person` SHALL accept a JSON Merge Patch with `name` (1 to 100 characters after trimming, or `null`) and `hidden` (boolean), require `edit` on the person, require `If-Match` with the person's revision (428 without it), and publish `dev.stube.photos.person.updated`.

#### Scenario: Name a person

- **WHEN** Alice patches `{"name": "Oma"}`
- **THEN** the response is 200 with `name: "Oma"` and a new `revision`, and `dev.stube.photos.person.updated` was published

#### Scenario: Stale revision

- **WHEN** Bob patches with `If-Match` of an older revision
- **THEN** the response is 412 with problem type `urn:stube:problem:precondition-failed`

#### Scenario: Person the caller does not see

- **WHEN** Bob patches a person who is only in photos he may not view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, whatever `If-Match` says, and nothing changes

#### Scenario: Face recognition off

- **WHEN** Alice patches a person while face recognition is off
- **THEN** the response is 409 with problem type `urn:stube:problem:photos:faces-disabled`

#### Scenario: Invalid name

- **WHEN** the name is 101 characters long, shows nothing, breaks the line or turns the direction of the text around it
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and pointer `/name`

#### Scenario: Guest denied

- **WHEN** a guest patches a person
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and nothing changes

#### Scenario: Retried request

- **WHEN** Alice repeats the patch with the same `Idempotency-Key` and body
- **THEN** the first response is replayed with `Idempotency-Replayed: true` and only one `updated` event exists

#### Scenario: Retried tool call

- **WHEN** an assistant repeats `photos_update_person` with the same `revision` after the first call worked
- **THEN** the tool answers `precondition-failed` and nothing changes: tools that take a revision keep no `Idempotency-Key`, as `photos_update_album`, while `PATCH` supports it

#### Scenario: Retried after access ended

- **WHEN** Bob repeats his patch with the same `Idempotency-Key` after the last photo of the person he could see is no longer shared with him
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, without the name

#### Scenario: Retried after the cover is gone

- **WHEN** Bob repeats his patch with the same `Idempotency-Key`, and he no longer sees the photo that was the person's cover, but another one of that person
- **THEN** the first response is replayed with a cover that he sees

#### Scenario: Last photo deleted at the same moment

- **WHEN** Alice takes a person's name away while Anna deletes the last photo of that person
- **THEN** no person without name and face is left: either the person is deleted, or Alice gets 404 and the name stays

#### Scenario: Same result over REST and MCP

- **WHEN** Alice names a person through REST and another through `photos_update_person` with the same patch
- **THEN** both return a person object of the same shape with the new name

### Requirement: Hidden persons

Hidden persons SHALL be omitted from listings unless `include_hidden=true`, and keep attracting their faces so hidden people do not reappear as new persons.

#### Scenario: Hide a person

- **WHEN** Alice patches `{"hidden": true}`
- **THEN** the list leaves the person out, `include_hidden=true` shows them with their name, and new photos of them make no new person

### Requirement: Merging persons

`POST /api/photos/v1/persons/{id}/merge` with `{"sources": [1 to 50 person IDs]}` and MCP `photos_merge_persons` SHALL move every face of the sources into the target, keep the target's name (or take the first named source's name), remove the sources, publish `dev.stube.photos.person.merged` per source and `updated` for the target. It SHALL require `edit` on the target and every source and support `Idempotency-Key`. Over MCP it is destructive and needs confirmation.

#### Scenario: Merge duplicates

- **WHEN** Alice merges unnamed person B (12 faces) into "Anna" (30 faces)
- **THEN** "Anna" has 42 faces, B returns 404, the moved faces keep their assignment kind, and `dev.stube.photos.person.merged` with `data.into` = Anna's ID was published for B

#### Scenario: Merge into itself

- **WHEN** `sources` contains the target
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and pointer `/sources/0`

#### Scenario: Unknown source

- **WHEN** a source does not exist or the caller cannot see it
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and nothing is merged

#### Scenario: Guest denied

- **WHEN** a guest merges persons
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried request

- **WHEN** the merge is repeated with the same `Idempotency-Key`
- **THEN** the first response is replayed and the faces are moved once

#### Scenario: Faces the caller does not see

- **WHEN** Bob merges two persons whom he sees, and one of them is also in a photo he may not view
- **THEN** that face is moved too, and the response says nothing about it

#### Scenario: Earlier corrections

- **WHEN** B is merged into "Anna", somebody had said that a stranger's face is not B, and that a face of B is not "Anna"
- **THEN** the stranger's face is not put into "Anna" later, and the face of B is Anna's

#### Scenario: MCP confirmation and parity

- **WHEN** an agent calls `photos_merge_persons` with the same arguments Alice used over REST, and the user confirms
- **THEN** the result equals the REST response; without confirmation nothing changes

### Requirement: Splitting a person and reassigning faces

`POST /api/photos/v1/persons/{id}/split` with `{"faces": [1 to 500 face IDs], "name"?}` and MCP `photos_split_person` SHALL make them a `manual` person (201). `PUT /api/photos/v1/faces/{id}/person` with `{"person": ID | null, "name"?}` and MCP `photos_assign_face` SHALL assign a face; `null` detaches and rejects it, and with a `name` makes somebody new. Both take `Idempotency-Key` and SHALL require `edit` on, and the visible-face rule for, everybody involved (else 404) and `view` on the assets.

#### Scenario: Split

- **WHEN** Alice splits 3 faces off "Anna" with `name: "Lena"`
- **THEN** the response is 201 with a new person "Lena" holding those 3 faces as `manual`, and `created` and `updated` events were published

#### Scenario: All faces split off

- **WHEN** Alice splits every face off a person without a name
- **THEN** that person is gone and `deleted` was published; a person with a name stays

#### Scenario: Face not in person

- **WHEN** a listed face belongs to another person
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and pointer `/faces/<index>`

#### Scenario: Face on an invisible asset

- **WHEN** Bob splits a face that is on an asset he may not view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and nothing changes

#### Scenario: Assigning to a person the caller cannot see

- **WHEN** Bob puts `{"person": <Dr. X>}` for a face on an asset he may view, and every face of "Dr. X" is on assets Bob cannot view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, the face is unchanged, and no response or event reveals the name of "Dr. X"

#### Scenario: Not this person

- **WHEN** Alice puts `{"person": null}` for a face wrongly in "Anna"
- **THEN** the face has no person, a rejection for "Anna" is stored, and later clustering never puts it back into "Anna"

#### Scenario: Somebody new from one face

- **WHEN** Alice puts `{"person": null, "name": "Lena"}` for a face that belongs to nobody yet
- **THEN** a new person "Lena" holds that face as `manual`, the answer names her, `created` was published without the name, and repeating the request, with the same `Idempotency-Key` or without one, adds nobody

#### Scenario: A name beside a person

- **WHEN** Alice puts `{"person": <Anna>, "name": "Lena"}` for a face
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and pointer `/name`, and the face is unchanged

#### Scenario: Somebody new from a face the caller cannot see

- **WHEN** Bob puts `{"person": null, "name": "Lena"}` for a face on an asset he may not view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and nobody is added

#### Scenario: Guest denied

- **WHEN** a guest reassigns a face
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried request

- **WHEN** the split is repeated with the same `Idempotency-Key`
- **THEN** the first 201 is replayed and only one new person exists

#### Scenario: Same result over REST and MCP

- **WHEN** Alice assigns a face through REST and the same face back through `photos_assign_face`
- **THEN** both return the face object of the same shape with the requested person

### Requirement: Taking photos off a person

`POST /api/photos/v1/persons/{id}/assets/remove` with `{"assets": [1 to 500 asset IDs]}` and MCP `photos_take_off_person` SHALL detach and reject the person's faces in the named photos and in every copy of them the caller sees, in one transaction, and answer 200 with the named photos that changed. A photo the caller does not see SHALL be left out of the answer like one without the person. It SHALL require `edit` on the person and the visible-face rule, and support `Idempotency-Key`.

#### Scenario: Two copies of one photo

- **WHEN** Alice holds the same photo twice, a face in only one of them is "Anna", and Alice takes the photo that is listed off "Anna"
- **THEN** the face has no person, a rejection is stored, and the photo is no longer among the photos of "Anna"

#### Scenario: A copy that only somebody else sees

- **WHEN** Bob holds another copy of that photo
- **THEN** it stays with "Anna" for Bob, and nothing in the answer tells Alice of it

#### Scenario: Photo the caller may not view

- **WHEN** Bob takes a photo off "Anna" that only Alice sees
- **THEN** the answer is 200 without that photo, as for one that does not exist, and nothing changes

#### Scenario: Guest denied

- **WHEN** a guest takes a photo off a person
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Deleting a person

`DELETE /api/photos/v1/persons/{id}` and MCP `photos_delete_person` SHALL require `delete` on the person (household `manage`), delete the person, its name and all its faces and face embeddings, record a suppression per deleted face, resubmit the affected search documents, publish `dev.stube.photos.person.deleted`, and answer 204. It SHALL support `Idempotency-Key`. Over MCP it is destructive (deletes data) and needs confirmation.

#### Scenario: Delete a person

- **WHEN** Alice deletes person "Ex" with 25 faces
- **THEN** the response is 204, the person and 25 faces are gone, 25 suppressions exist, and searching `Ex` returns none of those photos by name

#### Scenario: Member denied

- **WHEN** Bob, a member without household `manage`, deletes a person he can see
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and nothing is deleted

#### Scenario: Retried request

- **WHEN** Alice repeats the delete with the same `Idempotency-Key`
- **THEN** the first 204 is replayed with `Idempotency-Replayed: true`

#### Scenario: MCP parity with confirmation

- **WHEN** an agent calls `photos_delete_person` for another person and the user confirms
- **THEN** the person is deleted as over REST; without confirmation the tool returns a confirmation request and nothing is deleted

### Requirement: Re-clustering

`POST /api/photos/v1/intelligence/recluster` SHALL require `manage` on `core/household`, `photos:write` and `core:admin`, support `Idempotency-Key`, and answer 202 with a run. A run SHALL drop automatic assignments and unnamed persons without manual faces, keep named persons and manual assignments, cluster all faces again, and reuse a dissolved person's ID for the new person holding most of its former faces. One run per household SHALL be queued or running at a time.

#### Scenario: Re-cluster

- **WHEN** Alice starts a re-cluster in a household with named and unnamed persons
- **THEN** the response is 202, and after completion every named person and every manual assignment still exists, and the run is `completed`

#### Scenario: Already running

- **WHEN** a run is queued or running and Alice starts another
- **THEN** the response is 409 with problem type `urn:stube:problem:photos:recluster-in-progress`

#### Scenario: Member denied

- **WHEN** Bob, a member without `manage`, starts a re-cluster
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried request

- **WHEN** Alice repeats the start with the same `Idempotency-Key`
- **THEN** the first 202 with the same run is replayed

#### Scenario: Run of another household

- **WHEN** a household admin reads a run ID of another household
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Face model change keeps people

When the instance changes `face_model`, the photos module SHALL detect faces again for every asset of every opted-in household with the new model, carry over the person, assignment kind and rejections of each old face to the new face overlapping it with IoU ≥ 0.5, delete the old model's faces per asset as it goes, and cluster remaining pending faces among faces of the new model only.

#### Scenario: Upgrade to the quality face model

- **WHEN** the instance switches from `faces-yunet-sface` to `faces-yunet-auraface` and re-detection completes
- **THEN** every named person still exists with its name, each keeps the faces whose boxes overlap, and no face of the old model remains

### Requirement: Person events

Photo-intelligence SHALL publish `dev.stube.photos.person.created`, `.updated`, `.merged` and `.deleted` with the person's global ID as subject for server-side subscribers only (`client_visible: false`): person `view` does not imply the visible-face rule, so the client event stream SHALL carry no person ID, flag, revision or merge target. No event carries a name. `merged` (for a merge source instead of `deleted`) carries `into`.

#### Scenario: Person changes stay off the client stream

- **WHEN** every face of person "Dr. X" is on assets Bob cannot view, and "Dr. X" is created, renamed, hidden, merged into another person and deleted while Bob is subscribed to the household client event stream
- **THEN** Bob's stream contains no `dev.stube.photos.person.*` event and no ID of "Dr. X" or of its merge target

#### Scenario: Visible person changes also stay off the stream

- **WHEN** a person Bob can see is renamed
- **THEN** Bob's stream contains no person event, and `GET /api/photos/v1/persons/{id}` returns the new name

#### Scenario: Server-side subscribers receive events

- **WHEN** a person is merged into another
- **THEN** a module subscriber matching `dev.stube.photos.person.merged` receives it with `data.into`

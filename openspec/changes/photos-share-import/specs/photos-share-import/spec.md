# Spec Delta

## Purpose

Lets a person share one or several photos or videos from another app into Stube Photos on Android and iOS, choose the account and an optional album they can write to, and have the original files land in their library once each, privately unless they choose otherwise.

## ADDED Requirements

### Requirement: Stube Photos accepts photos and videos from the share sheet

On Android the Photos app SHALL accept `ACTION_SEND` and `ACTION_SEND_MULTIPLE` for `image/*` and `video/*`, and on iOS its Share extension SHALL accept images and movies, one or many. It SHALL NOT appear for any other type, and it SHALL request no new permission to read what was shared.

#### Scenario: Several photos from a chat app

- **WHEN** the person shares three photos from another app and chooses Stube Photos
- **THEN** the confirmation sheet opens with three items and nothing has been sent to any server

#### Scenario: A document is not offered

- **WHEN** the person shares a PDF
- **THEN** Stube Photos is not listed as a target on either platform

#### Scenario: A mixed share keeps only photos and videos

- **WHEN** an Android share carries two photos and one text file
- **THEN** the sheet lists the two photos and says one item is not a photo or video and was left out

#### Scenario: Not signed in

- **WHEN** the person shares photos while no account is signed in
- **THEN** the sheet says to sign in to Stube Photos first, stages nothing and sends nothing

### Requirement: The person confirms the destination before anything leaves the phone

The sheet SHALL name the account, its server and its household, and offer an optional album, before any byte is sent. Dismissing the sheet SHALL send nothing and delete what was staged. Only albums the account may add to SHALL be offered, and the account and household SHALL be those of a signed-in session, never a guess.

#### Scenario: Account and household are named

- **WHEN** the sheet opens for an account named "Anna" on a server in the household "Home"
- **THEN** the sheet shows "Anna", the server's name and "Home" before the confirm button

#### Scenario: Several accounts

- **WHEN** two accounts are signed in and the person picks the second
- **THEN** the album list is that account's list and the batch is bound to that account only

#### Scenario: Dismissed without confirming

- **WHEN** the person closes the sheet
- **THEN** no request is made and the staged copies are deleted

#### Scenario: Denied album list

- **WHEN** reading the account's albums answers 403 `urn:stube:problem:forbidden`
- **THEN** the sheet offers no album, says albums cannot be listed, and the person can still confirm an import without an album

### Requirement: Imports are private unless the person chooses an album, and sharing is never silent

A confirmed import SHALL land in the person's own home space and join no album unless one is chosen. When the chosen album is shared, or its sharing state is unknown, the sheet SHALL say who can see it and require a second explicit acknowledgement. The import SHALL create no share, no link and no permission.

#### Scenario: Private by default

- **WHEN** the person confirms with no album
- **THEN** the files are created in their home space and no album request is made

#### Scenario: A shared album needs a second step

- **WHEN** the person picks an album the server reports as `shared: true`
- **THEN** the confirm button stays disabled until the person acknowledges that everyone who can see the album will see these photos, with their location where the album shows it

#### Scenario: Unknown sharing state is treated as shared

- **WHEN** an album summary arrives without a readable `shared` value
- **THEN** the sheet treats the album as shared and asks for the acknowledgement

#### Scenario: An album the person cannot write to

- **WHEN** an album's `role` is not one that may add photos
- **THEN** the album is not offered

#### Scenario: Denied at add time

- **WHEN** adding to the chosen album answers 404 `urn:stube:problem:not-found` or 403 `urn:stube:problem:forbidden`
- **THEN** the photos stay in the library, the batch says they were not added to that album, and the person can choose another album

### Requirement: Original bytes and metadata are kept exactly

The Photos app SHALL upload the bytes the sender supplied: no re-encoding, resizing, transcoding, metadata removal, metadata addition or rename of content. GPS and other metadata SHALL be present exactly when the supplied file holds them. The app SHALL NOT claim a location it did not receive.

#### Scenario: Byte-identical upload

- **WHEN** a JPEG with GPS EXIF is shared
- **THEN** the BLAKE3 of the uploaded blob equals the BLAKE3 of the file the sender supplied

#### Scenario: Location removed by the sender or the system

- **WHEN** the supplied file has no GPS because the sender's picker or the system redacted it
- **THEN** the app uploads it as is, and the guide and the sheet's help say the sender or system may remove location

#### Scenario: HEIC stays HEIC

- **WHEN** the sender supplies a HEIC file
- **THEN** the library file is that HEIC with its original extension and media type

#### Scenario: Live Photo companion not supplied

- **WHEN** the system supplies only the still of a Live Photo
- **THEN** the still is imported as a photo and no motion clip is invented or searched for

### Requirement: Only exact copies are treated as duplicates

Before uploading, the app SHALL treat an item as already present only when its BLAKE3 equals content the account holds: another item in the same share, an asset in the account's library, or a blob the account references. No similarity, name, size or date match SHALL decide it.

#### Scenario: Same bytes twice in one share

- **WHEN** two shared items have the same BLAKE3
- **THEN** one file is uploaded and linked, and the batch reports one duplicate left out

#### Scenario: Already in the library

- **WHEN** `POST /api/photos/v1/assets/lookup` returns an asset for the item's hash
- **THEN** no upload and no Files entry is made, and when an album was chosen that asset is added to it

#### Scenario: Blob held but no asset

- **WHEN** the library lookup finds nothing and `POST /api/v1/blobs/check` reports the hash present
- **THEN** the file is created from the claim without sending bytes

#### Scenario: Similar but different photo

- **WHEN** two photos look alike but differ in a single byte
- **THEN** both are imported

#### Scenario: Denied lookup

- **WHEN** the lookup answers 403 `urn:stube:problem:forbidden`
- **THEN** the batch pauses with the reason `access`, sends no bytes, and no item is marked done

### Requirement: A confirmed import is queued durably and resumes

After confirmation the batch SHALL be written to a durable per-account queue before the first upload request, and SHALL survive the app being killed, the phone restarting and a sign-in refresh. Work SHALL resume when the app next runs and, where the operating system allows it, in the background. The queue SHALL show what is waiting and why.

#### Scenario: Killed mid-upload

- **WHEN** the app is killed halfway through an append
- **THEN** the next run asks the server where the upload is and continues from that offset

#### Scenario: No network

- **WHEN** the person confirms with no connection
- **THEN** the batch is queued as waiting for the network and uploads when a connection returns

#### Scenario: iOS extension ended early

- **WHEN** the extension was terminated after staging but before the person confirmed
- **THEN** the unconfirmed batch is never uploaded and is deleted after 24 hours

#### Scenario: Background limits

- **WHEN** the operating system does not give the app background time
- **THEN** the batch shows "Will continue when you open Stube Photos" and loses nothing

### Requirement: Accounts and households never mix

A batch SHALL be bound at confirmation to one server, account and household, and SHALL only ever be sent with that account's session in that household. Switching the active account or household SHALL neither redirect nor drop it. Signing the account out SHALL cancel its batches and delete their staging.

#### Scenario: Active account changes

- **WHEN** a batch is queued for account A and the person switches the app to account B
- **THEN** the batch continues for A, or waits if A's session is unavailable, and nothing is sent with B's token

#### Scenario: Household does not match

- **WHEN** the batch's household differs from the household of the session that would send it
- **THEN** the batch waits with "Switch back to <household> to finish" and sends nothing

#### Scenario: Sign-out

- **WHEN** the person signs the account out
- **THEN** its queued batches are cancelled, in-flight uploads are aborted, and its staging and the extension's snapshot entries are deleted

#### Scenario: Missing scope

- **WHEN** an upload or link answers 403 `urn:stube:problem:forbidden` because the token lacks `core:write` or `files:write`
- **THEN** the batch pauses with the reason `access` and offers sign-in again, and no other account is tried

### Requirement: Staging is bounded and cancelling cleans up

Staged copies SHALL stay inside the app's private storage, SHALL be limited in item count and total bytes, SHALL be refused when the phone lacks free space, and SHALL be deleted when the batch finishes, is cancelled or is not confirmed within 24 hours. Cancelling SHALL abort in-flight uploads.

#### Scenario: Too many items

- **WHEN** a share carries more items than the cap
- **THEN** the first items up to the cap are staged and the sheet says how many were left out

#### Scenario: Phone storage full

- **WHEN** copying an item would leave less than the free-space floor
- **THEN** that item is marked "Not enough space on this phone" and the others continue

#### Scenario: Cancel mid-upload

- **WHEN** the person cancels a running batch
- **THEN** in-flight uploads are aborted with `DELETE /api/v1/uploads/{upload_id}`, staging is deleted, and files already linked stay in the library

#### Scenario: Orphaned staging

- **WHEN** staged files exist with no batch row after 24 hours
- **THEN** the next start deletes them

### Requirement: A retry never duplicates a file or an album entry

Every creating request SHALL carry an `Idempotency-Key` stored before it is sent, and a retried upload, link or album add SHALL be safe to repeat. A lost response SHALL end with the file in Files once and in the album once.

#### Scenario: Lost link response

- **WHEN** `POST /api/files/v1/files` succeeded but its response was lost and the app retries with the same `Idempotency-Key`
- **THEN** the server returns the stored response and the folder holds the file once

#### Scenario: Same name and same content

- **WHEN** creating a file answers 409 `urn:stube:problem:files:name-conflict` and the `existing` file's `blake3` equals the item's
- **THEN** the existing file is recorded as the item and nothing is created

#### Scenario: Same name and different content

- **WHEN** the `existing` file's `blake3` differs
- **THEN** the item is created again with `on_conflict: "rename"`

#### Scenario: Album add repeated

- **WHEN** the same add is sent again with the same `Idempotency-Key`, or the server answers `already-present`
- **THEN** the album holds the photo once and the item counts as added

#### Scenario: Reused key for different content

- **WHEN** the server answers 422 `urn:stube:problem:idempotency-key-reused`
- **THEN** the app uses a new key once and records the event as a client fault

### Requirement: Failures are named and the person can act

Each failure SHALL be shown on the item or batch with its cause in plain words and the next step, and SHALL never leave an item marked done that is not in the library. Quota, size, rate, network, session and storage problems SHALL map as in `mobile-apps` D17.

#### Scenario: Out of space on the server

- **WHEN** an upload answers 507 `urn:stube:problem:insufficient-storage` with a scope
- **THEN** the batch pauses naming the exhausted scope and resumes when a retry succeeds

#### Scenario: File too large

- **WHEN** an upload answers 413 `urn:stube:problem:payload-too-large`
- **THEN** that item is skipped with the server's limit and the others continue

#### Scenario: Signed out meanwhile

- **WHEN** a refresh and replay both answer 401 `urn:stube:problem:unauthenticated`
- **THEN** the batch waits for sign-in and keeps its staging until the 7-day limit

#### Scenario: Unreadable shared file

- **WHEN** the system cannot open a shared item
- **THEN** that item is marked unreadable, the rest continue, and nothing partial is uploaded

#### Scenario: Expired batch

- **WHEN** an item has waited 7 days
- **THEN** it is marked "Expired", its staging is deleted and the person can share it again

### Requirement: Album membership waits for the library asset

When an album was chosen, the app SHALL add a photo only after Photos has made its asset, found by hash with the lookup route, and SHALL keep waiting in the queue, within a bound, when it does not exist yet. The person SHALL see "Added to the library" separately from "Added to the album".

#### Scenario: Asset appears after a short wait

- **WHEN** the asset is not found right after the file is created and is found 20 seconds later
- **THEN** the photo is added to the album once

#### Scenario: Asset never appears

- **WHEN** no asset exists after 24 hours
- **THEN** the item stays in the library as a file, the album step ends as "Not added to the album", and nothing is retried silently afterwards

#### Scenario: Photos module off

- **WHEN** the household has the Photos module off
- **THEN** the sheet is not offered and nothing is staged

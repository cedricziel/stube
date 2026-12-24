# Desktop folder sync

## Purpose

Let a household member edit existing files offline and reconcile both drafts safely on return.

## ADDED Requirements

### Requirement: Know which files are available offline

The client SHALL let a signed-in member pair one managed home folder with a new empty local folder, explain local retention and exclusions before confirmation, and distinguish verified copies, pending edits and items needing attention.

#### Scenario: Leave home with a copy

- **WHEN** a member pairs a folder with an itinerary and a nested folder
- **THEN** the itinerary opens offline in its normal editor after verification and the nested folder is explicitly excluded

#### Scenario: Folder access denied

- **WHEN** a member tries to pair a hidden folder and receives HTTP 404 with RFC 9457 type `urn:stube:problem:not-found`
- **THEN** the client discloses no contents and creates no pairing

### Requirement: Edits travel safely in both directions

The client SHALL reconcile edits automatically while running, preserve pending work across restarts and show the last successful check. It SHALL never silently discard changed contents or propagate deletion.

#### Scenario: Edit offline and reconnect

- **WHEN** the member saves changes offline, restarts and reconnects with the server draft unchanged
- **THEN** Files shows the edited document and the client reports success only after verifying the result

#### Scenario: Lost response

- **WHEN** the response is lost, the member edits again and the client restarts
- **THEN** the retry uses the exact original bytes, precondition and Idempotency-Key, only one replacement is recorded and any subsequent local edit remains pending

#### Scenario: Edit in Files

- **WHEN** a member edits the document in Files while the local copy is unchanged
- **THEN** opening the laptop copy after sync shows the new contents

#### Scenario: Two people edit

- **WHEN** both drafts change, including a late rejection with HTTP 412 and RFC 9457 type `urn:stube:problem:precondition-failed`
- **THEN** both drafts remain available separately and publication waits for the member to confirm the chosen contents against the reviewed server draft

#### Scenario: Missing file

- **WHEN** either copy disappears or moves
- **THEN** the surviving copy remains untouched and the client identifies the item requiring attention

#### Scenario: No longer allowed

- **WHEN** reconciliation encounters HTTP 403 with RFC 9457 type `urn:stube:problem:forbidden` or HTTP 404 with type `urn:stube:problem:not-found`
- **THEN** transfers for the affected item stop, no additional remote contents are revealed and the member can locate their local draft

#### Scenario: Disconnect while offline

- **WHEN** the member disconnects a pairing with pending local changes and later reconnects to the network
- **THEN** both copies remain, the member is warned about unsent edits and no further transfer occurs

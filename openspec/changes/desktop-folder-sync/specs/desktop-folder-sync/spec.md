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

#### Scenario: Files changes during a download

- **WHEN** Files publishes a newer revision between listing and download and the received bytes match that fresh node
- **THEN** the client discards them, leaves the local copy unchanged, reports that it will check again and installs the new revision on the next pass

#### Scenario: Two people edit

- **WHEN** both drafts change, including a late rejection with HTTP 412 and RFC 9457 type `urn:stube:problem:precondition-failed`
- **THEN** both drafts remain available separately and publication waits for the member to confirm the chosen contents against the reviewed server draft

#### Scenario: Missing file

- **WHEN** either copy disappears or moves
- **THEN** the surviving copy remains untouched and the client identifies the item requiring attention

#### Scenario: No longer allowed

- **WHEN** reconciliation encounters HTTP 403 with RFC 9457 type `urn:stube:problem:forbidden` or HTTP 404 with type `urn:stube:problem:not-found`
- **THEN** transfers for the affected item stop, no additional remote contents are revealed and the member can locate their local draft

#### Scenario: Refused final write and restored access

- **WHEN** the final content replacement with `If-Match` (plain `{blob}` body) or final file or folder creation returns HTTP 403 `urn:stube:problem:forbidden` or HTTP 404 `urn:stube:problem:not-found`
- **THEN** the client durably replaces only the pending `Idempotency-Key` and preserves the snapshot bytes plus each request's original fields: the `{blob}` body and `If-Match` for content replacement, `parent`, `name`, `blob` and `on_conflict: fail` for file creation, and `parent` and `name` for folder creation
- **AND** the client rethrows the denial and retries nothing in that pass; when access is restored on a later check it publishes the original snapshot once under the fresh key and original precondition without duplicating or overwriting the document, while any later local edit remains pending

#### Scenario: Locked or uncertain final write

- **WHEN** the final content replacement with `If-Match` or final file creation returns HTTP 409 `urn:stube:problem:files:locked`
- **THEN** the client renews and persists the pending `Idempotency-Key` before leaving the item pending for the next pass (folder creation does not currently emit `files:locked`)
- **AND** generic HTTP 409, HTTP 408, HTTP 429, timeout, lost response and transport errors keep the original key and stored snapshot

#### Scenario: Disconnect while offline

- **WHEN** the member disconnects a pairing with pending local changes and later reconnects to the network
- **THEN** both copies remain, the member is warned about unsent edits and no further transfer occurs

### Requirement: Pair and monitor from a Linux window

The Linux app SHALL let a member connect over HTTPS using the existing system browser PKCE flow with credentials kept in memory, select a managed Home folder, and confirm a new private local copy after reading retention and exclusions. It SHALL bind the journal to the origin and the member's account and household, report progress and check every 30 seconds while open.

#### Scenario: Check an offline copy

- **WHEN** a member confirms an eligible folder and later reconnects to the same Home
- **THEN** the window shows the local location, verification results and conflicts, retaining both drafts and reusing pending request keys

#### Scenario: Access ends

- **WHEN** a check returns HTTP 403 with RFC 9457 type `urn:stube:problem:forbidden` or HTTP 404 with type `urn:stube:problem:not-found`
- **THEN** automatic checks stop, remote results disappear and local copies remain

#### Scenario: Another Home

- **WHEN** a different Home or server is connected
- **THEN** the app neither reveals the previous journal nor transfers its contents

### Requirement: Recover from temporary network failures

For network interruptions while syncing with a valid token, the Linux command and window SHALL share one narrow temporary-failure rule. A pass that ends with a transport failure, TLS handshake break, timeout, or HTTP 408, 429 or 5xx SHALL preserve the pairing and pending drafts and retry on the next scheduled check. Non-upload Files requests without progress for 60 seconds SHALL abort as temporary failures; uploads keep their existing transfer deadlines.

#### Scenario: Handshake break or timeout while running

- **WHEN** a check with a valid token ends with a TLS handshake failure or a timeout
- **THEN** the command and window keep the pairing and pending drafts and check again on the next scheduled pass

#### Scenario: Server stops answering

- **WHEN** a non-upload Files request makes no progress for 60 seconds, including while waiting for headers, body or a TLS handshake
- **THEN** the client stops waiting, closes the connection when the transport can abort it, reports a temporary failure, keeps pending drafts and request keys, and retries or reuses them on the next scheduled check
- **AND** when response headers already reported HTTP 401 `urn:stube:problem:unauthenticated`, 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`, a stalled body remains that terminal denial without reporting success or retrying

#### Scenario: Network returns

- **WHEN** the next scheduled check succeeds after a temporary network failure
- **THEN** the pending edit is published once with its original snapshot, precondition and Idempotency-Key

### Requirement: Recover a Linux token lookup from one timed-out refresh

The Linux desktop transport SHALL coordinate token lookups in `BoundClient.forManager` with one shared in-flight lookup, leaving `TokenManager` unchanged. It SHALL call `accessTokenFor` once more immediately only for an eligible first timed-out refresh as defined in the scenarios, and SHALL do no immediate retry for any other failure.

#### Scenario: Timed-out refresh recovers immediately

- **WHEN** a lookup starts a refresh that times out after the access token expired, with no earlier failure since the last token, the same household and less than 35 seconds elapsed on both clocks
- **THEN** the desktop transport calls `accessTokenFor` exactly once more with the stored refresh token, and when that succeeds sends the original authorized request once with the new token
- **AND** concurrent callers share that lookup and its single retry

#### Scenario: Immediate retry failure stops

- **WHEN** the immediate retry ends in a timeout, transport error, HTTP 503, malformed success, `invalid_grant` or another changed household
- **THEN** the transport latches `SignedOut`, sends no request from that lookup and makes no further refresh attempt from later sends
- **AND** local copies and pending drafts remain intact

#### Scenario: Ineligible timeout stops without retry

- **WHEN** a timeout is ineligible because an earlier unreachable or other failure occurred since the last token, either clock has reached 35 seconds, or the household differs
- **THEN** the transport latches `SignedOut`, retries no refresh, sends no request from that lookup and makes no further refresh attempt from later sends
- **AND** local copies and pending drafts remain intact

#### Scenario: Repeated offline refresh still recovers

- **WHEN** refresh cannot reach the server one or more times before receiving an answer
- **THEN** the transport reports the existing temporary offline failure without latching `SignedOut` and tries again on the next send
- **AND** after a successful token, a later timeout is again eligible for its one immediate retry

#### Scenario: Refused or revoked refresh is not retried

- **WHEN** the first refresh answer is HTTP 503 or `invalid_grant`
- **THEN** the transport sends one token request, sends no Files request and does not perform the timed-out refresh retry
- **AND** a failure thrown by the first lookup counts as an earlier failure, is rethrown unchanged and prevents a later timeout retry

#### Scenario: Timeout recovery publishes a queued edit once

- **WHEN** the one immediate retry succeeds while a paired local document has a queued edit
- **THEN** the client keeps the pairing and publishes the edit once with its original snapshot, precondition and Idempotency-Key

#### Scenario: Upload deadline wins during token lookup

- **WHEN** an upload request's abort trigger or deadline completes while its token lookup is still running
- **THEN** the transport sends no upload request after the trigger fires, preserves the upload draft and does not extend the uploader deadline

### Requirement: Say when there is no room

When the server answers 507, the Linux app SHALL say whether the person's, the household's or the server's storage is full, what to do, and that the edit stays on the computer. It SHALL keep retrying as before.

#### Scenario: Upload without room

- **WHEN** an upload of an edit returns 507 `urn:stube:problem:insufficient-storage`
- **THEN** its line says the upload is pending, names the level from `scope` and keeps the pending copy

#### Scenario: A reviewed Mac edit without room

- **WHEN** Hub for Mac sends a reviewed edit and the server answers `insufficient-storage` to the upload or the replacement
- **THEN** Hub says that the edit stays on the Mac and which storage is full, in the words of an upload
- **AND** the edit can be reviewed and sent again after room was made

### Requirement: Stop on permanent failures and loss of access

The Linux command and window SHALL stop automatic checks without sending when tokens are revoked or missing, the account or household changes, the local folder was replaced, a pending draft is corrupt, certificate verification fails, downloaded content fails verification without a proven new revision, or Files denies access.

#### Scenario: Permanent failure or loss of access

- **WHEN** tokens are revoked or missing, the account or household changes, the local folder was replaced, a pending draft is corrupt, certificate verification fails, or Files answers HTTP 401 `urn:stube:problem:unauthenticated`, 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** automatic checks stop and no further transfer occurs

#### Scenario: Unproven download mismatch

- **WHEN** downloaded bytes do not match the listed digest and a fresh file answer does not prove the same document at a higher known content version with a matching BLAKE3 digest
- **THEN** automatic checks stop without installing the bytes or changing the local copy

### Requirement: Retain queued copies when transfers end

The client SHALL stop the current pass on upload denial and preserve queued document bytes outside the pairing before disconnecting.

#### Scenario: An upload is denied

- **WHEN** an upload returns HTTP 403 with RFC 9457 type `urn:stube:problem:forbidden`
- **THEN** no further items transfer and the client keeps the pending snapshot

#### Scenario: Disconnect after another edit

- **WHEN** the local document has been edited again since an upload was queued
- **THEN** disconnect leaves the newer local file in place and retains the queued version as a private ordinary file without contacting Files

### Requirement: Choose a visible private Linux destination

A member SHALL be able to name a new folder directly inside their Linux home before pairing. The client SHALL refuse links, occupied names, ambiguous paths and replacements of the selected folder. It SHALL open the folder in the file manager only on a local user action.

#### Scenario: Name the local copy

- **WHEN** a member types a free local name and confirms
- **THEN** the app creates a private folder there and makes verified files accessible in the file manager

#### Scenario: Destination already exists or was replaced

- **WHEN** the chosen name is occupied, linked or points at a different directory on return
- **THEN** the app stops without adopting or sending any of its contents

#### Scenario: Access denied before creation

- **WHEN** Files refuses the listing with HTTP 404 and RFC 9457 type `urn:stube:problem:not-found`
- **THEN** neither the requested directory nor a pairing journal is created

### Requirement: Review both drafts without the terminal

The Linux window SHALL let the member save the current Files draft separately and publish the chosen local contents only after explicit confirmation against the reviewed version.

#### Scenario: Another edit during review

- **WHEN** a member saves a comparison copy and Files changes before confirmation
- **THEN** the window requires a new comparison and preserves the local file and earlier comparison

#### Scenario: Access revoked during review

- **WHEN** comparison returns HTTP 403 with RFC 9457 type `urn:stube:problem:forbidden`
- **THEN** the window clears the comparison action and stops checks without downloading another copy

### Requirement: Expand a pairing only after local consent

The window SHALL leave new files and folders outside a new pairing until the member confirms that eligible existing local documents and future additions will be sent. It SHALL show when this mode persists and explain how to stop it.

#### Scenario: Approve additions

- **WHEN** a member opens the choice and cancels
- **THEN** the pairing remains unchanged
- **WHEN** the member confirms on the laptop
- **THEN** new eligible documents and folders sync in both directions after a fresh authorized listing

#### Scenario: Denied while confirming

- **WHEN** Files refuses the check with HTTP 403 and RFC 9457 type `urn:stube:problem:forbidden`
- **THEN** the window stops without sending local additions

### Requirement: First offline copy inside Mac Hub

Mac Hub SHALL let a signed-in member choose a managed folder directly in Home and confirm a fresh private destination inside Hub's sandbox. It SHALL show progress, retain the pairing across launches for that account and household, and let the member open the folder in Finder or stop without removing files. This first pass SHALL receive eligible direct documents only, never upload, delete or overwrite edits. Only an authorized current observation may be reported to Files.

#### Scenario: Confirm and check an offline copy

- **WHEN** a member confirms a Home folder on Mac
- **THEN** Hub checks membership in Home again, installs only verified documents up to 16 MiB and reports checked only when every document matches
- **AND** an excluded or different entry prevents a complete report and both drafts remain available

#### Scenario: Stop or lose access

- **WHEN** the member stops during a download, changes household, or Files denies access with HTTP 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** no further documents are installed or fetched and no success is reported
- **AND** stopping forgets the pairing while retaining local files including unsent edits

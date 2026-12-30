# Nextcloud folder import

## Purpose

Let a household member judge whether Stube can hold a folder they rely on while continuing to use Nextcloud.

## ADDED Requirements

### Requirement: Preview a single folder safely

The client SHALL keep Nextcloud read-only throughout the trial and require explicit confirmation of the source, Stube account, household and new home folder before creating anything in Files. It SHALL show counts, known bytes, space available when known, unreadable entries, unsupported names and exclusions. Unknown sizes or inaccessible subtrees SHALL be visible as gaps.

#### Scenario: Decide against the move

- **WHEN** a member previews Holiday with two pictures, an empty folder and one inaccessible subfolder and cancels
- **THEN** the preview names the gap, excludes sharing and prior versions and leaves both libraries unchanged

#### Scenario: Access denied

- **WHEN** Nextcloud refuses the selected root or Stube refuses the required scope
- **THEN** the client stops without copying, distinguishes the source refusal from a Stube 403 `urn:stube:problem:forbidden` and offers sign-in for the affected account

### Requirement: Make a verified copy that can be resumed

The client SHALL copy only confirmed items, preserve relative paths, empty folders and available file modification times, and never replace existing content. It SHALL allow the same member to resume on the same computer. A receipt SHALL distinguish verified, skipped, failed and remaining entries with reasons and next actions. Only matching source and stored content hashes for the expected path may count as verified. Any unresolved entry or gap SHALL prevent an all-clear result.

#### Scenario: Finish after losing the connection

- **WHEN** the connection drops after one verified photo and a member resumes the trial
- **THEN** the first photo stays in place without reupload, the second is copied and the receipt opens the destination in Files with the original dates and empty folder intact

#### Scenario: A creation response was lost

- **WHEN** a folder or file creation is retried with the same Idempotency-Key
- **THEN** the original result identifies the same item and the receipt counts it once

#### Scenario: A file cannot be verified

- **WHEN** the source changes during copying or the stored bytes disagree
- **THEN** the receipt identifies the affected path as unverified, preserves both libraries and offers a fresh preview

#### Scenario: A name is taken or space runs out

- **WHEN** Stube returns 409 `urn:stube:problem:files:name-conflict` or 507 `urn:stube:problem:insufficient-storage`
- **THEN** the member sees which path needs another destination or more space and can keep earlier verified copies

#### Scenario: Access changes during a trial

- **WHEN** the source denies a read, Stube denies a write or verification with 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`, or a different household or account opens the client
- **THEN** no further transfer occurs, the denied item gains no verified status and a different principal cannot see or resume the trial

#### Scenario: Find the result from either client

- **WHEN** the same member lists the destination with GET /api/files/v1/folders/{id}/children and files_list
- **THEN** both show the same names, sizes and hashes and neither exposes the private folder to an uninvited household member

### Requirement: Keep the destination private while copying

The importer SHALL stop before continuing into a shared destination, even when the member still owns it. Files SHALL honor the optional `private_home_only` condition on file and folder creation identically for REST and MCP. With the condition set, Files SHALL require the caller's own Home and no other reader through direct, inherited, group or link access at creation. Uncertain privacy SHALL block creation.

#### Scenario: Another person gains access during a pause

- **WHEN** a parent folder is shared before resume or a link is created during transfer
- **THEN** the client stops, identifies the affected destination, warns that earlier copies may now be visible and offers a fresh private destination without changing anyone's shares
- **AND** if sharing precedes the guarded write, both REST and MCP refuse with 403 `urn:stube:problem:forbidden` and no new item appears

#### Scenario: A private creation is retried

- **WHEN** the owner creates an item in a private Home folder through either surface and repeats the same request with its original Idempotency-Key
- **THEN** both surfaces enforce the same condition and each retry returns its original result without another copy

#### Scenario: A group gains a reader during creation

- **WHEN** adding another reader to a group with inherited access races a guarded file or folder creation
- **THEN** REST and MCP SHALL hold the same lock through privacy validation and creation, serializing both with the membership change
- **AND** if membership commits first, creation fails with 403 `urn:stube:problem:forbidden` and no item appears

#### Scenario: Check a saved destination before transferring bytes

- **WHEN** the owner requests GET /nodes/{id}?private_home_only=true
- **THEN** Files SHALL confirm sole access in their Home with the header Stube-Private-Home: true or refuse a visible shared node with 403 `urn:stube:problem:forbidden`
- **AND** an invisible node returns 404 `urn:stube:problem:not-found` and missing confirmation prevents upload

#### Scenario: An MCP retry after revocation

- **WHEN** a caller retries a private creation after losing view of the item
- **THEN** the tool SHALL reauthorize before disclosing the stored result, returning 404 `urn:stube:problem:not-found` for the hidden item without a second creation
- **AND** an opted-in keyed creation SHALL save the result in its write transaction so a completion failure rolls the mutation back

#### Scenario: Recover only the guarded node this key created

- **WHEN** the server stops after committing a guarded file reference but before publishing its metadata
- **THEN** the same REST key SHALL recover that exact node, recheck private access and publish it once
- **AND** a different key SHALL never adopt an unfinished node by name or hash

#### Scenario: A share changes after a keyed creation

- **WHEN** a private folder or file gains a reader after creation and the owner retries its key
- **THEN** both REST and MCP SHALL refuse the retry without disclosing the stored result

#### Scenario: Another change advances the row before settlement

- **WHEN** a subtree update bumps the row version before a guarded creation finishes
- **THEN** the original retry SHALL still publish metadata once and an ordinary request SHALL NOT settle the unfinished file
- **AND** ordinary create-with-replacement, content PUT and WebDAV PUT SHALL refuse replacement until the guarded retry publishes the file

### Requirement: Inspect a synced folder in Files web

Files web SHALL let a member with a read-only directory picker preview one locally synced Nextcloud folder without sending any source data to Stube or requesting Nextcloud credentials. It SHALL distinguish local coverage from the remote library and show known size, file and folder counts, exclusions, unreadable paths and unknown capacity.

#### Scenario: Inspect and close

- **WHEN** a member previews a synced folder containing a file, an empty directory and an inaccessible subtree
- **THEN** the browser counts the readable entries including the root, names the gap and explains that shares, history and unsynced items are outside the preview
- **AND** closing the preview leaves both libraries unchanged

#### Scenario: Permission refused during enumeration

- **WHEN** the picker or root listing denies access
- **THEN** no partial results appear and the member can retry without exposing the underlying exception or sending data

#### Scenario: Stop inspecting

- **WHEN** the member closes the dialog or the session ends during enumeration
- **THEN** the client stops before the next read and discards late results

### Requirement: Confirm a private copy from the synced folder

Files web SHALL require explicit consent for the displayed source, account, household and new Home folder. The client SHALL reconcile each selected item against private Files metadata and the parent listing, preserve modification times and empty directories, and report gaps separately. It SHALL stop at the first uncertain result and distinguish failed and remaining entries.

#### Scenario: Confirm and retry a lost response

- **WHEN** a signed-in member confirms a private copy and the reply to a guarded create is lost
- **THEN** retry in the open dialog rechecks the private path and repeats the create with the original Idempotency-Key, without uploading verified files again
- **AND** the member can open the same folder and see the same entries as files_list

#### Scenario: Destination becomes shared

- **WHEN** access changes before the next file and Files denies the private read or write with 403 urn:stube:problem:forbidden or hides the node with 404 urn:stube:problem:not-found
- **THEN** no further transfer starts, the member is warned that earlier copies may be visible, and the receipt leaves later entries unverified

#### Scenario: The source or copy no longer matches

- **WHEN** a file changes after selection or the listed identity, path, date, size or digest differs
- **THEN** the receipt marks the entry unverified and asks for a fresh preview without replacing anything

### Requirement: Resume an interrupted copy in the same browser

After consent Files web SHALL retain progress across restart without saving source handles, file names, credentials or bytes. It SHALL require a matching source, destination, origin, account, Home and household and recheck private access. A user SHALL be able to forget local progress without deleting copies.

#### Scenario: Reopen after losing a create reply

- **WHEN** a member reselects an unchanged folder after closing the dialog during creation and confirms resume
- **THEN** the browser rechecks private access and retries the lost create with the original Idempotency-Key, verifies the same files without reupload and clears the local record on completion

#### Scenario: Another account or changed source

- **WHEN** another account opens the same named folder or the original member selects different bytes with the same file metadata
- **THEN** the other account sees no saved progress and the changed source cannot resume the original transfer

#### Scenario: Revoke access or forget progress

- **WHEN** the server refuses the saved private path with 403 urn:stube:problem:forbidden or 404 urn:stube:problem:not-found
- **THEN** no further upload starts and the member can forget the record without changing either library

### Requirement: Finish a trial from a local folder ZIP inside General

General’s verified Files window SHALL accept a single Nextcloud folder ZIP via the system document picker with read access only and SHALL complete preview, consent, retry and verification without an external browser. It SHALL make snapshot coverage and size limits explicit. The same guarded writes and Files listing checks apply as on web.

#### Scenario: An exported folder and an empty child

- **WHEN** a signed-in member chooses a ZIP containing one directory with a file and an empty child
- **THEN** the app shows the folder, known size, exclusions and children before consent, and can verify the same private copy from the Files listing available to REST and files_list

#### Scenario: A folder with many items

- **WHEN** a folder of hundreds of items is being copied or verified
- **THEN** the counts, Stop and Retry copy stay in view, and the progress of each item is closed until the member opens it

#### Scenario: Invalid archive or denied picker

- **WHEN** selection is cancelled, local access is denied or the ZIP contains an unsafe or ambiguous path, a link, multiple roots, encryption, corrupt bytes or exceeds a size or item limit
- **THEN** the app sends no source data, creates nothing and offers another selection without opening a browser
- **AND** when a ZIP is refused, the app names the applicable limit or problem in plain words, never shows a raw parser error and offers a next step for making or choosing another ZIP

#### Scenario: Access revoked during the trial

- **WHEN** private access to the destination is refused with 403 urn:stube:problem:forbidden or 404 urn:stube:problem:not-found
- **THEN** the app stops and leaves unverified entries visible without attempting an ordinary upload

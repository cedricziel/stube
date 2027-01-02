# Spec Delta

## Purpose

Let a household collect private files from guests and stop accepting them centrally.

## ADDED Requirements

### Requirement: Upload-only requests

Files SHALL support an expiring folder link whose only permission is submission
to that exact folder. The uploader relation SHALL accept only link subjects.
It SHALL confer no visibility, inherited access, edit, deletion or sharing.

#### Scenario: Issue a request

- **WHEN** a caller with share and edit creates an uploader link and retries with the same Idempotency-Key
- **THEN** both replies contain the same fragment secret and expiry, and redemption and subsequent lookup grant only files:submit

#### Scenario: Refuse escalation

- **WHEN** a viewer requests an uploader link on a visible folder
- **THEN** return 403 urn:stube:problem:forbidden

#### Scenario: Refuse member role

- **WHEN** a sharer assigns uploader to an account through member sharing
- **THEN** return 400 urn:stube:problem:validation and preserve any existing share

### Requirement: Blind submission

A guest SHALL be able to submit a file from a cookie-free public page. Files
SHALL preserve both submissions under distinct names and return no node metadata.

#### Scenario: Two guests

- **WHEN** two guests send different bytes named form.pdf and one retries with the same Idempotency-Key and body
- **THEN** both see acknowledgement, and the owner finds exactly two readable files

#### Scenario: No reads

- **WHEN** either guest lists children, downloads either known file or requests a folder archive
- **THEN** each request returns 403 urn:stube:problem:forbidden

#### Scenario: Wrong destination

- **WHEN** a guest submits to a different folder or household
- **THEN** return 404 urn:stube:problem:not-found without creating a file

### Requirement: A live request stays revocable

The creator's list SHALL keep an upload request whose folder they cannot see,
including one in the trash, titled "Unavailable folder" without the folder's name.

#### Scenario: Folder out of sight

- **WHEN** the creator lists active requests and the folder of one no longer resolves for them
- **THEN** the request is listed as Unavailable folder and can be revoked

### Requirement: Stop collection

The owner SHALL be able to review live requests across folders and revoke one
without disclosing secrets, deleting files or needing household administration.

#### Scenario: Review and revoke

- **WHEN** the creator lists active requests, revokes one and retries with the same Idempotency-Key
- **THEN** the request disappears, both revocations return 204 and accepted files remain

#### Scenario: Isolated list

- **WHEN** another member lists their own requests
- **THEN** no request from the creator appears and a link caller receives 403 urn:stube:problem:forbidden

#### Scenario: Closed request

- **WHEN** a revoked or expired request is used again
- **THEN** redemption returns 404 urn:stube:problem:not-found and a previously issued bearer receives 401 urn:stube:problem:unauthenticated

#### Scenario: Creator list parity

- **WHEN** a caller with matching module access uses GET /api/v1/share-links?mine=true and core_list_my_links
- **THEN** both return the same live links without secrets and the tool excludes modules outside its approved scopes

#### Scenario: Manager cannot grant missing edit access

- **WHEN** a caller with share and view but no edit requests an upload link
- **THEN** return 403 urn:stube:problem:forbidden

#### Scenario: Creator loses sharing rights

- **WHEN** the creator loses share permission and revokes their request by id
- **THEN** return 204 without disclosing the folder or its contents
- **AND** a different viewer without share receives 403 urn:stube:problem:forbidden

### Requirement: Bounded requests

Each upload link SHALL accept at most 500 files, 500 MiB and 60 files a minute,
links that already exist included. Bytes on the way SHALL count like stored ones.
The count SHALL be checked and recorded in the transaction that publishes the file.
A full link SHALL answer 507 without saying how much it took. An upload that fits
only once another on the way has ended SHALL answer 429 with Retry-After. A refusal
SHALL NOT be replayed to a retry.

#### Scenario: Uploads at the edge of the budget

- **WHEN** a link has room for one file and four are submitted at once
- **THEN** one is stored and the others return 507 urn:stube:problem:insufficient-storage, or 429 while that one is on the way

#### Scenario: A storage is full

- **WHEN** a submission does not fit because an account, the household or the server is full
- **THEN** the guest gets 507 urn:stube:problem:insufficient-storage without a `scope`, which would say which of the three it is

#### Scenario: Refused upload

- **WHEN** a submission is refused because the link is full or the folder is locked
- **THEN** no blob is stored for it

#### Scenario: No room for a guest in Hub

- **WHEN** a submission from Hub returns 507
- **THEN** Hub says that the request can't take any more files right now and to tell the sender, naming no storage level and not blaming the file

#### Scenario: Another link

- **WHEN** one link is full and a second link exists for the same folder
- **THEN** the second still accepts files
- **AND** a revoked or expired link answers as closed, full or not

### Requirement: Large files arrive as a stream

A guest SHALL be able to send a file of up to 100 MiB, and no other route SHALL
take a larger body for it. The server SHALL stage the body as it arrives and hold
no database connection or transaction meanwhile. It SHALL refuse a declared length
that cannot be taken before reading, and stop a body of unknown length once it
passes what the file or the link may take.

#### Scenario: A photo

- **WHEN** a guest sends a 3 MiB file
- **THEN** return 204 and charge the link 3 MiB

#### Scenario: Too large

- **WHEN** a request declares more than 100 MiB or more than the link has left
- **THEN** return 413 or 507 without reading the body

### Requirement: Uploads on the way are bounded

A link SHALL receive at most 3 uploads at once and all links of a server process 8.
The request time limit SHALL NOT apply, but a body that brings nothing for 60
seconds, or is not done after two hours, SHALL end. A broken or abandoned upload
SHALL leave nothing and give back what it held, after a crash once its lease of 3
minutes runs out. The publishing transaction SHALL check again that the link is
live, that the folder takes files and that the upload still owns its hold.

#### Scenario: Parallel uploads

- **WHEN** an upload on the way holds most of what the link has left and another does not fit beside it
- **THEN** return 429 for the second

#### Scenario: Broken off

- **WHEN** the connection ends during the body
- **THEN** no file or blob exists and nothing is held or charged

#### Scenario: Gone before the end

- **WHEN** the link is revoked or expires, the folder is trashed or the hold is taken back during the body
- **THEN** nothing is published

### Requirement: A retry is recognised by its key

Idempotency keys of submissions SHALL be scoped to the link. A repeat of a
delivered file with the same bytes SHALL answer 204 without storing or charging
it again, even when the link is full, and counts towards the 3 at once and 60 a
minute. Other bytes under the key SHALL answer 422, and a repeat while the first
is on the way 409 with Retry-After. Keys, hashes and file names SHALL NOT be logged or returned.
They SHALL be removed with the folder or the household.

#### Scenario: Retry of a full link

- **WHEN** a delivered file is sent again with its key after the link became full
- **THEN** return 204 and store nothing

#### Scenario: Another file under the key

- **WHEN** other bytes are sent with a used key
- **THEN** return 422 urn:stube:problem:idempotency-key-reused

### Requirement: A refusal that passes is not kept

A submission refused with 409 SHALL NOT be replayed to a retry with the same
Idempotency-Key. A submission SHALL get a name with a random label once the
numbered names are taken.

#### Scenario: Locked folder

- **WHEN** a submission is refused because the folder is locked and is retried with the same key after the lock ends
- **THEN** it is accepted

#### Scenario: Numbered names taken

- **WHEN** form.pdf and form (1).pdf to form (1000).pdf exist and a guest submits form.pdf
- **THEN** return 204 and keep the file under another name

### Requirement: The guest page says what to do

The upload page SHALL say what a guest can do, send several chosen files one after another, and confirm what arrived. Each failure SHALL say what to do next. A full link SHALL name no account, administrator or figure. Expired, withdrawn and wrong links SHALL read the same. `GET /s/` SHALL send `X-Robots-Tag: noindex`.

#### Scenario: No space

- **WHEN** a submission is refused for space
- **THEN** the page says there is no space left and to tell the person who sent the link

#### Scenario: Too large before sending

- **WHEN** a guest chooses a file over 100 MiB beside others
- **THEN** the page says that it won't be sent, sends the others, and says afterwards that it was not sent

#### Scenario: Busy link

- **WHEN** a submission answers 429 or 409
- **THEN** the page says it is continuing, waits as long as Retry-After says and carries on
- **AND** after five waits for one file it asks the guest to press Send again

#### Scenario: Connection lost between files

- **WHEN** the connection is lost after some of the chosen files arrived
- **THEN** the page says so, says how many files arrived before that, and sends only the others when the guest presses Send again

#### Scenario: A connection that hangs

- **WHEN** no byte of a file has moved for 60 seconds, or the answer is missing 10 minutes after the browser handed on the last byte
- **THEN** the page gives the file up and treats it as a lost connection
- **AND** Send again leaves exactly one file, also while the server still stores the first try

#### Scenario: While sending

- **WHEN** a file is on the way
- **THEN** progress moves within the file, leaving the page asks first and focus is on the progress
- **AND** focus moves to the thank-you or the failure that follows

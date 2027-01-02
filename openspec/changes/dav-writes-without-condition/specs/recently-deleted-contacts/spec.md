## ADDED Requirements

### Requirement: Keep deleted contacts for 30 days

The server SHALL keep each deleted contact for 30 days, whichever way it was deleted, and each
version that a write without a condition replaced. It SHALL keep nothing of other edits and
of moves.

#### Scenario: Every way to delete

- **WHEN** members delete on web, in Hub, over REST, with an assistant, and over DAV with and without a condition
- **THEN** each contact is one row under "Recently deleted"

#### Scenario: Moved

- **WHEN** a contact moves to another address book, on the web or by a phone that deletes it here and adds it there
- **THEN** whoever can see it in the new place does not see it as deleted

#### Scenario: Earlier version of a contact that became private

- **WHEN** a contact in Household has a kept earlier version and then moves to somebody's Private
- **THEN** the other members see at most the versions from before the move, and nothing of the new place or of later changes
- **AND** restoring one in Household creates a contact there and leaves the private one as it is

#### Scenario: Before deleting

- **WHEN** a member is asked whether to delete a contact
- **THEN** the question says that it can come back for 30 days

#### Scenario: Many deletions

- **WHEN** a limit is reached: 20 earlier versions of one contact, or 10,000 rows of one address book
- **THEN** the write succeeds, the oldest row goes and the newest stays

#### Scenario: Too late

- **WHEN** 30 days are over
- **THEN** the row is not shown, restoring it answers 404 `urn:stube:problem:not-found`, the screen says that it cannot be restored any more, and the daily job removes its text

#### Scenario: Gone with its address book

- **WHEN** the address book is removed for good, its owner's account is deleted, the owner left 30 days ago, or the household is deleted
- **THEN** nothing kept of it is left

### Requirement: List what can come back

`GET /api/contacts/v1/books/{id}/deletions` and `contacts_list_deletions` SHALL list the rows of
one address book, the newest first, with name, reason, time and the end of the 30 days, in pages.

#### Scenario: Same on both surfaces

- **WHEN** the same member asks over REST and MCP
- **THEN** both give the same rows

#### Scenario: Added again after it was deleted

- **WHEN** a contact is deleted and an older copy of it then arrives in the same address book, as when Thunderbird submits a change anyway
- **THEN** the deleted version is listed with the reason `replaced`, and restoring it keeps the current version
- **AND** nothing is listed when both say the same

#### Scenario: Denied

- **WHEN** a member asks who can only see the address book
- **THEN** the answer is 403 `urn:stube:problem:forbidden`
- **AND** for somebody else's private one, an unknown one, a deleted one or one of another household it is 404 `urn:stube:problem:not-found`

#### Scenario: Nowhere else

- **WHEN** someone searches, syncs a device, exports or resolves an old link
- **THEN** nothing kept appears

#### Scenario: Deleted before it was shared

- **WHEN** the owner of an added address book deletes a contact and then lets Ben change the address book
- **THEN** Ben does not see that row, and restoring it answers 404 `urn:stube:problem:not-found`
- **AND** both see what is deleted from then on

#### Scenario: Access given back or taken over

- **WHEN** Ben's access ends and is given back, Ben leaves the household and returns, or Ben takes over a address book that they could not see
- **THEN** Ben does not see what was deleted before

### Requirement: Restore without losing the current version

`POST /api/contacts/v1/books/{id}/deletions/{deletion}/restore` and
`contacts_restore_card` SHALL bring a row back into its address book. When the contact exists there, its current
version SHALL be kept first. A kept contact that cannot be read SHALL be refused with 409
`urn:stube:problem:contacts:unreadable` and its row SHALL stay.

#### Scenario: Deleted by mistake

- **WHEN** a member restores a deleted contact on web, in Hub, over REST or with an assistant
- **THEN** it is on every surface and device again, as it was, and the row is gone

#### Scenario: An earlier version

- **WHEN** a member restores the version that Thunderbird replaced
- **THEN** the screen says that the current version is kept, that version is a row, and the earlier one is live

#### Scenario: An earlier version of a deleted contact

- **WHEN** a member restores an earlier version of a contact that changed again and was then deleted
- **THEN** search finds the restored one, and the version that was deleted last is listed as an earlier version

#### Scenario: An assistant

- **WHEN** an assistant restores, also when the person lets it write without asking
- **THEN** the person is asked each time, with the name and the address book, and without an answer nothing changes

#### Scenario: No room

- **WHEN** the address book is full
- **THEN** the answer is 507 `urn:stube:problem:insufficient-storage` and the row stays

#### Scenario: Unreadable kept contact

- **WHEN** a member restores a kept contact that cannot be read, whether or not a contact with its UID is in the book
- **THEN** the answer is 409 `urn:stube:problem:contacts:unreadable` with a detail that it cannot be restored
- **AND** the row stays and nothing else changes

#### Scenario: Tried again while the first request still runs

- **WHEN** the answer is lost, a member tries again, and the first request with the same `Idempotency-Key` still runs
- **THEN** the answer is 409 `urn:stube:problem:conflict`, and the screen says that it is not known whether the contact was restored
- **AND** trying once more gives the first answer

#### Scenario: Repeated request

- **WHEN** the request is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned and it happened once
- **AND** a caller who has lost access in between is refused instead

#### Scenario: Denied restore

- **WHEN** a caller who can only see the address book, or cannot see it, restores a known row
- **THEN** the answer is 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`, and nothing changes

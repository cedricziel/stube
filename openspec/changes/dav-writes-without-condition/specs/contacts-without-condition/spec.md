## ADDED Requirements

### Requirement: Create without a condition

CardDAV and CalDAV `PUT` with neither `If-Match` nor `If-None-Match` SHALL create the contact
or event when nothing is at that address. Whether something is there SHALL be decided in the
writing transaction.

#### Scenario: Added in Thunderbird

- **WHEN** a member adds a contact in Thunderbird, which sends vCard 4.0 without a condition
- **THEN** the answer is 201, and web, Hub, REST, MCP and the phone show the contact with its name and email address

#### Scenario: Two creations at once

- **WHEN** two clients create different contacts at the same free address at the same time
- **THEN** exactly one answer is 201 and no contact is lost without being kept

#### Scenario: The person is already there

- **WHEN** the card's UID is at another address of that book
- **THEN** the answer is 403 with `no-uid-conflict`, and both addresses stay as they are

#### Scenario: Denied creation

- **WHEN** a guest, a former member, a member who can only see the book, or a caller without `contacts:read` or `contacts:write` sends it
- **THEN** the answer is the one that the same caller gets today with `If-None-Match: *`, and nothing is stored

### Requirement: Accept vCard 4.0 from a program that writes without a condition

CardDAV SHALL convert one vCard 4.0 card of such a `PUT` to 3.0 as the file import does.

#### Scenario: Stored in another form

- **WHEN** the stored text differs from the sent bytes
- **THEN** the answer carries no `ETag`, and the next read gives a 3.0 card with its `ETag`

#### Scenario: Cannot be converted

- **WHEN** the card is vCard 2.1, holds two cards or is unreadable
- **THEN** the answer is 403 as today, and nothing is stored

### Requirement: Change and delete without a condition

CardDAV and CalDAV `PUT` and `DELETE` with neither header SHALL replace or delete what is
there, and SHALL keep the version before in the same transaction.

#### Scenario: Changed in Thunderbird

- **WHEN** a member changes a nickname in Thunderbird
- **THEN** every surface shows it, own phone labels, the photo and unknown lines stay, and the version before is under "Recently deleted"

#### Scenario: Changed offline

- **WHEN** Thunderbird sends an edit that was made offline, after someone changed the same contact on the web
- **THEN** the answer is 204, the version from the web is under "Recently deleted", and the rest of the book syncs

#### Scenario: Submit my changes anyway

- **WHEN** an event was changed elsewhere and the person chooses "Submit my changes anyway"
- **THEN** their event is stored and the other version is under "Recently deleted"

#### Scenario: Same change twice

- **WHEN** the same card or event is sent again without a condition
- **THEN** the answer is 204, the revision stays and nothing more is kept

#### Scenario: A semicolon in a note

- **WHEN** Thunderbird changes the nickname of a contact whose note holds a semicolon, three times
- **THEN** the note reads as before

#### Scenario: A semicolon in a note of a deleted contact

- **WHEN** a contact whose note holds a semicolon is deleted and Thunderbird then sends its copy
- **THEN** the contact is there again and its note reads as before

#### Scenario: A backslash in a note of a new contact

- **WHEN** a contact that the caller cannot restore in that book is added with a backslash before a semicolon
- **THEN** it is stored as sent

#### Scenario: Already gone

- **WHEN** a client deletes without a condition what is not there
- **THEN** the answer is 404

#### Scenario: Denied change

- **WHEN** a member who can only see the book or calendar, one who cannot see it, a guest, a former member or a caller without the read scope sends such a `PUT` or `DELETE`
- **THEN** the answer is the one for that caller today with a condition, except that a caller without the read scope gets 403
- **AND** nothing changes, nothing is kept and the answer does not tell whether it exists

#### Scenario: Subscribed calendar

- **WHEN** anyone changes or deletes an event of a subscribed calendar, with or without a condition
- **THEN** the answer is 403 and the event stays

### Requirement: Writes with a condition stay as they are

A `PUT` or `DELETE` that carries `If-Match` or `If-None-Match` SHALL get the same answer and
have the same effect as before this change, except that a deletion is kept.

#### Scenario: A phone that names the version

- **WHEN** a client sends a current, an old, a wildcard, a repeated or an unreadable condition, with a 3.0 or a 4.0 card
- **THEN** the status, the headers and the error are those of today

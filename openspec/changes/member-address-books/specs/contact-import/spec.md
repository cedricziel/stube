# Spec Delta

## Purpose

A person can bring a complete address book into Stube, knows what was changed or left
out, and can take everything out again.

## ADDED Requirements

### Requirement: Preview an import

`POST /api/contacts/v1/books/{id}/import` with `dry_run` and `contacts_import_cards`
with `dry_run` SHALL report, without storing anything, how many cards of a `.vcf` file
are new, already there, different or converted from another version, and which are left
out, each with its line, name and reason.

#### Scenario: Complete export

- **WHEN** a member previews a file with 800 cards in vCard 3.0 and 4.0, of which one is unreadable and two have no name
- **THEN** the report lists the unreadable one with its reason, says which names were filled from another field, and counts the converted cards
- **AND** nothing is stored and no part of the file stays on the server

#### Scenario: Foreign book

- **WHEN** a member previews into another member's private book
- **THEN** the answer is 404 `urn:stube:problem:not-found` before the file is read

#### Scenario: Not contacts, or too large

- **WHEN** the file is not vCard, or is above 64 MiB
- **THEN** the answer is 400 `urn:stube:problem:validation` or 413 `urn:stube:problem:payload-too-large`

#### Scenario: Hostile file

- **WHEN** a file has a card above 1 MiB, more than 5,000 content lines in one card as it would be stored, or millions of tiny cards
- **THEN** the card is left out or the file refused, within the time limit of the request

### Requirement: Import all or nothing

An import SHALL store every card of the report in one step or none. Cards in vCard 3.0
SHALL keep their content lines. Cards in 2.1 and 4.0 SHALL be stored as 3.0 with every
property kept. Contacts already in the book SHALL stay as they are unless the person
chooses to replace them.

#### Scenario: Other versions

- **WHEN** a 4.0 card with a photo, a gender, a birthday without a year and a `tel:` number, and a 2.1 card with a name in another character set are imported
- **THEN** a phone that reads only 3.0 shows the names, number, birthday and photo, and the gender is in the export

#### Scenario: Lines that need no change

- **WHEN** a 4.0 or 2.1 card has a time zone, a property that Stube does not know with several parts, or a parameter that Stube does not know
- **THEN** the stored card has the same content line, which may be folded at other places

#### Scenario: Text in an unknown character set

- **WHEN** a card names a character set that Stube does not know, or its text does not fit the one that it names
- **THEN** the card is left out and the report names it with this reason
- **AND** no replacement characters are stored

#### Scenario: Text that looks like a card

- **WHEN** quoted-printable text of a 2.1 card holds a line break followed by `END:VCARD`
- **THEN** the text is stored in its field, and no property or card begins in it

#### Scenario: Import again

- **WHEN** the same file is imported twice, also when its cards have no UID
- **THEN** the second import adds nothing

#### Scenario: Connection lost

- **WHEN** the connection drops and the request is repeated, with the same `Idempotency-Key` or without one
- **THEN** it succeeds, each contact exists once, and the report counts those of the first import as already there
- **AND** the route ignores the key, because the gateway would have to read the file for it before the book is checked

#### Scenario: Access ends on the way

- **WHEN** a member becomes a guest or leaves while their file for the household's book arrives
- **THEN** the answer is 404 `urn:stube:problem:not-found` and nothing is stored

#### Scenario: Two imports at once

- **WHEN** the same file is imported twice at the same time into one book
- **THEN** both succeed and each contact exists once

#### Scenario: Server is busy

- **WHEN** the server already holds as many files as it takes at a time
- **THEN** the answer is 429 `urn:stube:problem:rate-limited` with `Retry-After`, and the file is not read

#### Scenario: Book would be too full

- **WHEN** the import would take the book above 10,000 contacts
- **THEN** the answer is 507 `urn:stube:problem:insufficient-storage` and nothing is stored

#### Scenario: Through an assistant

- **WHEN** an assistant imports a file of at most 1 MiB and the caller confirms this call
- **THEN** the result is the same as over REST, and a larger file answers 413 and names the web

#### Scenario: Standing approval of an assistant

- **WHEN** an assistant that holds a standing approval for `contacts:write`, attended or not, imports a file
- **THEN** the call waits for the person's confirmation, which names the target book, and without it nothing is stored

#### Scenario: Question about a file that could not be checked

- **WHEN** an assistant asks to replace contacts that differ, and the file cannot be compared with the book, for example because the server is busy
- **THEN** the question still says that contacts that differ are replaced, and that the file could not be checked

### Requirement: Take a book out

`GET /api/contacts/v1/books/{id}/export` SHALL return one `.vcf` file with every card of
a book that the caller can read, as stored.

#### Scenario: Out and in again

- **WHEN** a member saves the file on web or in Hub and imports it into an empty book
- **THEN** every card, including group cards and unknown properties, has the same content lines

#### Scenario: Large book, or access that ends

- **WHEN** a member saves a book of several hundred MiB and loses access to it on the way
- **THEN** the server holds about 8 MiB of it at a time, and the download breaks off instead of ending like a complete file

#### Scenario: Someone else's book

- **WHEN** a household owner asks for a member's private book, or a caller lacks `contacts:read`
- **THEN** the answer is 404 `urn:stube:problem:not-found` or 403 `urn:stube:problem:forbidden`

# Spec Delta

## Purpose

A person keeps several address books apart and decides for each added one who sees it.

## ADDED Requirements

### Requirement: Add an address book

`POST /api/contacts/v1/books` and `contacts_create_book` SHALL make a book with a name that only
its owner sees. A person SHALL have at most 20, deleted ones included. Private and Household
SHALL always exist, and nobody SHALL rename, delete or share them.

#### Scenario: Same book on both surfaces

- **WHEN** a member adds "Club" through REST and "Work" through MCP
- **THEN** both surfaces return the same four books with ID, `kind`, name and number of contacts

#### Scenario: Nobody else finds it

- **WHEN** the household owner, an admin or another member uses the ID of the book or a contact in it, through REST, MCP, CardDAV, import, export or `POST /api/v1/objects/resolve`
- **THEN** each answer is the one for an unknown ID, and nothing changes

#### Scenario: Refused

- **WHEN** the name is empty, above 60 characters, "Private" or "household", or hides text
- **THEN** the answer is 400 `urn:stube:problem:validation` and names the field
- **AND** the 21st book answers 507 `urn:stube:problem:insufficient-storage`, and a guest gets 403 `urn:stube:problem:forbidden`

#### Scenario: Retried creation

- **WHEN** the request is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned and one book exists

#### Scenario: Delete and restore

- **WHEN** the owner deletes "Club" with its contacts and restores it within 30 days
- **THEN** in between it is unknown everywhere, also on the phone, and afterwards each contact is there with its name and ETag
- **AND** another member who tries either gets 404 `urn:stube:problem:not-found`

#### Scenario: After the upgrade

- **WHEN** a household with contacts in both books upgrades
- **THEN** each contact keeps its book, name and ETag

### Requirement: Use every address book

Creating, changing, finding, importing, exporting and moving a contact SHALL work with each book
that the caller can change, and reading with each one that they can see.

#### Scenario: Move a person

- **WHEN** a member moves a contact from Household to "Club" through REST, MCP or the screen
- **THEN** it is in "Club" with all its details, the others no longer find it, and the member's phone has it in "Club" after its next refresh

#### Scenario: Move denied

- **WHEN** the book is foreign, unknown or deleted
- **THEN** the answer is 404 `urn:stube:problem:not-found` and nothing changes

#### Scenario: Retried move

- **WHEN** a move is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned and one contact exists

### Requirement: Decide who sees an added book

The owner alone SHALL share an added book with chosen members or the household except guests, to
see or to change it, after a question that names who gains it and how many contacts. The end of a
share SHALL take effect with the next request.

#### Scenario: A chosen person

- **WHEN** the owner shares "Club" with B through the screen, `POST /api/v1/shares` or `core_share`
- **THEN** B finds it on REST, MCP, web, Hub and the phone, and other members and admins get 404 `urn:stube:problem:not-found`

#### Scenario: Can see only

- **WHEN** B can only see it and tries to change it on any surface
- **THEN** the answer is 403, and nothing changes

#### Scenario: The share ends, or the owner leaves

- **WHEN** the share ends
- **THEN** B's next request answers 404 on REST, MCP and CardDAV
- **AND** when the owner leaves instead, B keeps the book, and someone who can change it can take it over once after 30 days, or anyone who sees it when nobody can change it

#### Scenario: The access changes while a contact is being saved

- **WHEN** a request that saves a contact waits while the owner ends or lowers the share
- **THEN** the access that applies when the contact is saved decides
- **AND** nothing is saved after the share has ended

### Requirement: Address books on the phone

CardDAV SHALL show each added book that the caller can see at `/dav/contacts/<uuid>/` with its
name, from the first version in which a book can be added. The addresses, names and ETags of
`household` and `private` SHALL not change.

#### Scenario: Find and use

- **WHEN** a phone looks for address books and saves a contact to "Club"
- **THEN** it finds Household, Private and "Club", and the contact is on web and in Hub in "Club"

#### Scenario: Unknown, foreign, deleted or no longer shared

- **WHEN** a phone uses the address of such a book
- **THEN** the answer is 404, the same in each case

#### Scenario: Name or new book from the phone

- **WHEN** a phone changes `displayname` or sends `MKCOL`
- **THEN** the answer is 403 and nothing changes

### Requirement: Take address books out

An account export SHALL hold the added books that the account owns. A household export SHALL hold
those that the whole household can see and a fixed note that others are left out.

#### Scenario: Both exports

- **WHEN** a member exports the account and the owner exports the household
- **THEN** "Club" is in the first as one vCard file with its name, and in the second only if everyone can see it

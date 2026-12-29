# Spec Delta

## Purpose

Each member has a private address book beside the shared household book, and only its
owner can read it.

## ADDED Requirements

### Requirement: One private and one shared book

Contacts SHALL give each household one shared book, which every member except guests
can read and change, and each member one private book, which only that member can read
and change. Contacts stored before this change SHALL be in the shared book with the
same names and revisions.

#### Scenario: Both books are listed

- **WHEN** a member calls `GET /api/contacts/v1/books` or `contacts_list_books`
- **THEN** both return the same two books with a global ID and `kind` `private` or `shared`

#### Scenario: Existing contacts after the upgrade

- **WHEN** a household with shared contacts upgrades and a connected phone refreshes `/dav/contacts/household/`
- **THEN** every contact has the name and ETag it had before, and none is in a private book

#### Scenario: Missing scope

- **WHEN** a caller without `contacts:read` lists books over REST, or an assistant that may neither read nor change contacts asks for the tool
- **THEN** the answer is 403 `urn:stube:problem:forbidden`, or the tool is unknown, with no book

### Requirement: Only the owner reads a private book

No other account SHALL read, change, count or detect a contact of a private book
through REST, MCP, CardDAV, search, exports, activity, notifications, events or error
text. This includes household owners and admins and instance admins.

#### Scenario: Another member looks for the contact

- **WHEN** member A has a private contact and the household owner B uses its name, its book's ID or its UID through REST, MCP or CardDAV
- **THEN** each read, change, deletion, move, photo and import answers as for a contact that never existed, with 404 `urn:stube:problem:not-found` or CardDAV 404
- **AND** B can save a contact with the same UID and name in B's own book and in the shared one

#### Scenario: The audit does not show who uses Contacts

- **WHEN** B, a household owner, reads the authorization audit before and after A first opens Contacts, saves a private contact and reads it
- **THEN** the audit has no new entry

#### Scenario: Lists and search text

- **WHEN** B lists or searches contacts, or refreshes a phone
- **THEN** nothing of A's book is returned, and no count, limit or cursor changes with A's contacts

#### Scenario: Nothing leaves the module

- **WHEN** A creates, changes and deletes a private contact
- **THEN** no CloudEvent, activity or notification exists for it, and the server log has no name, number or address
- **AND** household search keeps one document of it, which only A finds, until A deletes the contact

#### Scenario: Exports

- **WHEN** the household owner exports the household, and A exports A's own data
- **THEN** the first holds the shared book and a fixed note that private books are left out, the same whether or not any exist, and the second holds A's private book and no one else's

#### Scenario: The product says who can read

- **WHEN** a member reads about the private book on web, in Hub or in the guide
- **THEN** the text says that no one else sees it in Stube and that whoever runs the server can reach the stored data

### Requirement: Say who sees a contact, and allow a change

The form SHALL start in the private book and name the audience beside Save. `POST
/api/contacts/v1/cards/{name}/move` and `contacts_move_card` SHALL move a contact with
its bytes and UID to another book the caller can change, under a new name. The tool
SHALL ask for confirmation each time.

#### Scenario: New contact

- **WHEN** a member opens New contact on web or in Hub
- **THEN** Private is chosen with the words "Only you", and choosing Household shows "Everyone in your household except guests"

#### Scenario: No book named

- **WHEN** a request to create a contact names no book
- **THEN** the answer is 400 `urn:stube:problem:validation` and nothing is stored

#### Scenario: Share and take back

- **WHEN** A moves a private contact to the shared book and later back, on either surface, with the current `If-Match`
- **THEN** other members see it in between only, no earlier name answers anyone, and their phones drop it at the next refresh

#### Scenario: Refused moves

- **WHEN** B moves A's private contact, or A moves a contact into B's private book
- **THEN** the answer is 404 `urn:stube:problem:not-found` and nothing changes

#### Scenario: Same contact already there

- **WHEN** the target book already holds that UID
- **THEN** the answer is 409 `urn:stube:problem:conflict` and both contacts stay

#### Scenario: Retried move

- **WHEN** the caller repeats the move with the same `Idempotency-Key`
- **THEN** the first answer is returned and one contact exists

### Requirement: Both books on the phone

CardDAV SHALL show a member the address books "Household" and "Private" with one app
password.

#### Scenario: A private contact from the phone

- **WHEN** a phone saves a contact to `/dav/contacts/private/`
- **THEN** the member sees it on web and in Hub, and another member's phone, which uses the same address with its own password, does not

#### Scenario: Password revoked

- **WHEN** the phone uses a revoked app password for either book
- **THEN** the answer is 401 with no name and no ETag

### Requirement: Leaving a household

When a membership ends, Contacts SHALL give nobody access to that private book, keep it
for 30 days for the same account's return, and then delete it. A deleted account's
private book SHALL be deleted when the account is.

#### Scenario: Member is removed and returns

- **WHEN** an admin removes A, and A joins again within 30 days
- **THEN** in between everyone gets 401, 403 or 404 for A's contacts, and afterwards only A sees them again

#### Scenario: Time is up

- **WHEN** 30 days have passed, or the account is deleted
- **THEN** the book and its contacts are gone, and the shared contacts that A had added stay

#### Scenario: Member becomes a guest

- **WHEN** A is made a guest
- **THEN** A keeps reading, changing and exporting the private book, gets 403 `urn:stube:problem:forbidden` when listing the shared book, and A's phone finds only Private
- **AND** a guest who never had a private book gets 403 everywhere

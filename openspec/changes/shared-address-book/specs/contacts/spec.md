# Spec Delta

## Purpose

Let household members keep shared contacts current. Private address books are
specified in `member-address-books`.

## ADDED Requirements

### Requirement: Discover the household book

Contacts SHALL expose one Household address book to active household editors
via CardDAV discovery and SHALL never enumerate other phone accounts or another
member's private book.

#### Scenario: Public service location
- **WHEN** GET or PROPFIND requests `/.well-known/carddav` with Contacts installed
- **THEN** HTTP 301 points to `/dav/contacts/` without revealing household data

#### Scenario: Two members discover the same destination
- **WHEN** two members follow the CardDAV well-known redirect and discover their address book homes
- **THEN** each finds the same Household collection and no book of the other member

#### Scenario: Denied discovery and access
- **WHEN** a guest without a private book, a link or a removed member requests discovery under `/dav/contacts/`, listing, card data or a mutation
- **THEN** the gateway or module denies access with HTTP 401 or 403 and no card data or change

### Requirement: Transfer only explicitly selected cards

Contacts SHALL preserve accepted vCard 3.0 data and isolate every resource
by household. CardDAV errors use protocol status and XML instead of RFC 9457.

#### Scenario: Import and export a selection
- **WHEN** a member imports two selected cards separately and leaves a third in a personal account
- **THEN** listing and downloading the shared book yields only those two cards including their extension fields

#### Scenario: Wrong household
- **WHEN** an editor in another household requests or conditionally replaces the first household's card at an otherwise unused path
- **THEN** GET returns 404 and If-Match PUT returns 412 without creating a card

#### Scenario: Unsafe import
- **WHEN** an editor sends two cards in one resource or omits a required field
- **THEN** the server returns 403 with valid-address-data and stores neither card

### Requirement: Refresh a number without losing concurrent edits

Contacts SHALL support conditional creation, replacement and deletion, strong
ETags, depth-one enumeration and addressbook-multiget.

#### Scenario: Correct a shared number
- **WHEN** A replaces a card using its current If-Match and B refreshes
- **THEN** B sees a different ETag and exports one card with the original UID and the corrected number

#### Scenario: Retry and conflict
- **WHEN** a client repeats a successful If-None-Match star creation, If-Match update or If-Match delete with the same Idempotency-Key and obsolete condition
- **THEN** HTTP 412 protects the result and the retry produces no additional mutation

#### Scenario: Membership lost after refresh
- **WHEN** B loses membership and presents the old credential in a new request with a known href and current ETag to fetch, replace or delete a card
- **THEN** HTTP 401 or 403 prevents disclosure and leaves A's card unchanged

#### Scenario: Missing write protection
- **WHEN** an editor sends a `PUT` without a condition to an address that already has a card, or tries to replace or delete without a specific strong `If-Match`, including a wildcard
- **THEN** HTTP 428 leaves the book unchanged
- **AND** a `PUT` without a condition to a free address creates the card, as defined in [`contacts-without-condition`](../../../dav-writes-without-condition/specs/contacts-without-condition/spec.md)

#### Scenario: Conflicting identity
- **WHEN** a member replaces a UID in place or creates a second resource for an existing UID
- **THEN** HTTP 403 with no-uid-conflict preserves the original resource

#### Scenario: Preserve export at capacity
- **WHEN** a member imports a new card into a book that holds its maximum number of cards
- **THEN** HTTP 507 refuses the addition while all existing cards remain listable, editable and exportable

### Requirement: Keep cards with an inline photo

Contacts SHALL accept a card of up to 1 MiB, advertise that size and bound
the card data of one addressbook-multiget to 16 MiB.

#### Scenario: Card with a photo
- **WHEN** a phone uploads a card of 900 KiB with an embedded photo
- **THEN** downloading it yields the same bytes

#### Scenario: Card too large
- **WHEN** a phone uploads a card over 1 MiB
- **THEN** HTTP 413 stores nothing

#### Scenario: Batch above the bound
- **WHEN** a multiget asks for more than 16 MiB of card data
- **THEN** HTTP 207 returns the cards that fit and status 507 for each of the rest

#### Scenario: Asking again
- **WHEN** the client keeps asking for the cards answered with 507
- **THEN** each request returns at least one of them until none is left

### Requirement: Find a shared contact inside Stube

Contacts SHALL let members browse shared names and first telephone numbers
inside web and Hub without access to device contacts.

#### Scenario: Another member finds an imported number
- **WHEN** a member imports a card and another editor calls GET /api/contacts/v1/cards or contacts_list_cards
- **THEN** both return the same summary fields without photos or notes and the member can filter by name or number inside either client

#### Scenario: Access revoked
- **WHEN** an editor becomes a guest and refreshes the list on either surface
- **THEN** both return 403 urn:stube:problem:forbidden and clients discard previous results

### Requirement: Maintain shared numbers inside Stube

Contacts SHALL support explicit shared creation and conditional first-number
correction through web, Hub, REST and MCP.

#### Scenario: Safe correction
- **WHEN** a member creates a shared contact and corrects its phone with the current revision via REST or MCP
- **THEN** another member sees one corrected card on refresh and CardDAV exports all unrelated fields unchanged

#### Scenario: Retry or conflict
- **WHEN** the same authorized write is retried with its Idempotency-Key
- **THEN** either surface replays the original result and a new stale correction returns 412 urn:stube:problem:precondition-failed

#### Scenario: Denied write or replay
- **WHEN** a guest attempts creation, correction or replay through either surface
- **THEN** both return 403 urn:stube:problem:forbidden without disclosing or modifying a card

#### Scenario: Deleting is out of the way

- **WHEN** a member who may change a contact opens its page on the web
- **THEN** Edit is a button and Delete is under a button named for that contact's actions, and it still asks before it deletes

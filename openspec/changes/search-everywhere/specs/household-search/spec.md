# Spec Delta: household-search

## Purpose

A member finds anything they may see with one search, whatever app it is in, and never learns of anything they may not see.

## ADDED Requirements

### Requirement: One search finds events, contacts and notes too

The household search SHALL return events and contacts beside files, notes, photos, albums, music and tasks. REST, `core_search`, the web and Hub SHALL return the same items for the same person.

#### Scenario: A word that is in several apps

- **WHEN** a member searches for `Zahnarzt`, which is in a shared event, a shared contact, a note and a PDF that they may see
- **THEN** `GET /api/v1/search` and `core_search` return all four, and the web and Hub show them

#### Scenario: Items from before the update

- **WHEN** a household that has events and contacts updates
- **THEN** they are found after the background run, without anyone starting it

#### Scenario: Missing permission

- **WHEN** an app or assistant with `core:read` and without `calendar:read` searches for the title of an event
- **THEN** the answer is 200 without the event, and nothing says that something was left out

#### Scenario: No permission to search

- **WHEN** a caller without `core:read` searches
- **THEN** the answer is 403 `urn:stube:problem:forbidden`

### Requirement: Nobody learns of another member's private item

A search SHALL apply the audience of an event's calendar and a contact's address book before it ranks, counts or cuts a page. No result, order, snippet, facet, page length, cursor, message or log SHALL depend on an item that the person may not see. This includes household owners and admins and instance admins.

#### Scenario: Another member's private event and contact

- **WHEN** member A has a private event and a private contact with the word `Zaunpfosten`, and household owner B searches for that word
- **THEN** B gets the same answer as in a household where neither exists
- **AND** A finds both, and each says **Private**

#### Scenario: Many private matches

- **WHEN** A has 600 private events with a word and B has one file with it
- **THEN** B's search returns that file, with the same position, facets and next cursor as without A's events

#### Scenario: A misspelled word

- **WHEN** B types a word that is one letter away from the title of A's private event
- **THEN** nothing is suggested or returned because of it

#### Scenario: The rules cannot be read

- **WHEN** the core cannot find out which calendars a person may see
- **THEN** no event is returned, the other results are, and the log holds neither the query nor an ID

#### Scenario: Logs and audit

- **WHEN** A saves a private event and then searches for it
- **THEN** the log holds no title, place, note or query, and the authorization audit has no new entry

### Requirement: A result disappears when access ends

A search that starts after access has ended SHALL NOT return the item, its title or its text.

#### Scenario: Moved to a private calendar

- **WHEN** A moves a shared event to A's private calendar and B searches for its title right after the answer
- **THEN** B does not find it, and A finds it once, in the private calendar

#### Scenario: A share ends

- **WHEN** the owner of an added calendar stops sharing it with B
- **THEN** B's next search returns none of its events

#### Scenario: The owner leaves and returns

- **WHEN** A leaves the household and returns within 30 days
- **THEN** nobody finds A's private events and contacts in between, and A finds them again afterwards

#### Scenario: Deleted for good

- **WHEN** a private calendar or address book is deleted
- **THEN** its search documents, their vectors and all waiting entries are deleted with it, and a new index run does not bring them back

#### Scenario: Moved while the index is behind

- **WHEN** a shared event is still waiting to be indexed and its owner moves it to a private calendar
- **THEN** no search by another member finds it, also after the queue has run

### Requirement: Search never stands in the way of saving

An item that search cannot index SHALL be saved as if search did not exist, and SHALL NOT hold up other items.

#### Scenario: A kind of calendar that search does not know

- **WHEN** a member or a phone saves an event in a calendar of a type that search does not know yet
- **THEN** the event is saved and is not found, and an event saved afterwards in a private calendar is found by its owner

### Requirement: A result says what it is and opens inside Stube

Each result SHALL name its kind, and an event or contact also its calendar or book. Opening it on the web or in Hub SHALL show the item without a second sign-in and SHALL read it with the person's access.

#### Scenario: A repeating event

- **WHEN** a member finds a weekly event and opens it on the web or in Hub
- **THEN** the result shows its next day, and Calendar opens on that day with the event chosen

#### Scenario: A contact

- **WHEN** a member finds a contact and opens it on the web or in Hub
- **THEN** Contacts shows that contact

#### Scenario: A note and a playlist

- **WHEN** a member finds a note or a playlist in Hub
- **THEN** the result says **Note** or **Music · Playlist**, and it opens

#### Scenario: Gone or never readable

- **WHEN** a member opens a result that was deleted since, or a link to another member's private event
- **THEN** both say the same, that it is not there any more, and the API answers 404 `urn:stube:problem:not-found`

### Requirement: The product says who can read what search keeps

The guides SHALL say that no other member finds private items, and that whoever runs the server can read the stored data, including the copy that search uses.

#### Scenario: Reading the guide

- **WHEN** a member reads about private calendars or contacts and search
- **THEN** both sentences are there, and nothing promises protection from whoever runs the server

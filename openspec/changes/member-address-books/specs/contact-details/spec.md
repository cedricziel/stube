# Spec Delta

## Purpose

People see, find, correct and delete whole contacts on every surface without losing
what another program saved.

## ADDED Requirements

### Requirement: Show the whole contact

`GET /api/contacts/v1/cards/{name}` and `contacts_get_card` SHALL return the name,
phones, emails and addresses with labels, birthday, company, job title, notes and
whether there is a photo. They SHALL also return, for reading only, other values that
people recognize, such as a nickname or a website, and SHALL name the fields that hold
a value they cannot read. Web and Hub SHALL show all of them.

#### Scenario: Contact saved by a phone

- **WHEN** a phone saves a contact with three numbers, two emails, an address, a birthday without a year, a company, a note and a photo
- **THEN** both surfaces return the same fields, and web and Hub show all of them, with numbers and emails that can be tapped

#### Scenario: Value of another program

- **WHEN** a card holds an encoded or malformed value in one of these fields
- **THEN** both surfaces name the field as unreadable, return every other field, and the card keeps its bytes

#### Scenario: Denied

- **WHEN** a guest without a private book, or a caller without `contacts:read`, asks for a contact or its photo
- **THEN** the answer is 403 `urn:stube:problem:forbidden`, and web and Hub clear what they showed

#### Scenario: Unsafe photo

- **WHEN** a card's photo is a web address, or its bytes are not JPEG, PNG, GIF or WebP
- **THEN** no request is made to that address, the photo route answers 404 `urn:stube:problem:not-found`, and the card keeps its bytes

### Requirement: Find a contact

`GET /api/contacts/v1/cards` and `contacts_list_cards` SHALL return the contacts of a
book sorted by name in pages, and `q` SHALL find text in names, numbers, emails and
the company. A title before the name, such as "Dr.", SHALL NOT decide where a contact is
in the list or the letter above it.

#### Scenario: Title before the name

- **WHEN** a book holds "Dr. Ada Example", with "Dr." as the title, and "Bo Sample"
- **THEN** both surfaces return Ada first, and web and Hub show her under A

#### Scenario: Second number

- **WHEN** a member searches for the digits of a contact's second number, written with other spacing
- **THEN** both surfaces return that contact

#### Scenario: Many contacts

- **WHEN** a book holds 10,000 contacts with photos
- **THEN** a page of 200 is returned without reading the photos

#### Scenario: Contacts from before this version

- **WHEN** a member opens the list for the first time after the upgrade
- **THEN** every contact is in it, and no revision changes
- **AND** when reading them takes longer than 10 seconds, the contacts read so far are shown and the next list goes on

#### Scenario: Another member's private contact

- **WHEN** a search matches a private contact of another member
- **THEN** it is not returned, and naming that member's book answers 404 `urn:stube:problem:not-found`

### Requirement: Create and change every shown field

`POST` and `PATCH` on cards, and `contacts_create_card` and `contacts_update_card`,
SHALL set every field above. A change SHALL need the current revision and SHALL keep
the bytes of every property it does not change.

#### Scenario: Correct one of three numbers

- **WHEN** a member changes the second number through either surface
- **THEN** the phone shows it after a refresh, and every other line of the card, including unknown properties and the photo, has the same bytes
- **AND** only the time of the last change moves on, when the card has one

#### Scenario: Entry without a value

- **WHEN** a member changes a contact in which a phone saved an empty number
- **THEN** the empty entry stays until the member fills it in or removes it

#### Scenario: Remove an entry with its own label

- **WHEN** a member removes a number that has a label saved by a phone
- **THEN** the number and its label are gone and other entries keep theirs

#### Scenario: Someone was faster

- **WHEN** `If-Match` names an older revision
- **THEN** the answer is 412 `urn:stube:problem:precondition-failed`, and the form shows the newer contact beside what was typed

#### Scenario: Retried change

- **WHEN** a creation or change is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned and it happened once
- **AND** a caller who has lost access in between is refused instead

#### Scenario: Denied change

- **WHEN** a caller lacks `contacts:write`, or names another member's private contact
- **THEN** the answer is 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`, and the contact stays

#### Scenario: Caller who may write but not read

- **WHEN** a caller with `contacts:write` and without `contacts:read` changes a contact, also through CardDAV or by repeating an earlier change
- **THEN** the answer is 403 `urn:stube:problem:forbidden`, whether the contact exists or not
- **AND** a conditional deletion with an old `If-Match` answers 412 `urn:stube:problem:precondition-failed` in both cases, while a deletion without a condition answers 403 `urn:stube:problem:forbidden` in both cases

#### Scenario: Photo

- **WHEN** a member chooses a large picture on web or in Hub
- **THEN** it is saved in the card at most 512 pixels wide and high, and the phone shows it after a refresh
- **AND** a photo above 512 KiB sent directly answers 413 `urn:stube:problem:payload-too-large`

#### Scenario: Large text on a narrow phone

- **WHEN** a member whose text is twice the usual size edits a contact in a window 320 px wide
- **THEN** Save and Cancel stand at the end of the form and leave the screen to its fields
- **AND** in the list a name too long for its row ends with dots inside it

#### Scenario: Large text beside the list

- **WHEN** a member whose text is twice the usual size opens a contact in a window less than 1,440 pixels wide
- **THEN** the contact takes the place of the list, as in a window of less than 720 pixels with text of the usual size

### Requirement: Delete a contact

`DELETE /api/contacts/v1/cards/{name}` with `If-Match` and `contacts_delete_card` SHALL
delete a contact.

#### Scenario: Deleted everywhere

- **WHEN** a member confirms Delete on web or in Hub, or either surface deletes with the current revision
- **THEN** the contact is gone on every surface and on phones after a refresh

#### Scenario: Approval names the contact

- **WHEN** an app asks to change or delete a contact and the person has to approve it
- **THEN** the question shows the contact's name
- **AND** it shows only the CardDAV name when the caller may not read contacts

#### Scenario: Not deleted

- **WHEN** the revision is old, or the contact is another member's private one
- **THEN** the answer is 412 `urn:stube:problem:precondition-failed` or 404 `urn:stube:problem:not-found`, and it stays

#### Scenario: Retried deletion

- **WHEN** the deletion is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned

# Spec Delta

## Purpose

A person puts the same tags on files, photos, contacts and every other kind of object, and
finds everything with a tag in one place, without others learning what is private.

## ADDED Requirements

### Requirement: Private and household tags

`POST /api/v1/tags` and `core_create_tag` SHALL make a tag with a name, one of seven colours or
none, and the choice between private and household. Without that choice it SHALL be private.
`GET /api/v1/tags` and `core_list_tags` SHALL return the caller's private tags and those of the
household.

#### Scenario: Same tags on both surfaces

- **WHEN** a member makes the private tag "Flat" through REST and the household tag "Holiday" through MCP
- **THEN** both lists return the two tags with the same ID, name, colour, kind and whether the caller can change each

#### Scenario: Nobody else finds a private tag

- **WHEN** the household's owner, an admin or another member uses the ID of A's private tag in any route, tool or search filter
- **THEN** the answer is the one for an unknown ID, 404 `urn:stube:problem:not-found`, and nothing changes

#### Scenario: A name that someone else uses privately

- **WHEN** A has the private tag "Flat" and B makes "Flat", private or for the household
- **THEN** B's tag is made, and no answer says that A has one

#### Scenario: A name twice

- **WHEN** a member makes "flat" beside their own private tag "Flat"
- **THEN** the answer is 409 `urn:stube:problem:conflict` and nothing changes

#### Scenario: Refused

- **WHEN** the name is empty, above 50 characters or holds characters that hide text, or the colour is not one of the seven
- **THEN** the answer is 400 `urn:stube:problem:validation` and names the field
- **AND** a guest who makes a household tag, a guest of a link, or a caller without `core:write` gets 403 `urn:stube:problem:forbidden`
- **AND** the 201st tag of one kind gets 507 `urn:stube:problem:insufficient-storage`

#### Scenario: Retried creation

- **WHEN** the request is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned and one tag exists

### Requirement: Change and delete a tag

The owner of a private tag SHALL rename, recolour and delete it. For a household tag, the
member who made it and those who manage the household SHALL do so. The change SHALL reach every
item that has the tag.

#### Scenario: Renamed everywhere

- **WHEN** a member renames "Flat" to "Home" on the web
- **THEN** the same tag, with the same ID and items, is called "Home" through REST, MCP and in Hub

#### Scenario: Deleted

- **WHEN** a tag is deleted
- **THEN** no item has it, every item itself is unchanged, and its ID is unknown

#### Scenario: Denied

- **WHEN** a member changes or deletes a household tag that someone else made, and does not manage the household
- **THEN** the answer is 403 `urn:stube:problem:forbidden` and nothing changes

#### Scenario: An assistant deletes a tag

- **WHEN** an assistant with a standing approval calls `core_delete_tag`
- **THEN** the person is still asked, and declining leaves the tag as it was

#### Scenario: Retried deletion

- **WHEN** the deletion is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned

### Requirement: Tag any object

`POST /api/v1/tag-assignments` and `core_tag_objects` SHALL put tags on and take them off up to
100 objects of any kind that Stube can show by its ID. A person SHALL do this with their private
tags on everything they can open, and a household member with household tags too.

#### Scenario: Different kinds in one request

- **WHEN** a member puts "Flat" on a file, a folder, a photo and a contact through REST
- **THEN** `GET /api/v1/tag-assignments` and `core_read_tags` return "Flat" for each of the four

#### Scenario: Someone who can only view

- **WHEN** a member with view access to a folder puts a private and a household tag on a file in it
- **THEN** both are on the file, and its content, name, version and date are unchanged

#### Scenario: An object that the caller cannot open

- **WHEN** a request names one file that the caller can open and one that they cannot, or lacks the read scope of a module
- **THEN** the first is changed, the other is in `not_found` exactly as an unknown ID is, and it gets no tag

#### Scenario: A guest

- **WHEN** a guest puts a household tag on something that they can open
- **THEN** the answer is 403 `urn:stube:problem:forbidden` and nothing changes, while a private tag works

#### Scenario: Too many

- **WHEN** a person puts a tag on more than 5,000 items
- **THEN** the answer is 507 `urn:stube:problem:insufficient-storage` and nothing changes, and items that others put under the tag do not count

#### Scenario: Repeated

- **WHEN** a tag is put on an object that has it, or the request is repeated with the same `Idempotency-Key`
- **THEN** the object has the tag once, and the answer is the same

### Requirement: See who shares a tag

An answer about an object SHALL hold only the caller's private tags and household tags.

#### Scenario: Two people tag one file

- **WHEN** A and B each put a private tag on the same shared file, and A adds the household tag "Taxes"
- **THEN** A sees their own tag and "Taxes", B sees their own tag and "Taxes", and neither learns of the other's

### Requirement: Find everything with a tag

`GET /api/v1/tags/{id}/objects` and `core_list_tagged` SHALL list the objects that have a tag and
that the caller can open, the newest tagged first, and SHALL filter them by kind.

#### Scenario: One list for all apps

- **WHEN** a member opens "Flat" on the web, in Hub and through MCP
- **THEN** each shows the same file, photo and contact

#### Scenario: A household tag on a private file

- **WHEN** A puts "Taxes" on a file in A's own space and B lists "Taxes"
- **THEN** B's list does not hold the file, and no number, message or error tells of it

#### Scenario: Many hidden items

- **WHEN** a household tag is on 3,000 items that the caller cannot open, alone or between items that they can open
- **THEN** the items, page lengths and `next_cursor` are the same as without those 3,000, and `next_cursor` is null after the last item that the caller can open

#### Scenario: Access ends

- **WHEN** a share of a tagged file ends
- **THEN** the next answer for that person leaves it out, and it is there again when the share returns

#### Scenario: Foreign cursor

- **WHEN** a cursor is used with another tag, kind or caller
- **THEN** the answer is 400 and no item is returned

### Requirement: One set of tags for a file and what is made from it

A photo or a track and the file it is made from SHALL have the same tags.

#### Scenario: Photo and file

- **WHEN** a member tags a photo in Photos and opens its file in Files
- **THEN** the file has the tag, and the tag's list holds the photo once

#### Scenario: A photo from an album

- **WHEN** a member who sees a photo only through an album tags it
- **THEN** the tag is on the photo for them, and no answer names the file or its folder

### Requirement: Tags stay on an item that moves or comes back

An object SHALL keep its tags when it is renamed, changed, moved to another folder, space,
calendar, address book or list, and when it comes back after a deletion.

#### Scenario: Moved contact

- **WHEN** a contact with a tag moves to another address book and gets a new ID
- **THEN** the new ID has the tag, and the old one is unknown

#### Scenario: Trash

- **WHEN** a tagged file is put in the trash
- **THEN** the tag's list leaves it out, and restoring brings it back with its tags

#### Scenario: Deleted for good

- **WHEN** an object is deleted for good
- **THEN** nothing is stored any more about which tags it had

### Requirement: Tags of a person or module that goes

Private tags SHALL stay for 30 days after their owner leaves the household and SHALL then be
deleted. Household tags SHALL stay. Deleting an account, a household or the data of a module
SHALL delete what belongs to it.

#### Scenario: Return within 30 days

- **WHEN** a person leaves and returns after 10 days
- **THEN** their private tags are on the items that they can open, and nobody saw them meanwhile

#### Scenario: After 30 days

- **WHEN** 30 days have passed
- **THEN** no private tag of that person is stored, and the household tags they made are still there

### Requirement: Search by tag

`GET /api/v1/search` and `core_search` SHALL take up to five tags and return only what has all of
them, with or without words.

#### Scenario: Words and a tag

- **WHEN** a member searches for "contract" with the tag "Flat"
- **THEN** REST and MCP return the same matches that have the tag, and none without it

#### Scenario: Another person's tag

- **WHEN** the filter names a private tag of someone else
- **THEN** the answer is 404 `urn:stube:problem:not-found`, the same as for an unknown tag

### Requirement: Notes with the word

The list of a tag SHALL also hold the notes that the caller can open and whose text has the
tag's name as `#word`, marked as found in the text. Stube SHALL NOT change that text, and a
`#word` SHALL NOT make a tag.

#### Scenario: Tag and word

- **WHEN** one note has the tag "recipe" and another has `#Recipe` in its text
- **THEN** the list holds both, and only the first offers to take the tag off

#### Scenario: A note of someone else

- **WHEN** a note that the caller cannot open holds `#recipe`
- **THEN** the list does not hold it

### Requirement: Take tags along

The data export SHALL hold `core/tags.json` with each tag's name, colour, kind and items, each
item with its ID, title and place. The export of an account SHALL hold that person's private
tags and household tags. The export of the household SHALL hold household tags only.

#### Scenario: Readable without Stube

- **WHEN** a person exports their data and opens the file in a text editor
- **THEN** it names each of their tags and the items with it that they can open

#### Scenario: Household export

- **WHEN** the household's owner exports the household
- **THEN** no private tag of a member is in any file of the export

### Requirement: No trace of private tags

Private tags SHALL NOT be in the audit log, the activity feed, events or the search index, and
the server's log SHALL NOT hold the name of any tag.

#### Scenario: Everything checked

- **WHEN** a member makes, uses, renames and deletes a private tag
- **THEN** the audit log, feed, events, search index and server log hold neither its name nor its ID

### Requirement: Tags on the web and in Hub

The web and Hub SHALL let a person put tags on items, take them off, and make, rename, recolour
and delete tags without leaving the app. A tag's name SHALL always be shown with its colour.

#### Scenario: Several items

- **WHEN** a person opens **Tags…** for three files of which one has "Flat"
- **THEN** "Flat" is shown as partly chosen, and choosing it puts it on all three

#### Scenario: Keyboard and screen reader

- **WHEN** a person uses the picker with the keyboard or a screen reader
- **THEN** each tag says its name, its kind and whether it is chosen, and the focus returns to the item on closing

#### Scenario: What a person may not do

- **WHEN** a guest opens the picker, or a member opens the actions of a household tag that they may not change
- **THEN** the actions that the server would refuse are not offered

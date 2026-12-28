## Purpose

Let a household member see and restore every earlier save of a Markdown note.

## ADDED Requirements

### Requirement: Keep every displaced save of a note

Files SHALL keep every distinct content displaced from a managed `.md` or
`.markdown` file, through every writer, from the first overwrite after the
update, with no count or age limit. A file that has such versions SHALL keep
keeping them under any later name. Identical bytes SHALL add no version.

#### Scenario: Thirty saves

- **WHEN** a note is saved thirty times with different text
- **THEN** thirty earlier saves are listed, newest first, and each can be restored

#### Scenario: Any writer

- **WHEN** a note is overwritten through WebDAV, REST or MCP
- **THEN** the displaced text is a version

#### Scenario: A lost reply

- **WHEN** a save is repeated with the same idempotency key, or with identical bytes
- **THEN** no second version is created

#### Scenario: A database from before the update

- **WHEN** a note had one previous save before the update and is saved afterwards
- **THEN** that save and the text displaced now are both listed

#### Scenario: A note renamed to another type

- **WHEN** a note with versions is renamed to `name.txt` and saved again
- **THEN** its versions stay listed and restorable, and the displaced text joins them

#### Scenario: Saving by moving a file over the note

- **WHEN** a WebDAV client moves a new file over a note with `Overwrite: T`
- **THEN** the file at that path lists the note's versions and its last text

#### Scenario: Moving a file that more people may edit over a note

- **WHEN** somebody may edit the incoming file who may not edit the note
- **THEN** the versions stay with the trashed note and nobody gains access to them

### Requirement: Show versions only to those who may see them

Listing and restoring SHALL require live view and edit on the note. In a shared
space every such member SHALL see its versions. In a Home only the owner SHALL.
A version displaced while the note was in a Home SHALL be readable only by that
owner afterwards, and SHALL NOT be shown or counted to anybody else.

#### Scenario: Shared folder

- **WHEN** one editor overwrites another editor's text in a shared folder
- **THEN** both can list and restore it

#### Scenario: Denied

- **WHEN** a viewer, a link visitor, a non-member or another household asks over REST or MCP
- **THEN** the answer is 404 `urn:stube:problem:not-found` with no version information and nothing changes

#### Scenario: A Home note moved to a shared folder

- **WHEN** an owner moves a note with versions from their Home to a shared folder
- **THEN** other editors see none of the earlier versions, and the owner still sees them

#### Scenario: Copy and move back

- **WHEN** a note is copied, or moved back into the owner's Home
- **THEN** the copy has no versions, and the moved note shows the owner what they saw before

### Requirement: Restore without losing a save

Restore SHALL require the selected version and the current content tag, SHALL
keep every other version and SHALL make the displaced text a version.

#### Scenario: Restore

- **WHEN** an editor restores an earlier version
- **THEN** the note holds that text, and the text it replaced is the newest version

#### Scenario: A newer save arrived

- **WHEN** the content tag is stale
- **THEN** restore fails with 412 and changes nothing

### Requirement: Count versions as storage and drop nothing silently

A version SHALL be charged to the account whose write displaced it, and paying
SHALL give that account no read access to the bytes and no claim on them. A save
that does not fit the writer's or the household's quota SHALL be refused. Trash
and restore SHALL keep versions; permanent deletion and a Files data purge SHALL remove them
and release their blobs. A member leaving SHALL NOT delete them.

#### Scenario: An editor saves often

- **WHEN** an editor saves another person's note until their own storage is full
- **THEN** their next save is refused and the note's owner can still save

#### Scenario: The payer leaves

- **WHEN** the person who was charged for a version leaves the household
- **THEN** the version stays, and nobody else's account is charged for it

#### Scenario: Storage is full

- **WHEN** a save does not fit the quota
- **THEN** it fails with 507 `urn:stube:problem:insufficient-storage`, and the note and every version are unchanged

#### Scenario: Permanent deletion

- **WHEN** a note with versions is deleted permanently
- **THEN** no version row or blob reference of it remains

### Requirement: List versions in pages

`GET /api/files/v1/files/{id}/versions` and MCP `files_versions` SHALL give each
version's number, size, save time and saver when known, newest first, in pages,
and SHALL keep `content_etag` and `previous` for existing clients. Details SHALL
say that every version of a note is kept and uses storage.

#### Scenario: More versions than one page

- **WHEN** a note has more versions than the page size
- **THEN** following the cursor returns every version exactly once

#### Scenario: Files that are not notes

- **WHEN** the owner lists a Home file that was never a note
- **THEN** it shows at most one previous save, as before

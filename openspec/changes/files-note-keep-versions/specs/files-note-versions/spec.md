## Purpose

Let a household member see and restore every earlier save of a Markdown note.

## ADDED Requirements

### Requirement: Keep every displaced save of a note

Files SHALL keep every distinct content displaced from a managed `.md` or
`.markdown` file, through every writer, from the first overwrite after the
update, with no count or age limit. A file that has such versions SHALL keep
keeping them under any later name while it is in the space they were saved in.
Identical bytes SHALL add no version.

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

- **WHEN** a note with versions is renamed to `name.txt` in its space and saved again
- **THEN** its versions stay listed and restorable, and the displaced text joins them

#### Scenario: Saving by moving or copying a file over the note

- **WHEN** a WebDAV client moves or copies a new file over a note with `Overwrite: T`
- **THEN** the file at that path lists the note's versions and its last text

#### Scenario: A temporary file written more than once

- **WHEN** the new file was written several times before it was moved over the note
- **THEN** its earlier saves are listed after the note's, empty ones left out, and no two versions share a number

#### Scenario: An identical file moved over the note

- **WHEN** the file moved over a note holds the note's current text
- **THEN** no version is added

#### Scenario: Moving a file that more people may edit over a note

- **WHEN** somebody may edit the incoming file who may not edit the note
- **THEN** the versions stay with the trashed note and nobody gains access to them

#### Scenario: Replacing a note in two steps

- **WHEN** a client renames or deletes a note and then writes a new file under its name
- **THEN** the versions stay with the renamed or trashed note, and the guide says so

### Requirement: Show versions only to those who may see them

Listing and restoring SHALL require live view and edit on the note. In a shared
space every such member SHALL see the versions saved there, also one who was
given edit access later. In a Home only the owner SHALL.

#### Scenario: Shared folder

- **WHEN** one editor overwrites another editor's text in a shared folder
- **THEN** both can list and restore it

#### Scenario: Edit access given later

- **WHEN** somebody is given edit access to a shared note that has versions
- **THEN** they can list and restore the versions saved in that shared folder

#### Scenario: Denied

- **WHEN** a viewer, a link visitor, a guest without a share, a former member, someone whose share was removed or another household asks over REST or MCP
- **THEN** they get an error with no version information and nothing changes

### Requirement: Keep a version tied to the space it was saved in

A version saved in a shared folder SHALL NOT be shown, listed, counted or
restorable while the note is anywhere else, and SHALL be shown again when the
note returns. A version displaced while the note was in a Home SHALL be readable
only by that owner, wherever the note is. A file whose versions are all hidden
from a caller SHALL answer that caller like a file without versions.

#### Scenario: Moved to another shared folder

- **WHEN** a note with versions is moved to another shared folder
- **THEN** nobody sees or can restore the earlier versions there, and they are shown again after the note is moved back

#### Scenario: Moved within one shared folder

- **WHEN** a note is moved between folders of the same shared folder
- **THEN** its versions are listed as before

#### Scenario: Moved into a Home

- **WHEN** a shared note with versions is moved into somebody's Home
- **THEN** the owner of that Home does not see the versions saved in the shared folder

#### Scenario: A Home note moved to a shared folder

- **WHEN** an owner moves a note with versions from their Home to a shared folder
- **THEN** other editors see none of the earlier versions, and the owner still sees them

#### Scenario: A renamed note whose versions are hidden

- **WHEN** a note with Home versions is moved to a shared folder, renamed to `name.txt` and listed by another editor
- **THEN** the answer is the one any `.txt` file gives, and a later save keeps no version of it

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

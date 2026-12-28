# Design

## One hook for every writer

REST, MCP, WebDAV, upload-with-replace and restore all reach `uploads::attach`,
which calls `history::retain` under the file lock before it releases the old
blob. A note appends a row there instead of replacing the single slot. Folder
sync and the web client write through REST.

A file keeps every save when it is managed and its name ends in `.md` or
`.markdown`, or it already has versions saved in the space it is in. Renaming a
note therefore never leaves some of its history under the old rule. A renamed
note that also changed space is saved like any other file there: keeping more
would add versions to a file whose history its editors cannot know about.

## Rows

`m_files.note_versions`, one row per displaced save, forced RLS:
`id` (also the object `files/history/<id>` that holds the blob reference),
`file_id`, `space_id`, `owner_account`, `content_version`, `saved_at`, `saved_by`,
`replaced_at`, `size`, `media_type`, `blob_hash`.

`content_version` is the number the API already uses for a version.
`saved_at` is `nodes.content_modified_at`, which renames do not move.
`saved_by` needs `nodes.content_modified_by`, set by a trigger when the bytes
change; `modified_by` also changes on rename and move.

The single slot a note had before the update stays in `previous_versions` and is
listed with the rest. Member departure and later saves leave it alone. Before the
note changes space, or is replaced by a rename, the slot becomes a row with its
own blob reference: `history/<file_id>` is released whenever the slot is written
again. Its save time and author are unknown.

## Who sees a version

`owner_account` records the Home owner a save was displaced from, or NULL in a
shared space. A former member's home belongs to nobody and counts as shared.
`space_id` records the space it was saved in.

Every call needs live view and edit on the file, and a signed-in member or an
agent acting for one. Then one rule, `shown!` in `versions.rs`, decides each row:

- a row with an owner is visible to that account only, wherever the file is;
- a row without one is visible while the file is in the row's space, to every
  editor there, including one who was given access later.

So moving, copying, sharing or restoring never shows a version to people of
another space. A version saved in one shared folder is hidden in any other folder
space and in a Home, and returns with the note. Moves inside one space change
nothing.

The answer must not reveal hidden rows. `keeps_all` is true for a Markdown name
or for a row the caller sees that was saved where the file is. A file with
neither, and no row the caller sees, answers like any file without history.
Version numbers are the file's content version, which every viewer of the file
already reads, so gaps between them reveal nothing.

## Who pays

A version is charged to the account whose write displaced it, in a Home and in a
shared folder alike, so each person is limited by their own storage and one
editor cannot fill another's. A save the writer cannot afford, with the text it
displaces, is refused. Paying gives no claim: the reference is marked as not
held (`core.blob_refs.holds`), so it never lets the payer upload-by-hash or read
the bytes. The household quota already counts the blob once.

When the payer leaves the household the charge stays on their account, which no
longer limits anybody; the household quota still applies. A writer without an
account charges only the household.

Turning the slot from before the update into a row charges whoever moves or
replaces the note, normally the owner, who already pays for those bytes.

`keep(tx, principal, hash, source, owner)` requires the principal to view
`source`, `source` to hold `hash`, and both objects to belong to the calling
module. The default implementation refuses.

It is in the core for the cross-cutting concern of retained history: quota and
claims are the blob store's to decide, and no module can charge an account
without granting it a claim through the existing operations. Files is the first
user.

The core migration `0002_payer_only_refs` adds the column. To roll back, restore
the backup taken before the upgrade and run the previous binary.

## Restore

Restore is a normal replacement with the selected bytes, so the displaced save
becomes another version. The blob store needs view on the source object:
the transaction gives `files/history/<id>` a temporary parent (the folder, or the
file for someone who may edit only the file) and removes it again.

## Saving by rename

Some editors write a temporary file and move or copy it over the note. WebDAV
`MOVE` and `COPY` trash the note, and trash is purged after a while (30 days by
default), which would
drop its versions. So the note's versions and last text go to the incoming file,
unless somebody may edit it who may not edit the note; then they stay with the
trashed note. A copy sits in the note's folder and inherits its editors.
The two audiences are compared under the household's authorization lock, so no
grant lands between the comparison and the handover.

The incoming file's own earlier saves are numbered after the note's, so numbers
stay unique and nothing is dropped. Its empty ones are released: many clients
create a file empty before writing it. An identical file adds no version. The
content version is bumped past every number used.

Not covered: an editor that renames the note away and then writes a new file, or
deletes it first. That is indistinguishable from a new note, so the history stays
with the renamed or trashed file. The guide says so.

## Deletion

Trash and restore keep the rows. Permanent deletion releases every reference and
deletes the rows. A Files data purge does the same through the module purge.
A member who leaves keeps their private rows hidden; nothing deletes them.

Household deletion removes no Files data or blobs today (`blob-storage` task
15.1 is open). Versions are ordinary Files rows and references, so they go when
that lands.

## Migration and rollback

Schema only: the table, the column and its trigger. No backfill and no reindex.
To roll back, stop writes and restore the backup taken before the upgrade, then
run the previous binary (the same path as Files migration 11).

# Design

## One hook for every writer

REST, MCP, WebDAV, upload-with-replace and restore all reach `uploads::attach`,
which calls `history::retain` under the file lock before it releases the old
blob. A note appends a row there instead of replacing the single slot. Folder
sync and the web client write through REST.

A file keeps every save when it is managed and its name ends in `.md` or
`.markdown`, or it already has versions. Renaming a note therefore never leaves
some of its history under the old rule.

## Rows

`m_files.note_versions`, one row per displaced save, forced RLS:
`id` (also the object `files/history/<id>` that holds the blob reference),
`file_id`, `owner_account`, `content_version`, `saved_at`, `saved_by`,
`replaced_at`, `size`, `media_type`, `blob_hash`.

`content_version` is the number the API already uses for a version.
`saved_at` is `nodes.content_modified_at`, which renames do not move.
`saved_by` needs `nodes.content_modified_by`, set by a trigger when the bytes
change; `modified_by` also changes on rename and move.

The single slot a note had before the update stays in `previous_versions` and is
listed with the rest. Moves, member departure and later saves leave it alone.
Its save time and author are unknown.

## Who sees a version

`owner_account` records where the save was displaced: the Home owner, or NULL in
a shared space. A former member's home belongs to nobody and counts as shared.

Every call needs live view and edit on the file, and a signed-in member or an
agent acting for one. Then a row with an owner is visible to that account only.
A row without one is visible to every editor, except while the note is in a
Home: then only to the Home owner.

So moving, copying, sharing or restoring never shows a Home save to anybody else.
A version saved in one shared folder follows the note into another, like its
current text.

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

Some editors write a temporary file and move it over the note. WebDAV `MOVE`
trashes the note, and trash is purged after 30 days, which would drop its
versions. The note's versions and last text move to the incoming file, unless
that file has versions of its own or somebody may edit it who may not edit the
note; then they stay with the trashed note. Its content version is bumped past
the note's, so numbers stay unique.

Not covered: an editor that renames the note away and then writes a new file, or
deletes it first, leaves the history with the renamed or trashed file. `COPY`
over a note does the same.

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

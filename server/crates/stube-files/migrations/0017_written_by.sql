-- files migration 17: who wrote the content a file holds, as a global ID: a signed-in account
-- (stube:core:account:...) or an upload link (stube:core:link:...). Null where that is unknown:
-- every existing row, files on a mount and folders. Set when content is stored; a copy, a move
-- and an earlier save keep it (photos-library-import D7).
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image.
ALTER TABLE nodes ADD COLUMN written_by text;
ALTER TABLE previous_versions ADD COLUMN written_by text;
ALTER TABLE note_versions ADD COLUMN written_by text;

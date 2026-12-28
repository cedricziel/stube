-- files migration 11: a new node's version numbers start at the floor a restore left.
-- A `WebDAV` tag carries only the number, so a file made again at a path must not get one
-- the old server gave there. A create's first version number is then no longer 1, so a
-- create that has yet to settle is marked in `unsettled`; rows from before this column,
-- all `false`, have content version 1. Existing rows stay as they are. Rollback (R23):
-- restore the pre-upgrade backup and the previous binary.
ALTER TABLE nodes
  ALTER COLUMN version SET DEFAULT core.next_version(0),
  ALTER COLUMN content_version SET DEFAULT core.next_version(0),
  ADD COLUMN unsettled boolean NOT NULL DEFAULT false;

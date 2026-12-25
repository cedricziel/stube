-- files migration 11: a new node's version numbers start at the floor a restore left.
-- A `WebDAV` tag carries only the number, so a file made again at a path must not get one
-- the old server gave there. Existing rows stay as they are. Rollback (R23): restore the
-- pre-upgrade backup and the previous binary; only the column defaults change.
ALTER TABLE nodes
  ALTER COLUMN version SET DEFAULT core.next_version(0),
  ALTER COLUMN content_version SET DEFAULT core.next_version(0);

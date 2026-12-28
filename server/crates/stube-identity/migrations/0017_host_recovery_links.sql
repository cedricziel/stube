-- A recovery link made on the server host has no issuing account.
-- Rollback: a server from before this migration cannot list such an entry; delete none,
-- restore the backup taken before the update instead.
ALTER TABLE recovery_audit ALTER COLUMN issued_by DROP NOT NULL;

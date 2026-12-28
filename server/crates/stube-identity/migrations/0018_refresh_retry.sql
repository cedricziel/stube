-- Retry after a lost refresh reply (design.md, Decision 5a). A rotated token names
-- its current successor and counts its retries; NULL means it cannot be retried. A
-- family keeps the answer time of its last retry: access tokens with an earlier one
-- have ended.
-- Rollback: an older server refuses to start on a database with this migration;
-- restore the backup taken before the upgrade.
ALTER TABLE refresh_tokens
  ADD COLUMN successor_hash bytea,
  ADD COLUMN retries smallint NOT NULL DEFAULT 0;
ALTER TABLE refresh_families ADD COLUMN retried_at timestamptz;

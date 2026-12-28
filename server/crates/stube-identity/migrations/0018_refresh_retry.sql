-- Retry after a lost refresh reply (design.md, Decision 5a). A rotated token names
-- its current successor and counts its retries; NULL means it cannot be retried. A
-- family keeps the time of its last retry, which ends its earlier access tokens.
-- Rollback: an older server ignores the columns, so rolling back needs no step.
ALTER TABLE refresh_tokens
  ADD COLUMN successor_hash bytea,
  ADD COLUMN retries smallint NOT NULL DEFAULT 0;
ALTER TABLE refresh_families ADD COLUMN retried_at timestamptz;

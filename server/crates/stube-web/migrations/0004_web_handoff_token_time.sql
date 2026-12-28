-- core/web migration 4: when the access token that asked for a code was answered
-- (client-architecture design D28), so that a refresh retry ends the codes of
-- earlier tokens. A code from before this migration counts as older than any retry.
-- Rollback: an older server refuses to start on a database with this migration;
-- restore the backup taken before the upgrade.
ALTER TABLE core.web_handoffs
  ADD COLUMN token_answered_at timestamptz NOT NULL DEFAULT 'epoch';

-- Codes that hand Hub's sign-in on to the Watch (hub-watch-direct-connection design.md):
-- an approved device authorization that nobody compares a user code for, linked to Hub's
-- refresh family.
-- Rollback: an older server refuses to start on a database with this migration;
-- restore the backup taken before the upgrade.

ALTER TABLE device_authorizations
  ALTER COLUMN user_code DROP NOT NULL,
  -- Hub's sign-in, which the Watch's is linked to.
  ADD COLUMN parent_sid uuid REFERENCES refresh_families ON DELETE CASCADE,
  -- When Hub's access token was answered, so that a refresh retry ends the codes of
  -- earlier tokens.
  ADD COLUMN token_answered_at timestamptz,
  ADD CONSTRAINT device_authorizations_user_code
    CHECK ((user_code IS NULL) = (parent_sid IS NOT NULL)),
  ADD CONSTRAINT device_authorizations_handed_over CHECK (
    parent_sid IS NULL OR (token_answered_at IS NOT NULL AND status IN ('approved', 'consumed')
      AND account_id IS NOT NULL AND household_id IS NOT NULL));

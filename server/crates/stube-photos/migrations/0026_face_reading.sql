-- photos migration 26: finding faces has its own state, apart from that of the search
-- (photo-intelligence design D7). Each is switched on and off alone, and switching the search
-- off deletes its state.
-- Schema only. No version wrote the columns that go: nothing has looked for faces so far.
-- Rollback: an older binary refuses a database with a migration it does not know. Go back by
-- restoring the backup made before the update with the previous image.

DROP INDEX ml_asset_state_faces_todo;
ALTER TABLE ml_asset_state
  DROP COLUMN faces_needed,
  DROP COLUMN face_failures,
  DROP COLUMN face_error;
ALTER TABLE ml_household_state
  DROP COLUMN face_model,
  DROP COLUMN faces_enabled;

-- The same names in both pairs of tables, because the same code works through them.
ALTER TABLE ml_asset_state RENAME COLUMN clip_needed TO needed;
ALTER TABLE ml_asset_state RENAME COLUMN clip_failures TO failures;
ALTER TABLE ml_household_state RENAME COLUMN semantic_on TO is_on;

-- What the search for faces last did for the household. The columns are those of
-- `ml_household_state`. The row stays when it is switched off.
CREATE TABLE ml_face_household_state (
  household_id    uuid PRIMARY KEY,
  is_on           boolean NOT NULL DEFAULT false,
  library_after   uuid,
  library_read_at timestamptz,
  updated_at      timestamptz NOT NULL DEFAULT now()
);

-- One row per photo, as in `ml_asset_state`.
CREATE TABLE ml_face_asset_state (
  household_id    uuid NOT NULL,
  asset_id        uuid NOT NULL,
  asset_revision  bigint NOT NULL,
  needed          boolean NOT NULL DEFAULT true,
  failures        smallint NOT NULL DEFAULT 0,
  last_error      text CHECK (last_error ~ '^[a-z][a-z0-9-]{0,63}$'),
  from_library    boolean NOT NULL DEFAULT false,
  next_attempt_at timestamptz NOT NULL DEFAULT now(),
  claimed_until   timestamptz,
  claim_token     uuid,
  PRIMARY KEY (household_id, asset_id),
  FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE
);
CREATE INDEX ml_face_asset_state_todo
  ON ml_face_asset_state (household_id, from_library, next_attempt_at, asset_id) WHERE needed;

SELECT core.enable_tenant_isolation('ml_face_household_state');
SELECT core.enable_tenant_isolation('ml_face_asset_state');

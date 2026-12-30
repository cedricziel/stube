-- photos migration 21: what the photo worker has read, for finding photos by what they show
-- (photo-intelligence design D7).
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image. Every row is
-- derived from the photos and is made again after the next update.

-- What the reading last did for the household.
CREATE TABLE ml_household_state (
  household_id    uuid PRIMARY KEY,
  clip_model      text,
  semantic_on     boolean NOT NULL DEFAULT false,
  -- The library photo added last, newest first; null before the first and after the last page.
  library_after   uuid,
  -- When every photo of the library had been read for the first time.
  library_read_at timestamptz,
  updated_at      timestamptz NOT NULL DEFAULT now()
);

-- One row per photo: whether it waits to be read, and how that went.
CREATE TABLE ml_asset_state (
  household_id    uuid NOT NULL,
  asset_id        uuid NOT NULL,
  asset_revision  bigint NOT NULL,
  clip_needed     boolean NOT NULL DEFAULT true,
  clip_failures   smallint NOT NULL DEFAULT 0,
  last_error      text CHECK (last_error ~ '^[a-z][a-z0-9-]{0,63}$'),
  from_library    boolean NOT NULL DEFAULT false,
  next_attempt_at timestamptz NOT NULL DEFAULT now(),
  claimed_until   timestamptz,
  claim_token     uuid,
  PRIMARY KEY (household_id, asset_id),
  FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE
);
-- The order of the work: new photos before the library.
CREATE INDEX ml_asset_state_todo
  ON ml_asset_state (household_id, from_library, next_attempt_at, asset_id) WHERE clip_needed;

-- A vector says what a photo shows, so it goes with the photo, however that is deleted.
CREATE TABLE ml_asset_embeddings (
  household_id   uuid NOT NULL,
  asset_id       uuid NOT NULL,
  model_key      text NOT NULL,
  asset_revision bigint NOT NULL,
  -- The code checks the dimension against the model. Not a pgvector type: the extension may lie
  -- in `core`, where a module does not look, and nothing searches this table.
  embedding      real[] NOT NULL,
  created_at     timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, asset_id, model_key),
  FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE
);

SELECT core.enable_tenant_isolation('ml_household_state');
SELECT core.enable_tenant_isolation('ml_asset_state');
SELECT core.enable_tenant_isolation('ml_asset_embeddings');

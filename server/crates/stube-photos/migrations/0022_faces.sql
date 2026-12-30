-- photos migration 22: faces and the people they belong to (photo-intelligence design D7).
-- Everything stays empty until a household turns face recognition on and a worker is set up.
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image.

-- What the last look at the household's face setting acted on.
ALTER TABLE ml_household_state
  ADD COLUMN face_model    text,
  ADD COLUMN faces_enabled boolean NOT NULL DEFAULT false;

-- Whether the photo waits for its faces to be found, and how that went.
ALTER TABLE ml_asset_state
  ADD COLUMN faces_needed  boolean NOT NULL DEFAULT false,
  ADD COLUMN face_failures smallint NOT NULL DEFAULT 0,
  ADD COLUMN face_error    text CHECK (face_error ~ '^[a-z][a-z0-9-]{0,63}$');
-- The order of the work, as for the search: new photos before the library.
CREATE INDEX ml_asset_state_faces_todo
  ON ml_asset_state (household_id, from_library, next_attempt_at, asset_id) WHERE faces_needed;

-- There is no count of faces here: it would tell of photos that the reader may not see.
CREATE TABLE ml_persons (
  household_id uuid NOT NULL,
  id           uuid NOT NULL,
  name         text CHECK (length(btrim(name)) BETWEEN 1 AND 100),
  hidden       boolean NOT NULL DEFAULT false,
  revision     bigint NOT NULL DEFAULT 1,
  created_at   timestamptz NOT NULL DEFAULT now(),
  updated_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id)
);

CREATE TABLE ml_faces (
  household_id   uuid NOT NULL,
  id             uuid NOT NULL,
  asset_id       uuid NOT NULL,
  asset_revision bigint NOT NULL,
  model_key      text NOT NULL,
  -- x, y, width and height as parts of the picture, from 0 to 1.
  box            real[] NOT NULL CHECK (cardinality(box) = 4),
  landmarks      real[] NOT NULL CHECK (cardinality(landmarks) = 10),
  score          real NOT NULL,
  quality        real NOT NULL,
  -- The code checks the dimension against the model. Not a pgvector type, as in migration 21.
  embedding      real[] NOT NULL,
  person_id      uuid,
  assignment     text NOT NULL CHECK (assignment IN ('pending', 'auto', 'manual')),
  created_at     timestamptz NOT NULL DEFAULT now(),
  updated_at     timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id),
  FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE,
  -- Whoever deletes a person says first what becomes of the faces.
  CONSTRAINT ml_faces_person_fk FOREIGN KEY (household_id, person_id) REFERENCES ml_persons,
  CONSTRAINT ml_faces_assigned CHECK ((person_id IS NULL) = (assignment = 'pending'))
);
CREATE INDEX ml_faces_asset ON ml_faces (household_id, asset_id);
CREATE INDEX ml_faces_person ON ml_faces (household_id, person_id, quality DESC, id)
  WHERE person_id IS NOT NULL;
CREATE INDEX ml_faces_pending ON ml_faces (household_id, model_key, id)
  WHERE assignment = 'pending';

-- "This face is not that person": grouping never puts them together again.
CREATE TABLE ml_face_rejections (
  household_id uuid NOT NULL,
  face_id      uuid NOT NULL,
  person_id    uuid NOT NULL,
  PRIMARY KEY (household_id, face_id, person_id),
  FOREIGN KEY (household_id, face_id) REFERENCES ml_faces ON DELETE CASCADE,
  FOREIGN KEY (household_id, person_id) REFERENCES ml_persons ON DELETE CASCADE
);
CREATE INDEX ml_face_rejections_person ON ml_face_rejections (household_id, person_id);

-- Where faces of a deleted person were, so that they are not found again. Holds nothing that
-- recognizes a face.
CREATE TABLE ml_face_suppressions (
  household_id uuid NOT NULL,
  asset_id     uuid NOT NULL,
  id           uuid NOT NULL,
  box          real[] NOT NULL CHECK (cardinality(box) = 4),
  created_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, asset_id, id),
  FOREIGN KEY (household_id, asset_id) REFERENCES assets ON DELETE CASCADE
);

SELECT core.enable_tenant_isolation('ml_persons');
SELECT core.enable_tenant_isolation('ml_faces');
SELECT core.enable_tenant_isolation('ml_face_rejections');
SELECT core.enable_tenant_isolation('ml_face_suppressions');

-- Rollback: disable Records consumers and retain the data. Only after verified
-- export and destructive approval, drop rows, fields, then collections.
CREATE TABLE record_collections (
  household_id uuid NOT NULL,
  module text NOT NULL,
  id uuid NOT NULL,
  owner_id uuid NOT NULL,
  managed boolean NOT NULL DEFAULT false,
  title text NOT NULL,
  revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0),
  PRIMARY KEY (household_id, module, id)
);
SELECT core.enable_tenant_isolation('record_collections');

CREATE TABLE record_fields (
  household_id uuid NOT NULL,
  module text NOT NULL,
  collection_id uuid NOT NULL,
  id uuid NOT NULL,
  name text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('text', 'decimal', 'boolean', 'date')),
  ordinal integer NOT NULL CHECK (ordinal >= 0),
  PRIMARY KEY (household_id, module, collection_id, id),
  UNIQUE (household_id, module, collection_id, name),
  UNIQUE (household_id, module, collection_id, ordinal),
  FOREIGN KEY (household_id, module, collection_id)
    REFERENCES record_collections (household_id, module, id)
);
SELECT core.enable_tenant_isolation('record_fields');

CREATE TABLE record_rows (
  household_id uuid NOT NULL,
  module text NOT NULL,
  collection_id uuid NOT NULL,
  id uuid NOT NULL,
  revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0),
  cells jsonb NOT NULL CHECK (jsonb_typeof(cells) = 'object'),
  PRIMARY KEY (household_id, module, id),
  FOREIGN KEY (household_id, module, collection_id)
    REFERENCES record_collections (household_id, module, id)
);
SELECT core.enable_tenant_isolation('record_rows');

-- core/blobs migration 1: blobs, references, claims, charges, uploads, quotas and usage
-- (blob-storage design decision 4). Forward-only. RLS comes only from the core helpers:
-- households see their own rows, instance scope (jobs, purge) sees every household's.

CREATE TABLE core.blobs (
  household_id       uuid        NOT NULL,
  hash               bytea       NOT NULL CHECK (length(hash) = 32),
  size               bigint      NOT NULL CHECK (size >= 0),
  sha256             bytea       NOT NULL CHECK (length(sha256) = 32),
  media_type         text,
  state              text        NOT NULL CHECK (state IN ('pending','present','corrupt','missing')),
  pending_since      timestamptz,                         -- set while state = 'pending'
  created_at         timestamptz NOT NULL DEFAULT now(),
  unreferenced_since timestamptz DEFAULT now(),           -- NULL while referenced
  last_verified_at   timestamptz,
  PRIMARY KEY (household_id, hash),
  CHECK ((state = 'pending') = (pending_since IS NOT NULL))
);
CREATE INDEX blobs_gc ON core.blobs (unreferenced_since) WHERE unreferenced_since IS NOT NULL;
CREATE INDEX blobs_scrub ON core.blobs (last_verified_at NULLS FIRST);

CREATE TABLE core.blob_refs (
  household_id uuid  NOT NULL,
  hash         bytea NOT NULL,
  owner_module text  NOT NULL,
  owner_type   text  NOT NULL,
  owner_id     uuid  NOT NULL,
  account_id   uuid,                                      -- account that created the ref; NULL for service principals
  hint         text  CHECK (length(hint) <= 1024),
  created_at   timestamptz NOT NULL DEFAULT now(),
  updated_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, hash, owner_module, owner_type, owner_id),
  FOREIGN KEY (household_id, hash) REFERENCES core.blobs ON DELETE RESTRICT
);
CREATE INDEX blob_refs_owner ON core.blob_refs (household_id, owner_module, owner_type, owner_id);
CREATE INDEX blob_refs_account ON core.blob_refs (household_id, account_id, hash);

CREATE TABLE core.blob_claims (
  household_id uuid  NOT NULL,
  hash         bytea NOT NULL,
  account_id   uuid  NOT NULL,
  expires_at   timestamptz NOT NULL,
  PRIMARY KEY (household_id, hash, account_id),
  FOREIGN KEY (household_id, hash) REFERENCES core.blobs ON DELETE RESTRICT
);
CREATE INDEX blob_claims_expiry ON core.blob_claims (expires_at);
CREATE INDEX blob_claims_account ON core.blob_claims (household_id, account_id);

-- One row per (blob, account) that the account pays for: it holds a claim or created a reference.
CREATE TABLE core.blob_charges (
  household_id uuid  NOT NULL,
  hash         bytea NOT NULL,
  account_id   uuid  NOT NULL,
  PRIMARY KEY (household_id, account_id, hash),
  FOREIGN KEY (household_id, hash) REFERENCES core.blobs ON DELETE RESTRICT
);
-- Serves the foreign key and per-blob charge lookups (GC, release).
CREATE INDEX blob_charges_blob ON core.blob_charges (household_id, hash);

CREATE TABLE core.uploads (
  household_id     uuid   NOT NULL,
  id               uuid   NOT NULL,                       -- UUIDv7, stube:core:upload:<id>
  account_id       uuid   NOT NULL,
  client_id        text   NOT NULL,
  state            text   NOT NULL CHECK (state IN ('open','committing','complete','failed','cancelled','expired')),
  length           bigint CHECK (length >= 0),
  "offset"         bigint NOT NULL DEFAULT 0 CHECK ("offset" >= 0),
  reserved         bigint NOT NULL DEFAULT 0 CHECK (reserved >= 0),
  media_type       text,
  expect_blake3    bytea  CHECK (length(expect_blake3) = 32),
  expect_sha256    bytea  CHECK (length(expect_sha256) = 32),
  result_hash      bytea  CHECK (length(result_hash) = 32),
  create_idem_key  text,
  create_fp        bytea,
  last_idem_key    text,
  last_fp          bytea,
  last_response    jsonb,
  created_at       timestamptz NOT NULL DEFAULT now(),
  last_activity_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id),
  UNIQUE (household_id, account_id, client_id, create_idem_key),
  CHECK (length IS NULL OR "offset" <= length)
);
CREATE INDEX uploads_expiry ON core.uploads (last_activity_at) WHERE state IN ('open','committing');

CREATE TABLE core.storage_quotas (
  household_id uuid   NOT NULL,
  account_id   uuid,                                      -- NULL = household quota
  limit_bytes  bigint NOT NULL CHECK (limit_bytes >= 0),
  updated_at   timestamptz NOT NULL DEFAULT now(),
  updated_by   uuid   NOT NULL,
  UNIQUE NULLS NOT DISTINCT (household_id, account_id)
);

CREATE TABLE core.storage_usage (
  household_id   uuid   NOT NULL,
  account_id     uuid,                                    -- NULL = household (physical) total
  used_bytes     bigint NOT NULL DEFAULT 0 CHECK (used_bytes >= 0),
  reserved_bytes bigint NOT NULL DEFAULT 0 CHECK (reserved_bytes >= 0),
  UNIQUE NULLS NOT DISTINCT (household_id, account_id)
);

SELECT core.enable_tenant_isolation(t) FROM unnest(ARRAY[
  'core.blobs','core.blob_refs','core.blob_claims','core.blob_charges',
  'core.uploads','core.storage_quotas','core.storage_usage']::regclass[]) t;
SELECT core.enable_instance_scope(t, ARRAY['SELECT','UPDATE','DELETE']) FROM unnest(ARRAY[
  'core.blobs','core.blob_refs','core.blob_claims','core.blob_charges',
  'core.uploads','core.storage_quotas','core.storage_usage']::regclass[]) t;

-- core/search migration 1: search and activity tables (search-and-activity D2).
-- pgvector provides `vector` and the HNSW access method; btree_gin lets one GIN
-- index cover the household and the text vector of a document.
--
-- pgvector is not a trusted extension: a superuser installs it once in `public` or
-- `core`, both on every core search path, and this statement is then a no-op. btree_gin
-- is trusted, so the migration installs it into its own schema when it is missing.
CREATE EXTENSION IF NOT EXISTS vector;
CREATE EXTENSION IF NOT EXISTS btree_gin;

CREATE TABLE core.search_settings (
  household_id uuid PRIMARY KEY,
  lang         regconfig NOT NULL DEFAULT 'simple',
  generation   bigint NOT NULL DEFAULT 1,
  updated_at   timestamptz NOT NULL DEFAULT now()
);

-- Coalescing queue, one row per object.
CREATE TABLE core.search_pending (
  household_id uuid NOT NULL,
  object_id    uuid NOT NULL,
  kind         text NOT NULL,
  revision     bigint NOT NULL CHECK (revision >= 0),
  op           text NOT NULL CHECK (op IN ('upsert', 'delete')),
  refresh      boolean NOT NULL DEFAULT false,
  doc          jsonb,
  queued_at    timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, object_id)
);

CREATE TABLE core.search_documents (
  household_id uuid NOT NULL,
  object_id    uuid NOT NULL,
  kind         text NOT NULL,
  revision     bigint NOT NULL,
  title        text NOT NULL,
  body         text NOT NULL,
  lang         regconfig NOT NULL,
  facets       jsonb NOT NULL DEFAULT '{}',
  created_at   timestamptz NOT NULL,
  updated_at   timestamptz NOT NULL,
  generation   bigint NOT NULL,
  tsv          tsvector NOT NULL,
  PRIMARY KEY (household_id, object_id)
);
CREATE INDEX search_documents_tsv    ON core.search_documents USING gin (household_id, tsv);
CREATE INDEX search_documents_facets ON core.search_documents USING gin (facets jsonb_path_ops);
CREATE INDEX search_documents_browse ON core.search_documents (household_id, updated_at DESC, object_id DESC);
CREATE INDEX search_documents_kind   ON core.search_documents (household_id, kind, generation);

CREATE TABLE core.search_tombstones (
  household_id uuid NOT NULL,
  object_id    uuid NOT NULL,
  revision     bigint NOT NULL,
  deleted_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, object_id)
);

CREATE TABLE core.search_embeddings (
  household_id uuid NOT NULL,
  object_id    uuid NOT NULL,
  space        text NOT NULL CHECK (space ~ '^[a-z][a-z0-9-]{0,47}$'),
  embedding    vector NOT NULL,
  PRIMARY KEY (household_id, object_id, space),
  FOREIGN KEY (household_id, object_id) REFERENCES core.search_documents ON DELETE CASCADE
);
CREATE INDEX search_embeddings_household ON core.search_embeddings (household_id, space);

CREATE TABLE core.search_reindex_runs (
  id           uuid PRIMARY KEY,
  household_id uuid NOT NULL,
  kind         text,
  generation   bigint NOT NULL,
  state        text NOT NULL CHECK (state IN ('queued', 'running', 'completed', 'failed')),
  requested_by uuid NOT NULL,
  error        text,
  created_at   timestamptz NOT NULL DEFAULT now(),
  finished_at  timestamptz
);
CREATE UNIQUE INDEX search_reindex_active ON core.search_reindex_runs (household_id, coalesce(kind, '*'))
  WHERE state IN ('queued', 'running');

CREATE TABLE core.activities (
  household_id uuid NOT NULL,
  id           uuid NOT NULL,
  type         text NOT NULL CHECK (type IN ('Create', 'Update', 'Delete', 'Add', 'Remove', 'Move')),
  actor_kind   text NOT NULL, actor_id  uuid NOT NULL,
  object_kind  text NOT NULL, object_id uuid NOT NULL,
  target_kind  text,          target_id uuid,
  origin_kind  text,          origin_id uuid,
  published    timestamptz NOT NULL,
  PRIMARY KEY (household_id, id),
  CHECK ((target_kind IS NULL) = (target_id IS NULL) AND (origin_kind IS NULL) = (origin_id IS NULL))
);
CREATE INDEX activities_feed   ON core.activities (household_id, published DESC, id DESC);
CREATE INDEX activities_object ON core.activities (household_id, object_id, published DESC, id DESC);
CREATE INDEX activities_target ON core.activities (household_id, target_id, published DESC, id DESC) WHERE target_id IS NOT NULL;
CREATE INDEX activities_origin ON core.activities (household_id, origin_id, published DESC, id DESC) WHERE origin_id IS NOT NULL;

-- R22: helper-created policies only. Every table: tenant isolation, plus
-- instance-scope SELECT/DELETE for the purge (R40).
SELECT core.enable_tenant_isolation(t), core.enable_instance_scope(t, ARRAY['SELECT', 'DELETE'])
FROM unnest(ARRAY['core.search_settings', 'core.search_pending', 'core.search_documents',
                  'core.search_tombstones', 'core.search_embeddings', 'core.search_reindex_runs',
                  'core.activities']::regclass[]) AS t;

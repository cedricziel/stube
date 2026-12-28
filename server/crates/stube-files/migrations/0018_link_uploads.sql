-- What an upload request link is receiving now, so that bytes on the way count against
-- its budget, and what it received under an idempotency key, so that a retry is
-- recognised. A row with a lease is in flight; a row without one is a delivered file.
-- Additive. Rollback: stop the new binary and drop link_uploads; the previous binary
-- ignores it.
CREATE TABLE link_uploads (
  household_id uuid NOT NULL,
  link_id text NOT NULL,
  id uuid NOT NULL,
  folder_id uuid NOT NULL,
  held bigint NOT NULL DEFAULT 0 CHECK (held >= 0),
  lease_until timestamptz,
  idempotency_key text,
  content_hash bytea,
  PRIMARY KEY (household_id, link_id, id),
  CHECK (lease_until IS NOT NULL OR (idempotency_key IS NOT NULL AND content_hash IS NOT NULL))
);
CREATE UNIQUE INDEX link_uploads_key ON link_uploads (household_id, link_id, idempotency_key);
CREATE INDEX link_uploads_folder ON link_uploads (household_id, folder_id);
SELECT core.enable_tenant_isolation('link_uploads'::regclass);

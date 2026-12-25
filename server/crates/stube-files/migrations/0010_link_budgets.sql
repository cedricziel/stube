-- What each upload request link has received, so that it cannot fill the server.
-- Additive: links that exist start at zero. Rollback: stop the new binary and drop
-- link_budgets; the previous binary ignores it.
CREATE TABLE link_budgets (
  household_id uuid NOT NULL,
  link_id text NOT NULL,
  files integer NOT NULL DEFAULT 0 CHECK (files >= 0),
  bytes bigint NOT NULL DEFAULT 0 CHECK (bytes >= 0),
  window_started_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  window_files integer NOT NULL DEFAULT 0 CHECK (window_files >= 0),
  PRIMARY KEY (household_id, link_id)
);
SELECT core.enable_tenant_isolation('link_budgets'::regclass);

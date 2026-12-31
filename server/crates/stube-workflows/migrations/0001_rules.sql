-- Rollback: disable Workflows subscriptions and drain workers, then
-- DROP TABLE m_workflows.rules; the previous binary never reads it. Restore the
-- pre-upgrade backup first if rules must be retained.
-- Personal workflow rules. No bearer token or execution authority is stored here.
CREATE TABLE rules (
    household_id uuid NOT NULL,
    id uuid NOT NULL,
    owner_account_id uuid NOT NULL,
    binding_id uuid NOT NULL,
    generation bigint NOT NULL CHECK (generation > 0),
    label text NOT NULL CHECK (label = btrim(label) AND char_length(label) BETWEEN 1 AND 200),
    list_id text NOT NULL CHECK (list_id LIKE 'stube:%' AND char_length(list_id) <= 200),
    approved_scopes text[] NOT NULL CHECK (cardinality(approved_scopes) > 0),
    enabled boolean NOT NULL DEFAULT true,
    revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (household_id, id)
);
SELECT core.enable_tenant_isolation('rules'::regclass);
CREATE INDEX rules_owner ON rules (household_id, owner_account_id);

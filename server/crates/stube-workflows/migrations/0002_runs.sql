-- Rollback: disable Workflows subscriptions and drain workers, then
-- DROP TABLE m_workflows.runs;
-- ALTER TABLE m_workflows.rules DROP CONSTRAINT rules_household_binding_key;
-- The previous binary never reads runs or requires the unique binding. Restore the
-- pre-upgrade backup first if runs or duplicate bindings must be retained.
-- One private crossing run per rule generation, row and revision. No label, list,
-- scope or other execution secret is stored here.
ALTER TABLE rules
    ADD CONSTRAINT rules_household_binding_key UNIQUE (household_id, binding_id);
CREATE TABLE runs (
    household_id uuid NOT NULL,
    id uuid NOT NULL,
    rule_id uuid NOT NULL,
    generation bigint NOT NULL CHECK (generation > 0),
    row_id uuid NOT NULL,
    revision bigint NOT NULL CHECK (revision > 0),
    action text NOT NULL CHECK (action = btrim(action) AND char_length(action) BETWEEN 1 AND 200),
    status text NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'running', 'succeeded', 'failed', 'cancelled', 'stopped')),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (household_id, id),
    FOREIGN KEY (household_id, rule_id) REFERENCES rules (household_id, id) ON DELETE CASCADE,
    UNIQUE (household_id, rule_id, generation, row_id, revision, action)
);
SELECT core.enable_tenant_isolation('runs'::regclass);
CREATE INDEX runs_rule ON runs (household_id, rule_id, created_at DESC, id DESC);

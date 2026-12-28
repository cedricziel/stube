-- Rollback: restore the pre-upgrade backup and start the previous binary.
CREATE TABLE chores (
    household_id uuid NOT NULL,
    id uuid NOT NULL,
    title text NOT NULL CHECK (title = btrim(title) AND char_length(title) BETWEEN 1 AND 200),
    due_on date NOT NULL CHECK (due_on BETWEEN DATE '0001-01-01' AND DATE '9999-12-31'),
    assignee uuid NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (household_id, id)
);

SELECT core.enable_tenant_isolation('chores'::regclass);

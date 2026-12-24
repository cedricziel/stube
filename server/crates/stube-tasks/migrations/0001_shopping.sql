-- Rollback: restore the pre-upgrade backup and start the previous binary.
CREATE TABLE shopping_items (
    household_id uuid NOT NULL,
    id uuid NOT NULL,
    label text NOT NULL CHECK (label = btrim(label) AND char_length(label) BETWEEN 1 AND 200),
    checked boolean NOT NULL DEFAULT false,
    revision bigint NOT NULL DEFAULT 0 CHECK (revision >= 0),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (household_id, id)
);

SELECT core.enable_tenant_isolation('shopping_items'::regclass);

-- Rollback: disable publication and retain the metadata. Restore the
-- pre-upgrade backup before running a binary without this migration.
CREATE TABLE apps (
    household_id uuid NOT NULL,
    id uuid NOT NULL,
    collection_id uuid NOT NULL,
    name text NOT NULL CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 80),
    icon text NOT NULL,
    PRIMARY KEY (household_id, id),
    UNIQUE (household_id, collection_id)
);
SELECT core.enable_tenant_isolation('apps'::regclass);

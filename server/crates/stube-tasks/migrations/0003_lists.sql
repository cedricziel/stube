-- Rollback: restore the pre-upgrade backup and start the previous binary.
CREATE TABLE lists (
    household_id uuid NOT NULL,
    id uuid NOT NULL,
    name text NOT NULL CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 80),
    revision bigint NOT NULL DEFAULT 0 CHECK (revision >= 0),
    legacy text CHECK (legacy IN ('shopping', 'chores')),
    PRIMARY KEY (household_id, id),
    UNIQUE (household_id, legacy)
);
SELECT core.enable_tenant_isolation('lists'::regclass);

-- NULL retains the table's original list for pre-upgrade rows and older clients.
ALTER TABLE shopping_items ADD COLUMN list_id uuid,
    ADD FOREIGN KEY (household_id, list_id) REFERENCES lists (household_id, id);
ALTER TABLE chores ADD COLUMN list_id uuid,
    ADD FOREIGN KEY (household_id, list_id) REFERENCES lists (household_id, id);
CREATE INDEX shopping_by_list ON shopping_items (household_id, list_id, id);
CREATE INDEX chores_by_list ON chores (household_id, list_id, id);

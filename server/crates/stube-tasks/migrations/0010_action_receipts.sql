-- One receipt per household execution key, kept after the item is gone.
-- Rollback: restore the pre-upgrade backup and start the previous binary, which refuses a
-- schema that is newer than it.
CREATE TABLE action_receipts (
    household_id uuid NOT NULL,
    execution_key text NOT NULL,
    account_id uuid NOT NULL,
    list_id uuid NOT NULL,
    item_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (household_id, execution_key),
    FOREIGN KEY (household_id, list_id) REFERENCES lists (household_id, id) ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('action_receipts'::regclass);

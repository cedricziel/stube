-- Roll back by disabling Contacts and retaining the schema, or restore the
-- pre-migration backup after exporting any newly shared contacts.
CREATE TABLE cards (
    household_id uuid NOT NULL,
    href text NOT NULL CHECK (octet_length(href) BETWEEN 1 AND 255),
    uid text NOT NULL CHECK (octet_length(uid) BETWEEN 1 AND 1024),
    etag uuid NOT NULL,
    payload text NOT NULL CHECK (octet_length(payload) BETWEEN 1 AND 65536),
    PRIMARY KEY (household_id, href),
    UNIQUE (household_id, uid)
);
SELECT core.enable_tenant_isolation('cards');

-- Rollback: export new events and restore the pre-upgrade backup and binary.
CREATE TABLE events (
    household_id uuid NOT NULL,
    id uuid NOT NULL,
    href text NOT NULL CHECK (octet_length(href) BETWEEN 1 AND 255),
    uid text NOT NULL CHECK (octet_length(uid) BETWEEN 1 AND 255),
    etag uuid NOT NULL,
    payload text NOT NULL CHECK (octet_length(payload) BETWEEN 1 AND 1048576),
    PRIMARY KEY (household_id, id),
    UNIQUE (household_id, href),
    UNIQUE (household_id, uid)
);
SELECT core.enable_tenant_isolation('events');

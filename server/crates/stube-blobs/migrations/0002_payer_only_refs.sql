-- A reference can charge an account without the account holding the blob: kept
-- history is paid for by whoever displaced it, who gets no claim on the bytes.
-- Rollback: stop writes, restore the backup taken before the upgrade and run the
-- previous binary, which would read every payer as a holder.
ALTER TABLE core.blob_refs ADD COLUMN holds boolean NOT NULL DEFAULT true;

-- files migration 12: the words printed in a PDF, per household and content hash, so a
-- search finds the file by them. Derived and rebuildable: the recurring job `files.pdf-text`
-- fills it, and a missing or older row (`extractor_version`) is made again. Nothing is shared
-- across households. Additive: existing rows and the previous binary are unaffected.
-- Rollback: stop the new binary and drop `content_text` and `nodes_pdf_pending`; the previous
-- binary ignores both and only the words inside PDFs stop being searchable.
CREATE TABLE content_text (
  household_id uuid NOT NULL,
  blob_hash bytea NOT NULL CHECK (octet_length(blob_hash) = 32),
  status text NOT NULL CHECK (status IN ('text', 'no-text', 'protected', 'too-big', 'failed', 'not-pdf')),
  extractor_version smallint NOT NULL CHECK (extractor_version > 0),
  text text NOT NULL DEFAULT '' CHECK (octet_length(text) <= 262144 AND (status = 'text' OR text = '')),
  extracted_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (household_id, blob_hash)
);
SELECT core.enable_tenant_isolation('content_text'::regclass);
-- The idle check and the backlog query of the job read only these rows.
CREATE INDEX nodes_pdf_pending ON nodes (household_id, modified_at DESC)
  WHERE kind = 'file' AND origin = 'managed' AND trashed_at IS NULL
    AND media_type = 'application/pdf' AND blob_hash IS NOT NULL;

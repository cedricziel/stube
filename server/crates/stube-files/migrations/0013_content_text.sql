-- files migration 13: the words printed in a PDF, per household and content hash, so a
-- search finds the file by them. Derived and rebuildable: the recurring job `files.pdf-text`
-- fills it, and a missing or older row (`extractor_version`) is made again. Nothing is shared
-- across households. Additive: existing rows and the previous binary are unaffected.
-- Rollback: stop the new binary and drop `content_text` and `nodes_pdf_pending`; the previous
-- binary ignores both and only the words inside PDFs stop being searchable.
-- The search documents are not part of the schema, and they need care when going back to a
-- binary without this change. This binary indexes a Files node at revision `version * 16 +
-- extractor version`; the previous one indexes at `version`, below every document and removal
-- this binary wrote, and the core replaces a document only by a higher revision (a reindex
-- also only by an equal or higher one, never a lower one: `core.search` `apply_upsert`, test
-- `a_refresh_never_lowers_a_revision`). So while the previous binary runs, a Files edit, rename
-- or restore made after this binary indexed the node does not reach search, and a reindex by
-- the previous binary does not repair it. To repair it there, delete the Files rows
--   DELETE FROM core.search_documents WHERE kind IN ('files/file', 'files/folder');
--   DELETE FROM core.search_tombstones WHERE kind IN ('files/file', 'files/folder');
-- and start a reindex (`POST /api/v1/search/reindex`, kind `files/file`, then `files/folder`).
-- Going forward again needs only a reindex: this binary's revisions are higher than any
-- document of the same node.
CREATE TABLE content_text (
  household_id uuid NOT NULL,
  blob_hash bytea NOT NULL CHECK (octet_length(blob_hash) = 32),
  status text NOT NULL CHECK (status IN ('text', 'no-text', 'protected', 'too-big', 'failed', 'not-pdf', 'later')),
  extractor_version smallint NOT NULL CHECK (extractor_version > 0),
  text text NOT NULL DEFAULT '' CHECK (octet_length(text) <= 262144 AND (status = 'text' OR text = '')),
  extracted_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  -- Set while the file waits to be read again, after the storage could not give it or the
  -- machine kept refusing to run it. A `later` row holds no text; an older row keeps its own.
  retry_after timestamptz,
  PRIMARY KEY (household_id, blob_hash)
);
SELECT core.enable_tenant_isolation('content_text'::regclass);
-- The idle check and the backlog query of the job read only these rows.
CREATE INDEX nodes_pdf_pending ON nodes (household_id, modified_at DESC)
  WHERE kind = 'file' AND origin = 'managed' AND trashed_at IS NULL
    AND media_type = 'application/pdf' AND blob_hash IS NOT NULL;

-- The links and tags written in Markdown notes, so Notes can say what leads to a note.
-- Derived and rebuildable: the job `files.note-index` fills both tables from the files.
-- They name what a note says and never whether its target exists; every answer checks who
-- asks. Rollback: drop note_marks, note_index and nodes_notes and run the previous binary.
CREATE TABLE note_marks (
  household_id uuid NOT NULL,
  note_id uuid NOT NULL,
  kind text NOT NULL CHECK (kind IN ('link', 'embed', 'tag')),
  -- As written: a name or the end of a path, or a tag without its sign.
  text text NOT NULL CHECK (octet_length(text) BETWEEN 1 AND 1000),
  -- The compared form: the last part of the path without `.md`, or the tag, without case.
  key text NOT NULL,
  PRIMARY KEY (household_id, note_id, kind, text),
  FOREIGN KEY (household_id, note_id) REFERENCES nodes (household_id, id) ON DELETE CASCADE
);
CREATE INDEX note_marks_key ON note_marks (household_id, key);
SELECT core.enable_tenant_isolation('note_marks'::regclass);

CREATE TABLE note_index (
  household_id uuid NOT NULL,
  note_id uuid NOT NULL,
  -- The content the marks were read from, and by which rules.
  content_version bigint NOT NULL,
  rules smallint NOT NULL,
  -- Set while the storage could not give the content, or the note is in a dot folder.
  retry_after timestamptz,
  PRIMARY KEY (household_id, note_id),
  FOREIGN KEY (household_id, note_id) REFERENCES nodes (household_id, id) ON DELETE CASCADE
);
SELECT core.enable_tenant_isolation('note_index'::regclass);

-- The job looks for notes without a current row every minute and reads only these.
CREATE INDEX nodes_notes ON nodes (household_id, modified_at DESC)
  WHERE kind = 'file' AND origin = 'managed' AND name ~* '\.(md|markdown)$';

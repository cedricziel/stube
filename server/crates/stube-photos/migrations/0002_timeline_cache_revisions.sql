-- Revisions let the timeline identify a cached response before running its bucket
-- aggregate. The rows are household scoped; state revisions are additionally per
-- account because one member's favourites must not invalidate another member's view.
ALTER TABLE asset_account_state ADD CONSTRAINT asset_account_state_version_positive
  CHECK (version > 0);

CREATE TABLE timeline_revisions (
  household_id uuid PRIMARY KEY,
  photos_revision bigint NOT NULL DEFAULT 0
);
SELECT core.enable_tenant_isolation('timeline_revisions');
SELECT core.enable_instance_scope('timeline_revisions', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE account_state_revisions (
  household_id uuid NOT NULL,
  account_id uuid NOT NULL,
  revision bigint NOT NULL DEFAULT 0,
  PRIMARY KEY (household_id, account_id)
);
SELECT core.enable_tenant_isolation('account_state_revisions');
SELECT core.enable_instance_scope('account_state_revisions', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE FUNCTION bump_photos_timeline_revision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' THEN
    INSERT INTO m_photos.timeline_revisions AS revisions (household_id, photos_revision)
      SELECT household_id, 1 FROM (
        SELECT household_id FROM new_rows UNION SELECT household_id FROM old_rows
      ) changed GROUP BY household_id ORDER BY household_id
    ON CONFLICT (household_id) DO UPDATE
      SET photos_revision = revisions.photos_revision + 1;
  ELSIF TG_OP = 'DELETE' THEN
    INSERT INTO m_photos.timeline_revisions AS revisions (household_id, photos_revision)
      SELECT household_id, 1 FROM old_rows GROUP BY household_id ORDER BY household_id
    ON CONFLICT (household_id) DO UPDATE
      SET photos_revision = revisions.photos_revision + 1;
  ELSE
    INSERT INTO m_photos.timeline_revisions AS revisions (household_id, photos_revision)
      SELECT household_id, 1 FROM new_rows GROUP BY household_id ORDER BY household_id
    ON CONFLICT (household_id) DO UPDATE
      SET photos_revision = revisions.photos_revision + 1;
  END IF;
  RETURN NULL;
END $$;

CREATE TRIGGER assets_timeline_revision_insert AFTER INSERT ON assets
  REFERENCING NEW TABLE AS new_rows FOR EACH STATEMENT
  EXECUTE FUNCTION bump_photos_timeline_revision();
CREATE TRIGGER assets_timeline_revision_update AFTER UPDATE ON assets
  REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows FOR EACH STATEMENT
  EXECUTE FUNCTION bump_photos_timeline_revision();
CREATE TRIGGER assets_timeline_revision_delete AFTER DELETE ON assets
  REFERENCING OLD TABLE AS old_rows FOR EACH STATEMENT
  EXECUTE FUNCTION bump_photos_timeline_revision();

CREATE FUNCTION bump_account_state_revision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' THEN
    INSERT INTO m_photos.account_state_revisions AS revisions
      (household_id, account_id, revision)
      SELECT household_id, account_id, 1 FROM (
        SELECT household_id, account_id FROM new_rows
        UNION
        SELECT household_id, account_id FROM old_rows
      ) changed GROUP BY household_id, account_id ORDER BY household_id, account_id
    ON CONFLICT (household_id, account_id) DO UPDATE
      SET revision = revisions.revision + 1;
  ELSIF TG_OP = 'DELETE' THEN
    INSERT INTO m_photos.account_state_revisions AS revisions
      (household_id, account_id, revision)
      SELECT household_id, account_id, 1 FROM old_rows
      GROUP BY household_id, account_id ORDER BY household_id, account_id
    ON CONFLICT (household_id, account_id) DO UPDATE
      SET revision = revisions.revision + 1;
  ELSE
    INSERT INTO m_photos.account_state_revisions AS revisions
      (household_id, account_id, revision)
      SELECT household_id, account_id, 1 FROM new_rows
      GROUP BY household_id, account_id ORDER BY household_id, account_id
    ON CONFLICT (household_id, account_id) DO UPDATE
      SET revision = revisions.revision + 1;
  END IF;
  RETURN NULL;
END $$;

CREATE TRIGGER account_state_revision_insert AFTER INSERT ON asset_account_state
  REFERENCING NEW TABLE AS new_rows FOR EACH STATEMENT
  EXECUTE FUNCTION bump_account_state_revision();
CREATE TRIGGER account_state_revision_update AFTER UPDATE ON asset_account_state
  REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows FOR EACH STATEMENT
  EXECUTE FUNCTION bump_account_state_revision();
CREATE TRIGGER account_state_revision_delete AFTER DELETE ON asset_account_state
  REFERENCING OLD TABLE AS old_rows FOR EACH STATEMENT
  EXECUTE FUNCTION bump_account_state_revision();

CREATE FUNCTION guard_timeline_revision_truncate() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION '% cannot be truncated because it bypasses timeline revision triggers', TG_TABLE_NAME;
END $$;

CREATE TRIGGER assets_timeline_revision_truncate BEFORE TRUNCATE ON assets
  FOR EACH STATEMENT EXECUTE FUNCTION guard_timeline_revision_truncate();
CREATE TRIGGER account_state_revision_truncate BEFORE TRUNCATE ON asset_account_state
  FOR EACH STATEMENT EXECUTE FUNCTION guard_timeline_revision_truncate();

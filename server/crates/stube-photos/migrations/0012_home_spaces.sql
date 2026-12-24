-- photos migration 12: whose home a Files space is, learned from Files events, so an album
-- left behind keeps only the photos in its leaver's home (family albums 2.3). One row per
-- home space rather than a column on every asset: an asset already records its space, and
-- no existing row is rewritten. Spaces of existing files are filled by a replay of the
-- Files snapshot. Forward-only; rollback:
--   DROP TABLE m_photos.home_spaces;
CREATE TABLE home_spaces (
  household_id uuid NOT NULL,
  space_id uuid NOT NULL,
  account_id uuid NOT NULL,
  PRIMARY KEY (household_id, space_id));
CREATE INDEX home_spaces_by_account ON home_spaces (household_id, account_id);
SELECT core.enable_tenant_isolation('home_spaces');

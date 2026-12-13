-- photos migration 9: albums (photo-albums). An album belongs to one account; it holds
-- items by reference, so deleting an asset drops it from every album and deleting an
-- album keeps every asset. Membership is a table only: the album's one authorization tuple is
-- its owner (design D11, owner-only phase). Forward-only; the rollback drops `album_items`,
-- then `albums`.
CREATE TABLE albums (
  household_id uuid NOT NULL,
  id uuid NOT NULL,
  owner_account uuid NOT NULL,
  title text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 200),
  description text NOT NULL DEFAULT '' CHECK (char_length(description) <= 2000),
  cover_asset_id uuid,
  sort text NOT NULL DEFAULT 'taken_desc'
    CHECK (sort IN ('taken_desc', 'taken_asc', 'added_desc')),
  link_allow_download boolean NOT NULL DEFAULT false,
  link_show_location boolean NOT NULL DEFAULT false,
  revision bigint NOT NULL DEFAULT 1,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id),
  FOREIGN KEY (household_id, cover_asset_id) REFERENCES assets (household_id, id)
    ON DELETE SET NULL (cover_asset_id));
SELECT core.enable_tenant_isolation('albums');

CREATE TABLE album_items (
  household_id uuid NOT NULL,
  album_id uuid NOT NULL,
  asset_id uuid NOT NULL,
  added_by uuid NOT NULL,
  added_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, album_id, asset_id),
  FOREIGN KEY (household_id, album_id) REFERENCES albums ON DELETE CASCADE,
  FOREIGN KEY (household_id, asset_id) REFERENCES assets (household_id, id)
    ON DELETE CASCADE);
CREATE INDEX album_items_by_asset ON album_items (household_id, asset_id);
SELECT core.enable_tenant_isolation('album_items');

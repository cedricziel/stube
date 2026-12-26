-- Rollback after removing the routes: DROP TABLE m_photos.phone_backups;
CREATE TABLE phone_backups (
  household_id uuid NOT NULL,
  account_id uuid NOT NULL,
  device_id uuid NOT NULL,
  observed_ms bigint NOT NULL,
  last_completed_ms bigint,
  completed boolean NOT NULL,
  done integer NOT NULL,
  failed integer NOT NULL,
  queued integer NOT NULL,
  skipped integer NOT NULL,
  unread_shared integer NOT NULL,
  PRIMARY KEY (household_id, account_id, device_id)
);
SELECT core.enable_tenant_isolation('phone_backups');

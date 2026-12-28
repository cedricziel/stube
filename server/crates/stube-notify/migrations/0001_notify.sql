-- core/notify migration 1: the inbox and each account's switches
-- (notifications-and-outbound design D4 and D13).

CREATE TABLE core.notifications (
  household_id uuid NOT NULL,
  id           uuid NOT NULL,
  account_id   uuid NOT NULL,
  kind         text NOT NULL,
  category     text NOT NULL,
  title        text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 120),
  body         text NOT NULL CHECK (char_length(body) <= 500),
  subject      text,
  actor        uuid,
  dedup_key    text,
  created_at   timestamptz NOT NULL DEFAULT now(),
  read_at      timestamptz,
  PRIMARY KEY (household_id, id)
);
CREATE UNIQUE INDEX notifications_dedup
  ON core.notifications (household_id, account_id, kind, dedup_key) WHERE dedup_key IS NOT NULL;
CREATE INDEX notifications_inbox ON core.notifications (household_id, account_id, id DESC);
CREATE INDEX notifications_unread
  ON core.notifications (household_id, account_id, id DESC) WHERE read_at IS NULL;
CREATE INDEX notifications_subject
  ON core.notifications (household_id, subject) WHERE subject IS NOT NULL;
SELECT core.enable_tenant_isolation('core.notifications');
-- The household purge deletes in instance scope.
SELECT core.enable_instance_scope('core.notifications', ARRAY['SELECT', 'DELETE']);

CREATE TABLE core.notification_preferences (
  household_id uuid NOT NULL,
  account_id   uuid NOT NULL,
  prefs        jsonb NOT NULL,
  updated_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, account_id)
);
SELECT core.enable_tenant_isolation('core.notification_preferences');
SELECT core.enable_instance_scope('core.notification_preferences', ARRAY['SELECT', 'DELETE']);

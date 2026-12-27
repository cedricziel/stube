-- core/authz migration 7: members who left a share with the household (change
-- photos-album-leave-household). The row goes with the share, so a new share grants
-- again, and with the membership, so whoever rejoins starts over. Forward-only;
-- rollback:
--   DROP TABLE core.share_declines;
CREATE TABLE share_declines (
  household_id uuid NOT NULL,
  tuple_id uuid NOT NULL REFERENCES authz_tuples (id) ON DELETE CASCADE,
  account_id uuid NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, tuple_id, account_id),
  FOREIGN KEY (household_id, account_id) REFERENCES memberships ON DELETE CASCADE);
CREATE INDEX share_declines_by_tuple ON share_declines (tuple_id);
CREATE INDEX share_declines_by_member ON share_declines (household_id, account_id);
SELECT core.enable_tenant_isolation('share_declines');
SELECT core.enable_instance_scope('share_declines', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

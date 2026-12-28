-- core/notify migration 2: a dismissed notification stays, unseen, so its dedup key
-- still stops the same event from delivering it again. Retention removes it.
-- Rollback: ALTER TABLE core.notifications DROP COLUMN dismissed_at;
-- dismissed notifications then show again.

ALTER TABLE core.notifications ADD COLUMN dismissed_at timestamptz;

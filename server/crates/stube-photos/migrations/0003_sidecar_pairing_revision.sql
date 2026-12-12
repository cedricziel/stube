-- photos migration 3: each sidecar row records the pairing rule that placed it. Rows from
-- before this migration read 0; the pairing recovery subscriber re-pairs them once and moves
-- them to 1, which makes the recovery idempotent without remembering event positions.
-- Schema only: no row is rewritten here. Forward-only; the rollback is
-- `ALTER TABLE sidecar_files DROP COLUMN pairing_revision` (the recovery then runs again on
-- the next upgrade, which is harmless).
ALTER TABLE sidecar_files ADD COLUMN pairing_revision smallint NOT NULL DEFAULT 0;

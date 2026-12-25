-- core/identity migration 16: when a household administrator signed the member
-- out. The household accepts only later sign-ins. An older server ignores the
-- column, so rolling back needs no step.
ALTER TABLE memberships ADD COLUMN signed_out_at timestamptz;

-- When an invitation was created, so owners and admins see the pending
-- list in order. Rows before this migration get the time it ran.
ALTER TABLE invitations ADD COLUMN created_at timestamptz NOT NULL DEFAULT now();

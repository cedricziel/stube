-- music migration 6: how far a household's catch-up with Files is (stube_sdk::catch_up). While
-- Music is off for a household it gets no Files events, so afterwards it asks Files about every
-- track and cover. A household without a row has yet to do so.
-- Schema only. Rollback: an older binary refuses a database with a migration it does not know.
-- Go back by restoring the backup made before the update with the previous image.
CREATE TABLE file_catch_up (
  household_id uuid PRIMARY KEY,
  -- Changes when Music is turned on, so a step that started before cannot end the new run.
  run uuid NOT NULL,
  -- Music has nothing that it passes on by itself, so this first part of a run is empty.
  granted boolean NOT NULL DEFAULT true,
  after uuid,
  -- Files could not answer for some file, so another run follows.
  unsure boolean NOT NULL DEFAULT false,
  -- Null once a run is done.
  due_at timestamptz DEFAULT now());
SELECT core.enable_tenant_isolation('file_catch_up');

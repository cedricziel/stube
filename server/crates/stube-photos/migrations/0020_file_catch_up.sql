-- photos migration 20: how far a household's catch-up with Files is (photos SA-12). While Photos
-- is off for a household it gets no Files events, so afterwards it asks Files about every photo.
-- A household without a row has yet to do so, which includes every one that exists at the update.
-- Schema only. Rollback: DROP TABLE m_photos.file_catch_up;
CREATE TABLE file_catch_up (
  household_id uuid PRIMARY KEY,
  -- Changes when Photos is turned on, so a step that started before cannot end the new run.
  run uuid NOT NULL,
  -- First the photos that a shared album shows, then all of them.
  granted boolean NOT NULL DEFAULT true,
  after uuid,
  -- Files could not answer for some photo, so another run follows.
  unsure boolean NOT NULL DEFAULT false,
  -- Null once a run is done.
  due_at timestamptz DEFAULT now());
SELECT core.enable_tenant_isolation('file_catch_up');

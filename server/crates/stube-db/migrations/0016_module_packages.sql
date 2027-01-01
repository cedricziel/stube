-- core/db migration 16: modules that an instance administrator installed from a release
-- (module-installation design D1 and D2). It is the only place that holds them.
-- Rollback (R23): `DROP TABLE core.module_packages;`. The previous binary neither reads nor
-- writes it. Installed modules are lost, their records are not.
CREATE TABLE module_packages (
  id uuid PRIMARY KEY,
  -- `owner/name` as asked for. A new repository can take an old name, so what counts after
  -- the download is `repository_id`.
  repository text NOT NULL,
  repository_id bigint,
  version text NOT NULL,
  state text NOT NULL DEFAULT 'fetching'
    CHECK (state IN ('fetching', 'checking', 'failed', 'ready', 'approved', 'retired')),
  failure text,
  failure_detail text,
  module_id text,
  module_name text,
  manifest bytea,
  component bytea,
  -- Over both files.
  sha256 bytea,
  actions jsonb,
  -- No foreign key: finished jobs are pruned.
  job_id uuid NOT NULL,
  -- No foreign keys: a version outlives the accounts.
  requested_by uuid NOT NULL,
  requested_at timestamptz NOT NULL DEFAULT now(),
  approved_by uuid,
  approved_at timestamptz,
  CHECK ((state = 'failed') = (failure IS NOT NULL)),
  -- Whoever has files was checked, and nothing else keeps any.
  CHECK (num_nonnulls(repository_id, module_id, module_name, manifest, component, sha256, actions)
    = CASE WHEN state IN ('ready', 'approved', 'retired') THEN 7 ELSE 0 END),
  CHECK (state NOT IN ('approved', 'retired') OR num_nonnulls(approved_by, approved_at) = 2)
);
CREATE UNIQUE INDEX module_packages_approved ON module_packages (module_id)
  WHERE state = 'approved';
SELECT core.enable_instance_scope('module_packages', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

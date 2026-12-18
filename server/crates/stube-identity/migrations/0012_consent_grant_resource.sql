-- Consent grants per resource (identity design.md §3, `oidc-provider` spec "Consent
-- grants are bound to their resource"): a grant says which audience the person agreed to, so an
-- `/mcp` approval never authorizes `/api` for the same client and scopes, nor the reverse,
-- and the two coexist. A row that exists before this migration records no audience, so it
-- is kept as `legacy` and matches neither resource: the next request for either one asks
-- the person again. Nothing is deleted or rewritten.
--
-- Rollback: forward-only. Restore the pre-upgrade backup and start the previous binary; the
-- previous binary cannot write grants into this shape.
ALTER TABLE consent_grants
  ADD COLUMN resource text NOT NULL DEFAULT 'legacy'
  CHECK (resource IN ('api', 'mcp', 'legacy'));
ALTER TABLE consent_grants ALTER COLUMN resource DROP DEFAULT;
ALTER TABLE consent_grants DROP CONSTRAINT consent_grants_pkey;
ALTER TABLE consent_grants ADD PRIMARY KEY (account_id, client_id, household_id, resource);

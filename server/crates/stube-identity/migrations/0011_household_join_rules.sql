-- Household join rules (identity design.md §3, `federation` spec "Household join
-- rules"): a household's owners and admins propose a rule, an instance admin approves
-- it, and only an `active` rule offers a membership at login. They name an upstream
-- identity provider, whose table is declared here because the rules cannot exist
-- without it; the provider service and admin CRUD still belong to *federation*.
CREATE TABLE identity_providers (
  id uuid PRIMARY KEY,
  slug text NOT NULL UNIQUE,
  display_name text NOT NULL,
  issuer text NOT NULL,
  client_id text NOT NULL,
  client_secret_sealed bytea,
  scopes text[] NOT NULL DEFAULT '{}',
  enabled boolean NOT NULL DEFAULT true,
  allow_account_creation boolean NOT NULL DEFAULT true,
  trusted_for_auto_join boolean NOT NULL DEFAULT false
);
SELECT core.enable_instance_scope('identity_providers', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

CREATE TABLE household_join_rules (
  id uuid PRIMARY KEY,
  household_id uuid NOT NULL REFERENCES households ON DELETE CASCADE,
  provider_id uuid NOT NULL REFERENCES identity_providers ON DELETE CASCADE,
  match_kind text NOT NULL CHECK (match_kind IN ('email_domain', 'claim')),
  claim text,
  value text NOT NULL,
  role text NOT NULL CHECK (role IN ('member', 'guest')),
  status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'active')),
  approved_by uuid
);
CREATE INDEX household_join_rules_household ON household_join_rules (household_id);
SELECT core.enable_instance_scope('household_join_rules', ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE']);

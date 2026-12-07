-- MCP approvals, audit and confirmation nonces (mcp-host design D4).

CREATE TABLE core.mcp_approvals (
  id                uuid        PRIMARY KEY,
  household_id      uuid        NOT NULL REFERENCES core.households(id),
  account_id        uuid        NOT NULL REFERENCES core.accounts(id),
  client_id         text        NOT NULL,
  scopes            text[]      NOT NULL,
  tool_snapshot     text[]      NOT NULL,
  unattended_writes boolean     NOT NULL DEFAULT false,
  approved_at       timestamptz NOT NULL DEFAULT now(),
  revoked_at        timestamptz
);
CREATE UNIQUE INDEX mcp_approvals_active
  ON core.mcp_approvals (household_id, account_id, client_id)
  WHERE revoked_at IS NULL;

CREATE TABLE core.mcp_audit (
  id               uuid        PRIMARY KEY,
  household_id     uuid        NOT NULL REFERENCES core.households(id),
  account_id       uuid        NOT NULL,
  client_id        text        NOT NULL,
  tool             text        NOT NULL,
  arguments_hmac   bytea       CHECK (arguments_hmac IS NULL OR octet_length(arguments_hmac) = 32),
  outcome          text        NOT NULL CHECK (outcome IN ('ok','tool_error','denied_scope','rate_limited',
                     'input_required','confirmation_required','declined','cancelled','internal_error')),
  problem_type     text,
  protocol_version text        NOT NULL,
  duration_ms      integer     NOT NULL CHECK (duration_ms >= 0),
  count            integer     NOT NULL DEFAULT 1 CHECK (count >= 1),
  created_at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX mcp_audit_by_household ON core.mcp_audit (household_id, id DESC);
CREATE INDEX mcp_audit_by_account   ON core.mcp_audit (household_id, account_id, id DESC);

CREATE TABLE core.mcp_confirmations (
  nonce        uuid        PRIMARY KEY,
  household_id uuid        NOT NULL REFERENCES core.households(id),
  expires_at   timestamptz NOT NULL
);

SELECT core.enable_tenant_isolation('core.mcp_approvals');
SELECT core.enable_tenant_isolation('core.mcp_audit');
SELECT core.enable_tenant_isolation('core.mcp_confirmations');
SELECT core.enable_instance_scope('core.mcp_audit', ARRAY['DELETE']);
SELECT core.enable_instance_scope('core.mcp_confirmations', ARRAY['DELETE']);
SELECT core.enable_instance_scope('core.mcp_approvals', ARRAY['DELETE']);

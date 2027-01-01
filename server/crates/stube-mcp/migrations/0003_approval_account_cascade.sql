-- Deleting an account removes its MCP approvals, active or revoked, together with the
-- account (issue #3550).
-- Rollback: forward-only. Restore the pre-upgrade backup and start the previous binary.
ALTER TABLE core.mcp_approvals
  DROP CONSTRAINT mcp_approvals_account_id_fkey,
  ADD CONSTRAINT mcp_approvals_account_id_fkey
    FOREIGN KEY (account_id) REFERENCES core.accounts(id) ON DELETE CASCADE;

## Decisions

Use the single-object REST listing and its sealed cursor. Treat summaries as untrusted. Require Files scope as well as core scope. Return the page unchanged so group and household grants remain distinguishable from account grants.

Bind confirmation to the global share, Files object, account, role and ETag. Render only validated IDs and role. Under the household lock require share authority even for a recipient, match the stored grant and reuse REST removal, audit and dev.stube.core.share.deleted publication. Check view and edit through the engine after removal. Report a snapshot at removal, never promise that other routes disappeared.

Store the response in transactional MCP replay. Recheck authority on the bound object and live approval on retry because the tuple is gone. Never remove a replacement grant.

## Impact

Reuse core.authz_tuples, core.authz_audit and core.mcp_approvals. No new tables, migrations, event consumers, disk formats or contract changes. Removing the tools rolls back exposure without restoring withdrawn access.

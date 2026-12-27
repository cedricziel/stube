## Context

POST /shares can replace a grant. A person confirming creation has authorized no such change.

## Decisions

Use MCP form elicitation with schema-validated IDs and a viewer or editor role. Require live approval before resolving the object. Use the REST service and its household lock, rejecting replacement in the transaction. Store the result with core.authz_tuples, core.authz_audit and the existing dev.stube.core.share.created event. Recheck access on replay. A lost response cannot recreate a withdrawn grant.

## Impact

No new tables, subscriptions, disk formats, SDK or WIT changes. Files stay readable on disk. Existing REST clients can still edit permissions.

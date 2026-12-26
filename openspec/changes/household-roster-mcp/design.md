## Context

The account may belong to more than one household. Its token and the current MCP consent snapshot bound this read.

## Goals / Non-Goals

Return only the current household roster. Leave the existing identity restrictions on credentials and privileged changes intact.

## Decisions

Share the member projection and both permission checks through the identity API handle. Use the existing core module context. The no-argument tool requires core read scope and treats user-written names as untrusted. The MCP host expands core write to effective core read for approved reads as required by mcp-auth. REST scopes stay unchanged. No schema, event, file, module contract or OpenAPI changes.

## Risks / Trade-offs

The roster includes email for managers, as REST does. Describe that in consent and preserve redaction for everyone else. Previously approved snapshots do not include the new tool.

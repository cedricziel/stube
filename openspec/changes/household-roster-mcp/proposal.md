## Why

A member using an approved assistant can see which households they belong to but cannot check who belongs to the current household before sharing (#1835).

## What Changes

Add the read-only `core_list_household_members` tool using the same identity service as `GET /api/v1/household/members`. Keep OAuth consent and RFC 9457 errors. Compare with web Settings → Households and Hub Settings → Household members. Track live cross-client proof in #1835.

## Capabilities

### New Capabilities

- `household-roster-mcp`: review membership through an approved connection.

### Modified Capabilities

None.

## Impact

Identity and MCP are cross-cutting core concerns. The REST wire contract stays unchanged. No invitation links, credential actions, instance management or backup data.

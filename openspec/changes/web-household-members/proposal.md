## Why

Ordinary members cannot open Admin to see who belongs to the household before sharing. They need the same review in web Settings as in Hub Settings → Household members (#1835).

## What Changes

Show a read-only variant of the member list from the current household in Settings → Households.

## Capabilities

### New Capabilities

- `web-household-members`: read the active household roster from Settings.

### Modified Capabilities

None.

## Impact

Use GET /household/members. MCP parity is tracked as core_list_household_members under #1835. No new permissions, mutations, instance management or backup controls.

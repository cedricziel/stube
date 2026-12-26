## Why

A member checking their own devices can accidentally end a session with one click, particularly when several devices share an app name. They need a chance to check the selected sign-in before losing access there (#1835).

## What Changes

- Confirm one session in web Settings using the same details as its row.
- Keep this device separate and leave the existing bulk action alone.

## Capabilities

### New Capabilities

- `member-session-controls`: review and confirm sign-out of another session belonging to the signed-in person.

### Modified Capabilities

None.

## Impact

Web Settings and sign-in guidance only. The existing identity API owns authorization. Native controls, MCP parity and household administration remain separate work under #1835. No instance administration, backup health or new permissions.

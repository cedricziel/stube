## Why

Hub names the active household but a person cannot see who else belongs before sharing with it (#1835).

## What Changes

Show a native roster with names, usernames and household roles in Settings. Let an owner or admin remove a member there, after a confirmation that says what happens. Let any member leave the household there too.

## Capabilities

### New Capabilities

- `hub-household-members`: review membership of the active household.

### Modified Capabilities

None.

## Impact

General app only. Reuse the authorized household roster. No changes to permissions, instance administration, backup or sharing. Removal uses the existing `DELETE /api/v1/household/members/{id}`.

Signing a member out stays on the web: that route needs a sign-in within the last 10 minutes, and Hub has no step-up flow yet.

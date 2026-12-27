## Why

Hub names the active household but a person cannot see who else belongs before sharing with it (#1835).

## What Changes

Show a native roster with names, usernames and household roles in Settings. Let an owner or admin remove a member there, after a confirmation that says what happens. Let any member leave the household there too. Let an owner or admin sign a member out of all devices, for example after a lost phone, with a fresh sign-in when the server asks for one.

## Capabilities

### New Capabilities

- `hub-household-members`: review membership of the active household.
- `app-step-up`: ask for a fresh sign-in in a Stube app for one sensitive action.

### Modified Capabilities

None.

## Impact

General app and the shared client. Reuse the authorized household roster. No changes to permissions, instance administration, backup or sharing. Removal uses the existing `DELETE /api/v1/household/members/{id}`.

Signing a member out uses the existing `POST /api/v1/household/members/{id}/sign-out`, which needs a sign-in within the last 10 minutes. No server change. Other routes that need a recent sign-in stay on the web.

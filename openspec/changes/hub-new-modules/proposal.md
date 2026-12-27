## Why

A household that upgrades its server gets Calendar and Contacts, but cannot use
them from Hub without help (#1828, #1829). Hub asks for sign-in scopes from the
module list it saved when the server was added, so signing out and in does not
help. An owner cannot turn a module on in Hub either, and an older sign-in is
told it has no access.

## What Changes

- Hub sign-in asks for the scopes of the modules the server serves now.
- Hub asks an older sign-in to sign in again when it lacks a module's scope.
- Settings → Modules lets a household owner or admin turn a module on.

## Capabilities

### New Capabilities

- `hub-new-modules`: reach a module the server or household gained after sign-in.

### Modified Capabilities

None.

## Impact

Client change in `stube_core` and the General app. No core or module change and
no new REST endpoint or MCP tool: Hub calls the existing
`PUT /api/v1/household/modules/{id}`, which web Admin → Apps also uses.
Scopes follow OAuth 2.0 (RFC 6749 §3.3). Turning a module off stays on the web.

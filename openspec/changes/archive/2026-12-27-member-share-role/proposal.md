## Why

Files owners using an approved agent can grant or withdraw access but cannot change a viewer to an editor without risking a gap in access or losing the expiry.

## What Changes

Add core_update_share under authorization 15.2 for role changes to a single direct Files account grant. Leave expiry, audience, links, groups and invitations out of scope.

## Capabilities

### New Capabilities

- `member-share-role` covers confirmed, versioned role changes.

## Impact

Core owns cross-module authorization and MCP elicitation. Use the existing PATCH /api/v1/shares/{id} service, RFC 9110 preconditions and RFC 9457 problems. Files web and Hub sharing controls stay on REST. Track client evidence in [#1834](https://github.com/cedricziel/stube/issues/1834).

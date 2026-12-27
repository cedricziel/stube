## Why

Files owners using an approved agent can inspect and remove direct grants but must switch clients to share a private item. A confirmed grant lets one household member open it.

## What Changes

Add core_share for one account and one Files item under authorization task 15.2. Keep role edits, links and invitations out of scope.

## Capabilities

### New Capabilities

- `member-share-creation` covers confirmed, create-only Files grants.

## Impact

Core authorization and MCP own cross-module access and consent. REST, web and Hub retain POST /api/v1/shares.

Use MCP elicitation and RFC 9457 problems. Files web and Hub use their sharing controls. Follow [#1834](https://github.com/cedricziel/stube/issues/1834) for remaining client paths.

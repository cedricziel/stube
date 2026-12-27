## Why

Files owners can stop a guest link through an agent but cannot identify and withdraw a member's direct grant. They need to see whether the member can still read or edit through another grant.

## What Changes

- Expose core authorization's GET /api/v1/shares?object= through core_list_shares for Files files and folders.
- Add core_unshare over DELETE /api/v1/shares/{id} with MCP elicitation, a version check and an effective access result. Show one removal on retry.
- Keep Files web and Hub sharing controls on REST. Track remaining client evidence in [#1834](https://github.com/cedricziel/stube/issues/1834). Exclude invitations, role edits, group removal, link secrets and compatibility adapters.

## Capabilities

### New Capabilities

- `member-share-revocation` covers the Files subset of the planned core sharing tools.

## Impact

Core owns cross-module authorization and MCP consent. REST and SDK contracts stay unchanged. Use MCP tools and elicitation, RFC 9457 problems and existing entity tags.

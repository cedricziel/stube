## Why

A person managing a shared folder or file has to remove a member and share again to change their role in Files. That interrupts access and can discard an expiry.

## What Changes

Let the sharer change a direct member's role in Details on the web and in Apple Hub. Reopen Details to see the saved role on the same grant. Leave groups, household grants, links and other apps alone.

## Capabilities

### New Capabilities

- `files-member-role` covers direct role changes in Files.

## Impact

Files uses the existing RFC 9110 If-Match precondition on PATCH. No REST, MCP or core changes. The authorization spec names core_update_share, but this base has no such MCP tool. Track MCP parity and physical device evidence in [#1834](https://github.com/cedricziel/stube/issues/1834).

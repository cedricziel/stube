# Collect files without exposing submissions

## Why

A household member collecting forms from two guests cannot use a viewer link.
It would reveal the folder and offers no way to send a file. For #1607 the
owner should be able to request both forms, see both in Files and stop
collection from one list. Neither guest should learn what anyone submitted.

## What Changes

- Allow a folder owner with edit and share access to issue an expiring upload-only link.
- Accept one bounded file per submission, with an acknowledgement and no read access.
- Show a guest form and a central list of the owner's active requests with revocation.
- Leave member sharing (#1602), viewer links, public browsing, native clients,
  resumable guest uploads and Nextcloud compatibility out of scope.

## Capabilities

### New Capabilities

- `files-guest-requests` covers collection, isolation, expiry and owner control.

### Modified Capabilities

None archived. This extends the pending Files sharing and authorization specs.

## Impact

Files owns submission and owner controls. Core owns the cross-cutting link
authorization, redemption, listing and public shell entry. Reuse POST and DELETE
on /api/v1/share-links and its id route, POST /api/v1/share-links/redeem,
and extend GET /api/v1/share-links with an own-links filter. Add POST
/api/files/v1/submissions/{id}. Use RFC 3339 expiry, RFC 9457 errors
and HTTP bearer authentication. Add core_list_my_links.
ParityExemption applies to bearer creation, anonymous redemption and binary
submission. Keep revocation on the existing authenticated DELETE until the MCP
host can enforce destructive confirmation and idempotency (mcp-host group 9).
No bearer or link URL enters MCP.

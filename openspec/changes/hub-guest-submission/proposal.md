## Why

Guests receiving a Files request need a browser today. For [#1834](https://github.com/cedricziel/stube/issues/1834), an iPhone or Mac user should be able to confirm the server, choose one file and see its receipt in signed-out Hub.

## What Changes

Add a guest action to Find your Stube. Paste a private link, review its HTTPS origin before connecting, then review the returned folder ID and filename before sending.

## Capabilities

### New Capabilities

- `hub-guest-submission` covers anonymous submission from Hub.

### Modified Capabilities

None.

## Impact

Hub and the shared connect screen use the existing web guest flow at /s/, POST /api/v1/share-links/redeem and POST /api/files/v1/submissions/{folder}. No core, REST or MCP changes. Guest secrets remain excluded from MCP. Use RFC 3986 fragments and RFC 6750 bearer headers. No browsing, automatic link interception, password entry or member operations.

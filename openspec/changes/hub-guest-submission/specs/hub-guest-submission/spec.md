## Purpose

Let a guest confirm an upload destination and send a file from signed-out Apple Hub.

## ADDED Requirements

### Requirement: Private submission
Hub SHALL use only guest credentials in memory, never log or persist the link or token, follow redirects, or pass them to MCP.

#### Scenario: Confirm before connecting
- **WHEN** a signed-out guest pastes an HTTPS Files request
- **THEN** Hub shows the origin and waits for confirmation before redemption
- **AND** malformed links and responses without a local Files submission path cannot start an upload

#### Scenario: Review and retry
- **WHEN** a guest selects one file up to 100 MiB and confirms sending to the displayed server and folder ID
- **THEN** Hub shows a receipt only on HTTP 204 as on the web
- **AND** after a lost reply a retry sends identical bytes and Idempotency-Key

#### Scenario: Changed file
- **WHEN** the chosen file shrinks or grows while Hub reads it
- **THEN** Hub shows the read error without uploading
- **AND** the guest can choose a file again

#### Scenario: Cancel
- **WHEN** the guest cancels picking or leaves before sending
- **THEN** Hub sends no file

#### Scenario: Closed or denied
- **WHEN** an expired or revoked request returns 404 urn:stube:problem:not-found or 401 urn:stube:problem:unauthenticated or access is denied with 403 urn:stube:problem:forbidden
- **THEN** Hub offers no upload or receipt for that authorization

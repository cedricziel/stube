## Purpose

Let a household member review an assistant’s album choice in signed-in Photos and decide independently whether to save its originals.

## ADDED Requirements

### Requirement: Suggest one accessible album

Photos SHALL make one short-lived suggestion available to the same account and household on the same instance. REST and MCP SHALL enforce the same access and return equivalent results.

#### Scenario: Owner or shared viewer
- **WHEN** an authorized member submits a visible global album ID with PUT or the approved suggestion tool
- **THEN** only pending status is returned and no client opens, share is created or download address is minted
- **AND** an authorized GET or approved read tool returns only the exact album ID and expiry

#### Scenario: Denied or invalid suggestion
- **WHEN** the caller submits a malformed ID, lacks required scope, is a link principal or names a missing, foreign or inaccessible album
- **THEN** the service records nothing and returns respectively 400 `urn:stube:problem:validation`, 403 `urn:stube:problem:forbidden` for insufficient scope or link access, or 404 `urn:stube:problem:not-found` for an unavailable album
- **AND** MCP withholds unapproved tools and preserves host error mapping without exposing the target

#### Scenario: Retry without redirecting the member
- **WHEN** the same authorized PUT is retried with the same Idempotency-Key during the two-minute lifetime
- **THEN** one entry remains with the same deadline and the identical serialized expiry on every read, a competing album receives 409 `urn:stube:problem:conflict`, and a full store refuses a new entry with 503 `urn:stube:problem:not-ready`

#### Scenario: Private, expiring state
- **WHEN** another account, household or instance looks for that suggestion, or the suggestion expires, is lost or the viewer loses album access
- **THEN** an otherwise authorized lookup has the same 404 `urn:stube:problem:not-found` outcome as an absent suggestion, even if the other account independently sees the album

### Requirement: Confirm before navigating and save separately

Web Photos and Apple Hub SHALL let the member review the current suggestion inside Photos. Only explicit confirmation in that client may navigate. The assistant SHALL receive no credentials, address, path, synthesized server URL, download token, destination or file bytes.

#### Scenario: Two albums share a title
- **WHEN** the member checks the active server, account, household and exact album identity and chooses Open album
- **THEN** Photos revalidates the target and opens only the confirmed ID without starting a download
- **AND** only a subsequent explicit save uses authenticated REST to export currently authorized originals

#### Scenario: Cancel or lose access
- **WHEN** the member cancels review, changes session, loses access or receives a changed or expired suggestion before confirmation
- **THEN** the client discards the review without navigation, fallback search, automatic switching or transfer
- **AND** if access is lost after opening, a denied save offers no file and reveals no hidden item details

#### Scenario: Cancel during save
- **WHEN** a member cancels preparation or dismisses the native picker
- **THEN** the client reports no successful save and clears staging without publishing a partial file

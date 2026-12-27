# member-share-creation Specification

## Purpose

Let a Files owner confirm one new direct household account grant through an approved agent.

## Requirements

### Requirement: Confirm a new direct Files grant

Core SHALL require explicit confirmation of the validated file or folder ID, household account ID and viewer or editor role for core_share, even under unattended writes. It SHALL use the REST authorization and grant service and never create links.

#### Scenario: Share and withdraw

- **WHEN** an owner confirms a new grant
- **THEN** the recipient gains the same access as POST /api/v1/shares, GET and core_list_shares show the grant and core_unshare can remove it

#### Scenario: Retry after withdrawal

- **WHEN** an authorized agent retries the same idempotency_key after removal
- **THEN** the original result returns without another grant or audit entry

#### Scenario: Existing grant

- **WHEN** a new key targets an existing direct grant
- **THEN** 409 urn:stube:problem:conflict leaves its role and expiry intact

#### Scenario: Missing approval

- **WHEN** current Files or core write approval is missing
- **THEN** 403 urn:stube:problem:forbidden reveals nothing about object existence, including on retry

#### Scenario: Invalid target

- **WHEN** an agent supplies a link or a nonmember
- **THEN** 400 urn:stube:problem:validation creates no grant

#### Scenario: Missing confirmation

- **WHEN** the app cannot ask for confirmation
- **THEN** 403 urn:stube:problem:mcp:confirmation-required leaves access unchanged

#### Scenario: REST retry

- **WHEN** a Files web or Hub owner retries POST /api/v1/shares with the same Idempotency-Key
- **THEN** the same grant returns and a viewer lacking share authority receives 403 urn:stube:problem:forbidden for creation through REST or MCP

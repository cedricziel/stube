# member-share-revocation Specification

## Purpose

Let a Files owner identify and confirm removal of one direct account grant and see which permissions remain.

## Requirements

### Requirement: Inspect Files shares

An approved agent SHALL list one Files object's direct grants with the REST share check and pagination, without link secrets.

#### Scenario: Identify a grant

- **WHEN** an owner lists a folder through core_list_shares and GET /api/v1/shares
- **THEN** both pages identify the same shares, subjects, roles and versions

#### Scenario: Denied listing

- **WHEN** a viewer without share authority lists the folder
- **THEN** both paths report 403 urn:stube:problem:forbidden

### Requirement: Withdraw one direct grant

Core SHALL require current core and Files write approval, object share authority and explicit confirmation for each new core_unshare, even with unattended writes.

#### Scenario: A parent still grants access

- **WHEN** an owner confirms removal of a direct editor grant beneath a shared folder
- **THEN** only that account grant disappears as with REST DELETE and the result reports remaining view and edit permissions at removal

#### Scenario: Retry

- **WHEN** the authorized caller repeats the same MCP idempotency_key or REST Idempotency-Key
- **THEN** the successful response repeats without a second removal or audit entry

#### Scenario: Denied removal

- **WHEN** a different viewer lacks share authority
- **THEN** REST and MCP report 403 urn:stube:problem:forbidden and leave the grant intact

#### Scenario: Changed grant

- **WHEN** the grant version no longer matches
- **THEN** MCP reports 412 urn:stube:problem:precondition-failed without removal

#### Scenario: An app cannot ask

- **WHEN** a new removal arrives without elicitation support
- **THEN** MCP reports 403 urn:stube:problem:mcp:confirmation-required and leaves the grant intact

#### Scenario: Wrong recipient

- **WHEN** the confirmed account differs from the grant's direct subject
- **THEN** MCP reports 404 urn:stube:problem:not-found without removal

#### Scenario: A guest URL is pasted

- **WHEN** an agent submits a guest URL as a share ID
- **THEN** MCP reports 400 urn:stube:problem:validation without echoing the URL

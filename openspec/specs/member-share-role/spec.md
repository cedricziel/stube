# member-share-role Specification

## Purpose

Let a Files owner change an account's role without replacing its grant or extending access.

## Requirements

### Requirement: Confirm a Files role change

Core SHALL explicitly confirm the validated object, grant, account and both roles for core_update_share even under unattended writes. It SHALL preserve the subject, audience and expiry and check the listed etag under lock.

#### Scenario: Change a role

- **WHEN** an owner changes a direct viewer to editor
- **THEN** MCP and REST PATCH with If-Match return the same grant identity and expiry with an updated role and version

#### Scenario: Retry

- **WHEN** the owner retries the same idempotency_key or REST Idempotency-Key
- **THEN** the original result returns without another audit entry or change

#### Scenario: Wrong grant

- **WHEN** the confirmed object or account differs from the grant
- **THEN** MCP reports 404 urn:stube:problem:not-found without changing it

#### Scenario: Stale version

- **WHEN** another edit changed the version
- **THEN** REST and MCP report 412 urn:stube:problem:precondition-failed

#### Scenario: Denied access

- **WHEN** the caller lacks share authority or the agent lacks current core and Files write approval
- **THEN** 403 urn:stube:problem:forbidden prevents changes and replay without disclosing grant existence

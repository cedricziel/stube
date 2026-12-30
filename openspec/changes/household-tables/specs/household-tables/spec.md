# Manage one inventory across clients

## Purpose

Tables will offer the same authorized outcomes through REST and MCP and let members complete the workflow in web and Hub.

## ADDED Requirements

### Requirement: Manage one inventory across clients

Tables SHALL offer the same authorized outcomes through REST and MCP and let members complete the workflow in web and Hub.

#### Scenario: Build an inventory
- **WHEN** a member creates and renames a table, adds text, date, decimal and Boolean columns and renames a populated column
- **THEN** both clients and both transports show the same private schema and existing values

#### Scenario: Share and maintain rows
- **WHEN** the owner lists grants, adds an editor who enters a drill in Hub and edits its price on web
- **THEN** REST and MCP list and retrieve the same row under matching location filters and numeric sort, and deletion removes it from both clients

#### Scenario: Take a copy
- **WHEN** a reader exports via either client or transport
- **THEN** the archive contains the same authorized schema and records for an unchanged table

#### Scenario: Approved MCP resource copy
- **WHEN** a reader calls the read-only `tables_read` tool for a visible table and reads the returned `stube:tables:collection:<uuid>` link with MCP `resources/read`
- **THEN** `tables_read` returns that link and the resource read returns the same `application/zip` archive as REST
- **AND** the resource read requires `tables:read`, an approval naming `tables_read` and a current `view` grant

#### Scenario: Conflict
- **WHEN** a member edits or deletes a stale revision
- **THEN** both transports report 412 urn:stube:problem:precondition-failed and clients retain unsaved input for review

#### Scenario: Bad input
- **WHEN** a member submits an invalid date
- **THEN** both transports report 400 urn:stube:problem:validation without changing the table

#### Scenario: Revoked access
- **WHEN** an owner revokes a member with an open grid and an unused export link
- **THEN** discovery omits the table, both clients clear it on resync and the old link and any retry return the same 404 urn:stube:problem:not-found as a nonexistent table ID
- **AND** MCP `resources/read` on the old `stube:tables:collection:<uuid>` link returns HTTP 200 with JSON-RPC -32602 and `data` equal to the REST 404 urn:stube:problem:not-found problem, with the same type and detail as a missing link

#### Scenario: Hidden table matches a missing ID
- **WHEN** a member with the required token scope but no current read grant (never granted or revoked) tries to read, query, export, download, mutate or replay a request against the table
- **THEN** discovery omits it and REST and MCP each return the identical problem as for a nonexistent ID (404 urn:stube:problem:not-found) without data, cached results or side effects
- **AND** MCP `resources/read` returns HTTP 200 with JSON-RPC -32602 and `data` equal to that REST 404 problem for both hidden and missing links

#### Scenario: Wrong household
- **WHEN** a member supplies an ID belonging to a different household
- **THEN** both transports return 404 urn:stube:problem:not-found

#### Scenario: Missing token scope
- **WHEN** a member with table visibility uses a token without the required operation scope
- **THEN** REST returns 403 urn:stube:problem:forbidden and MCP omits the tool from discovery
- **AND** a direct MCP call to an approved tool without its required scope returns HTTP 403 urn:stube:problem:forbidden with a WWW-Authenticate insufficient_scope challenge naming the missing scope, without dispatch

#### Scenario: Denied access
- **WHEN** the token has the required scope but a reader attempts a write or an editor changes grants or schema
- **THEN** the operation fails with 403 urn:stube:problem:forbidden and releases no protected data or changes

#### Scenario: Retry each mutation
- **WHEN** an authorized caller repeats any successful mutation with the same inputs and Idempotency-Key
- **THEN** the original result is returned without duplicate objects, revision increments or grant changes

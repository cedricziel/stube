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

#### Scenario: A phone with large text
- **WHEN** the owner opens Tables on the web at 320 pixels, also with text at twice its size
- **THEN** the page does not scroll sideways, and an open table shows **New row**, **Columns** and **More actions**, which holds refreshing, renaming, sharing, exporting and the app

#### Scenario: Rows first in a narrow window
- **WHEN** a member opens a table on the web in a window too narrow for the filter on one line
- **THEN** the rows are on the first screen, and the filter and the sort order wait behind **Filter and sort**
- **AND** each that is set is named above the rows, such as "Price: 12.30", with a choice that removes it

#### Scenario: Open a row
- **WHEN** a member presses a row anywhere on the web, or its first value with the keyboard
- **THEN** the row opens, and closing it returns the focus to its first value
- **AND** no column holds only a button, and a row without a first value shows "Open row" and what the row is called

#### Scenario: A filter that finds nothing
- **WHEN** no row matches the filter on the web
- **THEN** the page says that no row matches, and does not call the table empty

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

### Requirement: Keep an open row across signing in again
Hub SHALL keep an open row form and its typed values, in memory only, while the same account signs in again, and SHALL show it when its table next opens. Hub SHALL send nothing by itself, SHALL NOT read over typed values and SHALL keep a retried add from adding twice.

#### Scenario: The sign-in ends while a row is open
- **WHEN** saving a row is refused and the person signs in again and opens Tables
- **THEN** that table is open with the form and the typed values, and nothing was written

#### Scenario: Something else opens first
- **WHEN** another table opens first, or the table's load fails and the person goes back to it
- **THEN** the form appears when its own table opens
- **AND** a form that is open when the sign-in ends again replaces the waiting one

#### Scenario: A row is deleted while its form is open
- **WHEN** saving, reloading or deleting the row answers that it is not found and the table can still be read
- **THEN** the form says so, keeps the typed values and offers no save
- **WHEN** the table is gone or no longer shared
- **THEN** Tables says it is not found and shows nothing of the table or the typed values
- **WHEN** the table cannot be read to tell
- **THEN** the form keeps the typed values and says what failed

#### Scenario: The row or table is gone after signing in
- **WHEN** the row was deleted while the person was signing in
- **THEN** Tables says it is not found, keeps the typed values on screen and offers no save
- **WHEN** the table cannot be opened because it is gone or no longer shared
- **THEN** Tables says it is not found and shows nothing of the table

#### Scenario: Another account signs in
- **WHEN** another account, household or server signs in on the same device
- **THEN** it sees none of the typed values

### Requirement: Drop a held row that is no longer allowed
Hub SHALL drop a held row when its table, the app link it was opened by or the list of tables is refused, when the list no longer has the table, and when the sign-in ends or is signed out. Only a row that is gone from a table still shared SHALL keep its typed values on screen.

#### Scenario: The held form is no longer allowed
- **WHEN** the app link the form was opened by, or the list of tables, is refused, or the list no longer has its table
- **THEN** the form is gone, also after the table opens again
- **WHEN** the table answers before the list that no longer has it
- **THEN** the restored form closes
- **WHEN** the row of a restored form is gone, and the person signs in again
- **THEN** the form still offers no save or delete, whatever is answered later
- **WHEN** the sign-in ends or is signed out before the form was shown again
- **THEN** no later sign-in brings it back

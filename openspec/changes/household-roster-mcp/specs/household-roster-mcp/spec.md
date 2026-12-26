## ADDED Requirements

### Requirement: Review the current household roster over MCP

The read-only `core_list_household_members` tool SHALL mirror `GET /api/v1/household/members` for the caller's household and require the existing scope, approval and membership checks.

#### Scenario: An approved member reads the roster
- **WHEN** a member with core read scope and tool approval requests the roster
- **THEN** REST and MCP return the same members and household roles with email null unless the caller can manage members

#### Scenario: Missing read scope
- **WHEN** the caller lacks core read scope
- **THEN** both entry points deny the request with HTTP 403 and problem type `urn:stube:problem:forbidden`

#### Scenario: Write-only token
- **WHEN** an agent has only core write scope and reaches dispatch under the catalog's read implication
- **THEN** identity returns a tool error with status 403 and type `urn:stube:problem:forbidden` as the REST route requires explicit core read scope

#### Scenario: An agent has no approval
- **WHEN** an agent presents a core read token for a member who has not approved the client
- **THEN** MCP rejects the request with HTTP 401 and the OAuth invalid_token challenge before returning any roster

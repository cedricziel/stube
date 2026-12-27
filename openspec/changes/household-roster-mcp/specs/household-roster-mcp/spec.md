## ADDED Requirements

### Requirement: Review the current household roster over MCP

The read-only `core_list_household_members` tool SHALL mirror `GET /api/v1/household/members` for the caller's household and require the existing scope, approval and membership checks.

#### Scenario: An approved member reads the roster
- **WHEN** a member with core read scope and tool approval requests the roster
- **THEN** REST and MCP return the same members and household roles with email null unless the caller can manage members

#### Scenario: Missing read scope
- **WHEN** the caller lacks effective core read scope
- **THEN** both entry points deny the request with HTTP 403 and problem type `urn:stube:problem:forbidden`

#### Scenario: Write-only token
- **WHEN** a member approves the tool for an agent with core write scope
- **THEN** the existing MCP write-implies-read rule gives the same filtered roster as REST with core read scope

#### Scenario: An agent has no approval
- **WHEN** an agent presents a core read token for a member who has not approved the client
- **THEN** MCP rejects the request with HTTP 401 and the OAuth invalid_token challenge before returning any roster

#### Scenario: Approving roster access
- **WHEN** a caller reviews consent for the roster tool
- **THEN** the visible label explains that member managers also disclose email addresses

#### Scenario: An existing approval predates the roster
- **WHEN** the approved tool snapshot lacks the roster
- **THEN** MCP returns unknown tool (-32602) without membership data

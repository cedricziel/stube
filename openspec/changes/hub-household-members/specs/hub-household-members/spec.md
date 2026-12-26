## ADDED Requirements

### Requirement: Review the selected household in Hub

Hub SHALL offer the current household's member list in Settings, labeling roles as household roles independently of instance administration.

#### Scenario: Check the active household
- **WHEN** a signed-in member opens Household members
- **THEN** Hub shows the selected household, its members and roles without a browser handoff or revealing email addresses

#### Scenario: Refresh denied
- **WHEN** the server refuses a refreshed list with HTTP 403 and problem type `urn:stube:problem:forbidden`
- **THEN** the old roster disappears and the member sees a refusal

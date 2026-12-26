## ADDED Requirements

### Requirement: Shared named task lists in Hub

Hub SHALL offer the household’s named lists, including existing defaults, and let authorized members mix simple and weekly tasks in any list.

#### Scenario: Organize a project

- **WHEN** a member creates Garden, adds seeds and weekly watering, renames the list and switches away and back
- **THEN** the same list contains both tasks and another list shows its own contents
- **AND** the same member sees the same confirmed state via REST, MCP and web Tasks

#### Scenario: Retry and conflict

- **WHEN** a list creation or rename has an uncertain outcome
- **THEN** Retry keeps its original body and Idempotency-Key
- **AND** on 409 urn:stube:problem:conflict with a changed revision Hub shows the current name before another edit

#### Scenario: Revoke access

- **WHEN** a read, write or retry returns 403 urn:stube:problem:forbidden
- **THEN** Hub clears names, rows and drafts, and the same user is denied on REST, MCP and web

#### Scenario: Repeat one task

- **WHEN** an authorized member selects Repeat weekly and adds a task
- **THEN** an uncertain response preserves the weekly draft for retry
- **AND** after confirmation or creating another list the next task needs only a name
- **AND** denied access clears the draft and prevents retry

#### Scenario: Server predates named lists

- **WHEN** initial discovery returns 404 urn:stube:problem:not-found before any list is selected
- **THEN** Hub reads and adds simple and weekly tasks without list_id and hides list management
- **AND** 403 urn:stube:problem:forbidden or a 404 after selection clears the view without switching to default lists

#### Scenario: Finish and undo a one-off task

- **WHEN** a member completes a one-off task
- **THEN** Hub shows all open one-offs, then weekly tasks, then a Completed section with Undo, preserving server order within each group
- **AND** Undo returns the task to its open position and Hub hides the section whenever no completed tasks remain

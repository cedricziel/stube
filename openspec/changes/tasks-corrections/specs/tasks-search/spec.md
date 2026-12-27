## ADDED Requirements

### Requirement: Find tasks from household search

Household search SHALL find task list names, item names and chore names for people who can open them, and open the list that holds the result on web and in Stube Hub.

#### Scenario: Find and open

- **WHEN** an editor searches for a task's words
- **THEN** REST, MCP, web and Hub show it, and opening it on web or Hub shows its list

#### Scenario: Denied

- **WHEN** a guest, another household or a former member searches for the same words
- **THEN** they get no hit

#### Scenario: Gone and back

- **WHEN** a task or list is deleted
- **THEN** search stops returning it
- **AND** undo makes it findable again

#### Scenario: Existing tasks

- **WHEN** a server with existing tasks is upgraded
- **THEN** they become findable without anyone editing them

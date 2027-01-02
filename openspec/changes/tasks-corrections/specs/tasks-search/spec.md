## ADDED Requirements

### Requirement: Find tasks from household search

Household search SHALL find task list names, item names and chore names for people who can open them, and open the list that holds the result on web and in Stube Hub.

#### Scenario: Find and open

- **WHEN** an editor searches for a task's words
- **THEN** REST, MCP, web and Hub show it, and opening it on web or Hub shows its list at that task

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

### Requirement: A task has an address

A task SHALL have an address inside its list, `/lists/<list>?task=<id>`, that holds nothing about it except IDs. Search results and Today on Home SHALL open it on web and Hub. Addresses of lists SHALL work as before.

#### Scenario: An installed Hub

- **WHEN** a Hub from before this change finds a task
- **THEN** the deep link from the server still names only the list, and the client that knows the address adds the task

### Requirement: The address of a task shows its row

Opening it SHALL show the list, bring the task into view without an animation, mark it and give it the focus, so that a screen reader names it. The mark SHALL go with the next thing the person does, without moving a row.

#### Scenario: A task in a long list

- **WHEN** a member opens the address of a task that is further down than the window shows
- **THEN** its row is in view, marked and focused, and the next key or touch ends the mark

#### Scenario: Nothing to show

- **WHEN** the task is done, deleted, moved or not visible to the person
- **THEN** the list opens as usual, without an error and without a mark

#### Scenario: Something is being written

- **WHEN** the address opens while a task of that list is being changed
- **THEN** the focus stays there and nothing is marked

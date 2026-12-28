## ADDED Requirements

### Requirement: Correct a task

Tasks SHALL let household editors rename an item and change a chore's name, next due date and assignee over REST, MCP, web and Stube Hub, using the revision they last saw.

#### Scenario: Fix a mistake

- **WHEN** an editor renames an item, and moves a chore completed by mistake back to its previous date
- **THEN** another editor sees the same confirmed values through REST, MCP, web and Hub

#### Scenario: Invalid or stale edit

- **WHEN** an edit has a blank or oversized name, an invalid date or an assignee who can't edit the household
- **THEN** REST and MCP answer `400 urn:stube:problem:validation`
- **AND** a stale revision answers `409 urn:stube:problem:conflict` and a missing or deleted task `404 urn:stube:problem:not-found`

#### Scenario: Someone else changed it first

- **WHEN** an editor on web or Hub saves a task or list name that someone else changed meanwhile
- **THEN** the form stays open with what they typed and shows the current value
- **AND** they can save again over it or cancel

#### Scenario: Denied and retried edits

- **WHEN** a guest or a former member edits or replays an edit
- **THEN** REST and MCP answer `403 urn:stube:problem:forbidden`
- **AND** an authorized retry with the same `Idempotency-Key` returns the first result without editing twice

### Requirement: Delete and undo

Tasks SHALL let household editors delete an item or chore and clear a list's completed items, and SHALL let them undo either for 30 days, restoring the tasks in place.

#### Scenario: Undo a delete

- **WHEN** an editor deletes a task and undoes it
- **THEN** it returns with the same ID, values and position through REST, MCP, web and Hub

#### Scenario: Clear completed

- **WHEN** an editor clears a list's completed items and undoes it
- **THEN** exactly the cleared items return as completed, open items and other lists are untouched
- **AND** web and Hub report the number the server cleared, and offer no undo when nothing was left

#### Scenario: Access changes

- **WHEN** someone who lost household edit access deletes, undoes or replays either
- **THEN** REST and MCP answer `403 urn:stube:problem:forbidden` and nothing changes
- **AND** another household's deletion ID answers `404 urn:stube:problem:not-found`

#### Scenario: Retries, conflicts and expiry

- **WHEN** a delete or undo is retried with its `Idempotency-Key` after a lost reply
- **THEN** it returns the first result
- **AND** a delete with a stale revision answers `409 urn:stube:problem:conflict`
- **AND** an undo after 30 days answers `404 urn:stube:problem:not-found`, and the daily job removes the rows

### Requirement: Delete an empty list

Tasks SHALL delete a named list only when it holds no open or completed tasks, and SHALL say why otherwise.

#### Scenario: Delete a finished list

- **WHEN** an editor deletes a named list whose tasks were all deleted
- **THEN** it disappears from every client
- **AND** undoing one of those tasks within 30 days brings the list and the task back

#### Scenario: Refused

- **WHEN** the list still holds a task, is an original list or has changed since it was read
- **THEN** REST and MCP answer `409` with `tasks:list-not-empty`, `tasks:default-list` or `conflict`
- **AND** a guest is answered `403 urn:stube:problem:forbidden`

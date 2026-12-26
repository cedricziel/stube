## ADDED Requirements

### Requirement: Choose a household list

The Tasks web client SHALL show list navigation alongside tasks in a new desktop window when space allows and use a compact picker on narrow screens. It SHALL let a household member create, rename and select shared lists and add simple and weekly tasks to the same list. Shopping and Chores links SHALL continue to open the corresponding list.

#### Scenario: Organize a trip

- **WHEN** a member creates Trip, adds Pack and a weekly assigned Water plants task and renames the list to Summer
- **THEN** both tasks appear together in Summer and are absent from unrelated lists, matching the same authorized list in Hub, REST and MCP

#### Scenario: Uncertain write

- **WHEN** a member retries a write after losing the reply
- **THEN** the client reuses its Idempotency-Key and original list and shows the confirmed result once

#### Scenario: Access revoked

- **WHEN** access is denied with HTTP 403 `urn:stube:problem:forbidden` or the matching tool denial
- **THEN** the client clears list names, tasks, member names and pending changes and late responses cannot restore them

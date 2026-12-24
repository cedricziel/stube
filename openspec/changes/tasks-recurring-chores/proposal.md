# Proposal

## Why

After someone takes the bins out, both people need to know whose turn comes next and when. For [#1611](https://github.com/cedricziel/stube/issues/1611), assign a weekly chore, complete it once and show the next date and the same assignee on both phones.

## What Changes

- Extend the [Tasks module](../tasks-shopping/proposal.md) with weekly chores. Pick yourself or another eligible household member.
- Add GET and POST `/api/tasks/v1/chores` plus POST `/api/tasks/v1/chores/{id}/complete`. Pair them with `tasks_list_chores`, `tasks_add_chore` and `tasks_complete_chore`.

### Non-goals

No Calendar integration, CalDAV, reminders, rotating assignments, arbitrary recurrence rules or automatic completion of overdue chores.

## Capabilities

### New Capabilities

- `tasks-recurring-chores` covers assignment and one weekly advance per completed occurrence.

### Modified Capabilities

None.

## Impact

Use the Tasks service boundary, mobile web surface and export. Use RFC 3339 full dates and RFC 9457 problems. Regenerate clients. No SDK changes.

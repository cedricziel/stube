# Proposal

## Why

Household members can add and complete tasks but can't correct or remove anything. A misspelled item stays misspelled, a mistaken **Complete** moves a weekly chore a week ahead for good, finished shopping piles up and an old list never goes away. Household search doesn't find tasks. [#1830](https://github.com/cedricziel/stube/issues/1830) tracks the gap.

A member can rename an item, fix a chore's name, date and person, delete an item or chore and undo it, clear a list's completed items and undo that, delete a list that holds no tasks, and find tasks from household search. The proof is each of these on web and in Stube Hub, with the same result over REST and MCP.

## What Changes

A module change to Tasks. No core or SDK change.

| Outcome | REST under `/api/tasks/v1` | MCP tool |
| --- | --- | --- |
| Rename an item | `PUT /shopping/{id}` | `tasks_rename_item` |
| Edit a chore | `PUT /chores/{id}` | `tasks_edit_chore` |
| Delete an item | `DELETE /shopping/{id}?revision=` | `tasks_delete_item` |
| Delete a chore | `DELETE /chores/{id}?revision=` | `tasks_delete_chore` |
| Clear completed | `POST /shopping/clear-completed` | `tasks_clear_completed` |
| Undo a delete or a clear | `POST /deletions/{id}/restore` | `tasks_undo_delete` |
| Delete a list | `DELETE /lists/{id}?revision=` | `tasks_delete_list` |

Household search gains `tasks/list`, `tasks/item` and `tasks/chore` through the existing search source and the existing `GET /api/v1/search` and `core_search`.

Entry points: **Tasks** on web and in Stube Hub, the web launcher and Hub's **Search household**.

## Capabilities

### New Capabilities

- `tasks-corrections` covers editing, deleting, undo, clearing and list deletion.
- `tasks-search` covers finding tasks from household search.

## Impact

Adds `revision` to chores and soft-deletion columns to the three Tasks tables. Tasks declares the `jobs` and `search` capabilities. Problems follow RFC 9457. No standard covers undoing a delete, so the server returns a deletion ID that one restore operation accepts.

### Non-goals

Other repeat intervals, reminders, notifications, a screen that lists recently deleted tasks, deleting the two original lists and offline edits. Moving tasks between lists comes with [`several-lists`](../several-lists/proposal.md).

## Why

Households need to separate work by purpose. Today Hub only offers a single combined view. Members should be able to create a Garden list, add seeds and weekly watering, and rename it without losing either task.

## What Changes

- Select, create and rename shared lists in Hub Tasks. Keep existing lists visible.
- Let any list contain simple and weekly work. Exclude deletion, moving tasks and offline edits.

## Impact

Native Flutter Tasks only. Reuse the household session, RFC 9457, and the coordinated Tasks API under /api/tasks/v1. GET and POST /lists, PUT /lists/{id}, and list_id on shopping and chores reads and creation belong to the server change. This change adds no REST or MCP operations. Web Tasks, MCP and live cross-client evidence remain tracked by [#1830](https://github.com/cedricziel/stube/issues/1830).

The matching MCP tools are `tasks_list_lists`, `tasks_create_list` and `tasks_rename_list`. The server also scopes `tasks_list_shopping`, `tasks_add_item`, `tasks_list_chores` and `tasks_add_chore` by `list_id`. Track the shared list acceptance run in [#1908](https://github.com/cedricziel/stube/issues/1908).

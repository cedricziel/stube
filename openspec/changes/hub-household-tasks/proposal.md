## Why

Household members using Hub leave the app to shop together or record weekly work. They need to confirm purchases and the next assigned date from their signed-in household.

## What Changes

- Host Tasks natively in Hub and request the existing Tasks scopes on sign-in where advertised.
- Keep confirmed shopping and chore rows together, with safe retries. Exclude offline edits, reminders and new recurrence rules.

## Capabilities

### New Capabilities

- `hub-household-tasks` covers the native Tasks destination.

## Impact

Flutter only. Reuse OAuth PKCE, RFC 9457 errors and the Tasks module. No REST or MCP changes.

## Existing entry points

Web **Tasks** offers Shopping and Chores. Hub **Tasks** combines them. Under `/api/tasks/v1`, GET and POST on `/shopping` and `/chores`, PUT on `/shopping/{id}/checked` and POST on `/chores/{id}/complete` correspond to `tasks_list_shopping`, `tasks_add_item`, `tasks_list_chores`, `tasks_add_chore`, `tasks_set_checked` and `tasks_complete_chore`. Track two-phone and live cross-client evidence in [#1830](https://github.com/cedricziel/stube/issues/1830).

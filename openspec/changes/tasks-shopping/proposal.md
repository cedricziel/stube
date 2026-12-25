# Proposal

## Why

Two people shopping separately can buy the same item. In [#1611](https://github.com/cedricziel/stube/issues/1611), one person adds milk on their phone, another marks it bought on a second phone and both see it checked.

## What Changes

- Give each household one Shopping list in the Tasks module. Label its audience before entry. All non-guest household members can add, check and uncheck items.
- Show confirmed state on save, refresh on return and offer manual refresh in the mobile web view.
- Add GET and POST `/api/tasks/v1/shopping` and PUT `/api/tasks/v1/shopping/{id}/checked`, paired with `tasks_list_shopping`, `tasks_add_item` and `tasks_set_checked`.

### Non-goals

No private lists, invitations, offline queue, live push, Calendar, CalDAV or third-party compatibility layer. Recurring chores follow separately.

## Capabilities

### New Capabilities

- `tasks-shopping` covers the shared list and confirmation on two phones.

### Modified Capabilities

None.

## Impact

A new feature-gated `stube-tasks` module owns the data and web bundle. Use existing SDK services, RFC 9110 HTTP methods, RFC 9457 problems and RFC 8259 JSON for readable export. Regenerate OpenAPI and clients. No core contract changes.

# Proposal

## Why

Household editors planning a trip cannot put one-off errands and weekly assignments together. They should be able to create a Trip list, add both, rename it and find both entries there from another account.

## What Changes

Tasks adds GET and POST /lists and PUT /lists/{id} with list_lists, create_list and rename_list. GET and POST /shopping and /chores and their MCP counterparts accept list_id. Omission preserves old behavior.

## Capabilities

### New Capabilities

- `task-lists` groups shared tasks by household-defined name.

## Impact

OpenAPI 3.1, generated clients, tenant storage and RFC 8259 household exports change. Web Tasks and Hub entry points are tracked separately in #1830 and #1908. No moving, deleting, private lists or new recurrence rules.

# Workflows for pantry shopping

## Why

A household member who updates pantry stock in Tables still has to remember to put rice on the shopping list. Let them configure one rule, see one unchecked item appear when stock falls below minimum and see why a failed run stopped.

## What Changes

- Launch Workflows alongside Tables on web and in Hub. Guide the member through a pantry row, stock and minimum columns, and the Tasks shopping list and label. Show who can see that label.
- Detect committed crossings even if stock recovers before delivery. Recheck access and deduplicate each action through retries. Show runs, safe failure details and retry controls.
- Track all four paths in [#2849](https://github.com/cedricziel/stube/issues/2849) under [Build and share household apps](../../../docs/roadmap.md#build-and-share-household-apps). Existing trial and P0/P1 priorities stand.

## Capabilities

### New Capabilities

- `household-workflows` covers owner-managed rules, authorized shopping actions and run inspection.

### Modified Capabilities

None.

## Impact

Workflows is a first-party module. Tables opts into a bounded Records comparison. Tasks contributes its existing add-item operation. Core mediates these modules through public SDK contributions, CloudEvents 1.0 and Jobs. No direct module calls.

Under `/api/workflows/v1` expose these OpenAPI 3.1 operations and MCP counterparts through one service with RFC 9457 problems.

| Route | Methods | MCP tools |
| --- | --- | --- |
| `/rules` | GET, POST | `workflows_list`, `workflows_create` |
| `/rules/{id}` | GET, PATCH | `workflows_get`, `workflows_update` |
| `/rules/{id}/runs` | GET | `workflows_runs` |
| `/runs/{id}` | GET | `workflows_get_run` |
| `/runs/{id}/retry` | POST | `workflows_retry` |

Reuse Tables and Tasks pickers' existing data operations. Schedule triggers in a separate change after the household demonstration. Exclude expressions, arbitrary actions, marketplace, Wasm execution and compatibility adapters.

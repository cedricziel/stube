# Publish Home Inventory to the household launcher

## Why

A member looking for a drill should be able to open Home Inventory directly without knowing which table holds it. Reuse an existing [Tables](../household-tables/proposal.md) collection and its default grid.

## What Changes

- From Tables on web or Hub, the table owner chooses **Publish as app**, a name and a built-in icon. Give the app a stable ID independent of its display name. Allow one publication per table initially.
- Show a launcher entry on web and Hub only while Tables is enabled and the caller can read the table. Open the same authorized grid. Edit in Hub and see the original change on web. A reader remains read-only.
- Publishing grants no access. Recheck on launch and every operation. Revocation invalidates visibility and stale links. Unpublishing removes the entry and invalidates its link while preserving records, shares and the original table. Republish with a fresh ID.
- Prove a member without access cannot discover or open the app, including by guessed ID in another household. A non-owner cannot publish or remove it. Verify safe retries and identical REST and MCP outcomes.

## Capabilities

### New Capabilities

- `household-apps` — household-scoped launcher entries backed by existing views.

### Modified Capabilities

None proposed. Check launcher discovery contracts when specifying the client changes.

## Impact

Tables owns publication metadata. Propose a public SDK contribution for authorized dynamic entries in the web and Hub launchers. Use global IDs for deep links. Under `/api/tables/v1/apps` pair GET and POST with `tables_list_apps` and `tables_publish_app`, and GET and DELETE on `/{id}` with `tables_get_app` and `tables_unpublish_app`. Use OpenAPI 3.1, MCP and RFC 9457.

This adds no installed executable, new sign-in scope per app or instance administration step. Defer custom navigation, saved layouts, downloadable templates and Wasm packages to [later changes](../../../docs/apps.md).

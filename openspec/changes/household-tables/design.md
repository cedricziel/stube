# One inventory on web and Hub

## Context

An inventory has household-specific columns. The server knows their types at runtime. Generated clients need a stable envelope for field definitions and values.

## Goals / Non-Goals

Support a private table, explicit member grants, a simple grid and a readable export. Keep the default grid available for later publishing. Defer persisted layouts, executable formulas and offline writes.

## Decisions

- Register Tables as an optional native module with the public Records capability. It owns user-managed collections in its namespace. Use Records for every read, grant and write. No Tables SQL schema, tables, migrations, direct database access or new SDK surface. Records emits its three record events. Tables consumes no events and emits no duplicates.
- Use the proposal's route/tool pairs with one service and authorization decision. Require module enablement and the appropriate read or write scope plus collection rights. Discover only visible tables. Use local UUIDs in paths, global IDs in links. Return schema and row revisions, use If-Match or an equivalent MCP revision for edits, deletes and grant changes. Pass a retry key through either adapter. Recheck access even on replay.
- Add OpenAPI value variants and generate Dart bindings. Use the same filter, sort and continuation inputs in both transports. A stale write preserves the draft and offers reload. Revocation clears cached rows, cursors and open detail views on resync. Keep one selected household throughout.
- Both clients offer Tables, New table, column editing, row detail, filter, sort, Share and Export. Use a labeled row editor on compact devices. Keep grant controls owner-only. Render user strings as text. Use existing design tokens and accessible controls, test compact and wide layouts, keyboard operation and screen reader labels.
- Deliver schema.json and rows.jsonl in a ZIP with fixed entry names. Stream over authenticated REST. MCP returns a scoped resource link to the same export with authorization checked on access. Web and Hub save the archive through their local save controls. No public download URLs.

## Risks / Trade-offs

A row can have many columns. Keep details reachable without requiring a wide grid. Exported copies remain outside revocation, so explain this before saving.

## Migration Plan

Enable after Records is available. Disable the module to roll back, hide discovery and block requests while retaining the namespace and grants. No backfill.

## Open Questions

Collect evidence in the owning issue for web, compact iPhone and wide iPad, distinguishing simulated and physical checks. Revisit saved filters only after the default view is usable.

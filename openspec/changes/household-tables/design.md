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
- Deliver schema.json and rows.jsonl in a ZIP with fixed entry names. Stream over authenticated REST from one Records snapshot. MCP exposes the same export through the read-only `tables_read` tool, paired with `GET /tables/{id}/export`: it returns a resource link object whose `uri` is `stube:tables:collection:<uuid>`. Tables registers the non-listable `collection` resource with MIME type `application/zip`; standard MCP `resources/read` on that global ID returns the same archive as a blob, only when the module is enabled for the household, the token and approval both carry `tables:read`, the approval names `tables_read`, and `Authz` allows `view` on the collection. Each read rechecks current access from a fresh snapshot; hidden, revoked and missing links all answer HTTP 200 with JSON-RPC `-32602` whose `data` is the 404 `urn:stube:problem:not-found` problem, with the same type and detail as the REST error and identical for denied and missing links. The MCP blob is capped at 4 MiB like other resources because the host holds and base64-encodes it in memory; a larger table answers HTTP 200 with JSON-RPC `-32602` whose `data` is the 413 `urn:stube:problem:payload-too-large` problem naming the streaming REST export route. No tokens or public download URLs. Web and Hub save the archive through their local save controls.

## Risks / Trade-offs

A row can have many columns. Keep details reachable without requiring a wide grid. Exported copies remain outside revocation, so explain this before saving.

## Migration Plan

Enable after Records is available. Disable the module to roll back, hide discovery and block requests while retaining the namespace and grants. No backfill.

## Open Questions

Collect evidence in the owning issue for web, compact iPhone and wide iPad, distinguishing simulated and physical checks. Revisit saved filters only after the default view is usable.

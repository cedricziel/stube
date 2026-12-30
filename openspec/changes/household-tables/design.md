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
- Deliver schema.json and rows.jsonl in a ZIP with fixed entry names. Stream over authenticated REST from one Records snapshot. MCP exposes the same export through the read-only `tables_read` tool, paired with `GET /tables/{id}/export`. It returns a resource link object whose `uri` is `stube:tables:collection:<uuid>`. Tables registers the non-listable `collection` resource with MIME type `application/zip`. Standard MCP `resources/read` on that global ID returns the same archive as a blob, only when the module is enabled for the household, the token and approval both carry `tables:read`, the approval names `tables_read`, and `Authz` allows `view` on the collection. Each read rechecks current access from a fresh snapshot. Hidden, revoked and missing links all answer HTTP 200 with JSON-RPC `-32602` whose `data` is the 404 `urn:stube:problem:not-found` problem, with the same type and detail as the REST error and identical for denied and missing links. The MCP blob is capped at 4 MiB like other resources because the host holds and base64-encodes it in memory. A larger table answers HTTP 200 with JSON-RPC `-32602` whose `data` is the 413 `urn:stube:problem:payload-too-large` problem naming the streaming REST export route. No tokens or public download URLs. Web and Hub save the archive through their local save controls.

## Risks / Trade-offs

A row can have many columns. Keep details reachable without requiring a wide grid. Exported copies remain outside revocation, so explain this before saving.

## Migration Plan

Enable after Records is available. Disable the module to roll back, hide discovery and block requests while retaining the namespace and grants. No backfill.

## Open Questions

Collect accessibility and visual review evidence in the owning issue for web and Hub, including compact and wide views. Revisit saved filters only after the default view is usable.

## Evidence

On 2026-12-30 the combined live proof passed against a disposable server and PostgreSQL container with two signed-in synthetic household members, `alex` as owner and `robin` as editor then reader, using this command from the repository root after `make web && cargo build -p stube`.

```sh
STUBE_LIVE_HOST=localhost STUBE_LIVE_MEMBERS=2 STUBE_LIVE_TABLES=1 \
  python3 scripts/live-server.py target/debug/stube -- \
  pnpm exec vitest run --project module-host-page-e2e \
  clients/packages/stube_module/web/e2e/tables-live.test.ts
```

`scripts/live-server.py` enrols `alex`, enables Tables through the household admin route after enrolment, and signs `alex` back in so the browser session carries the Tables scopes. It invites `robin` and writes the origin, sessions, cookies, Hub tokens and MCP tokens to a file named by `STUBE_LIVE`. Both members' web sessions, Hub tokens and MCP tokens carry `tables:read` and `tables:write`. The Vitest test drives the real web shell in Playwright Chromium at 1100 × 900 as `alex` and spawns `flutter test test/tables_live_test.dart` in `clients/apps/general` with `STUBE_TABLES_HUB_SIGNALS`. The Dart test mounts the native `TablesModule` in a 390 × 844 Flutter widget test with a `HubNativeContext` built from `robin`'s Hub token. It is not the full Hub app, a device or a simulator.

The round trip covered owner creation of Inventory and rename to Household inventory on web, adding text, decimal, date and boolean columns, sharing with Robin as Editor, Robin adding Drill with Price 12.30, Bought 2027-01-05, Insured true and Location Garage in the mounted native module, owner web rename of Price to Cost with the populated value kept, editing Cost to 15.50 and clearing Bought, adding Saw with Cost 100.00 and Location Loft, filtering Location=Garage and sorting Cost descending, and deleting Drill. REST and MCP matched on `tables_list`, `tables_get`, `tables_list_members`, `tables_list_rows`, `tables_get_row`, and the filter and sort queries, with cleared cells absent. Editor table-rename, member-list and share attempts returned 403 `urn:stube:problem:forbidden` on both transports without changing the table. After downgrade to Reader, REST row creation and MCP `tables_add_row` returned 403 `urn:stube:problem:forbidden`, and the open Hub row editor showed Forbidden without changing the row. A fresh Hub mount as Reader showed no **New row** control. After revocation, REST `GET /api/tables/v1/tables` and MCP `tables_list` omitted the table. The test compared revoked and missing IDs for these REST operations under `/api/tables/v1`, `GET /tables/{id}`, `GET /tables/{id}/rows`, `GET /tables/{id}/members`, `GET /tables/{id}/export`, `PATCH /tables/{id}`, `POST /tables/{id}/rows`, `PUT /tables/{id}/members/{account}` and `DELETE /tables/{id}/members/{account}`, and for MCP `tables_get`, `tables_list_rows`, `tables_list_members`, `tables_read`, `tables_rename`, `tables_add_row`, `tables_share` and `tables_revoke`. Each returned the same 404 `urn:stube:problem:not-found` problem for the revoked and missing IDs, and the owner's row stayed unchanged. On MCP `resources/read`, the test constructed the URIs `stube:tables:collection:<table-id>` and `stube:tables:collection:<missing-id>`. The table URI returned HTTP 200 with JSON-RPC `-32602` and the same `data` as the missing URI and the REST 404 problem. Hub showed **Not found** and cleared the grid on Refresh.

The live run did not prove retries, conflict recovery, scope denial or a successful ZIP download. `server/crates/stube/tests/tables.rs` holds the server cases: mutation retries, stale 412 conflicts, denial and hidden-ID parity, missing-scope tool hiding and route 403, disabled-module denial, archive parity, revoked resource links and the oversized MCP resource fallback (`cargo test -p stube --test tables`). Web `web_create_retry_keeps_key_and_frozen_input`, `web_share_retry_keeps_key_and_revision`, `web_stale_edit_keeps_draft`, `web_stale_delete_keeps_draft_and_requires_reload`, `web_stale_schema_keeps_input_and_reloads`, `web_share_conflict_refreshes_detail_and_grants` and `web_export_reader_saves_whole_archive` under `pnpm exec vitest run --project tables` cover retries, conflicts and the web ZIP save. Refresh failures and read-only Reload are covered by `web_share_refresh_failure_hides_stale_grants_after_grant` and `web_share_refresh_failure_hides_stale_grants_after_conflict`. Hub `hub_conflict_keeps_input`, `hub_share_export_and_clear_revoked_grid` and `hub_share_refresh_failure_recovers_without_regrant` under `flutter test test/tables_hub_test.dart` cover conflicts, export saving through an injected save dialog, revoked-grid clearing and refresh failure without a new grant.

Focused checks passed separately from the live proof: 26 Hub tests under `flutter test test/tables_hub_test.dart`, with the opt-in `tables_live_test.dart` skipped outside the live harness; 41 Tables web tests under `pnpm exec vitest run --project tables`; 1 module host Tables test under `pnpm exec vitest run --project module-host-page-e2e tables`; 138 spec validations and 13 requires tests under `make spec-check`; `make check-dart-visuals`; and the website build with its 3 tests. The two-member live proof passed separately as described above. That live run rendered only the Playwright desktop web shell at 1100 × 900 and the mounted native module widget test at 390 × 844; it did not render the complete Hub app, a wide Hub layout, the OS save sheet or a large streaming export. The focused checks do not establish OS save-sheet behavior or full accessibility; accessibility and visual review evidence remains in the owning issue. Server tests, `verify`, full `make check` and required CI results remain PR evidence and are not claimed here.

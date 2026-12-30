# Keep a shared home inventory

## Why

One member knows where the drill is and another has its purchase details. Today they need a separate spreadsheet. Let them choose their own columns and maintain one list in Stube.

## What Changes

Create a private Inventory table on the web with name, price, purchase date and location. Share it with an editor who adds a drill in Hub. Filter by location on the web, verify the same row through REST and MCP and take a readable copy away. Repeat after revoking access.

## Capabilities

### New Capabilities

- `household-tables` — define, edit, share, query and export household tables.

### Modified Capabilities

None.

## Impact

A new opt-in Tables module consumes [Records](../structured-records/proposal.md). Web and Hub both enter through Tables. Use OpenAPI 3.1, MCP, RFC 9457 and conditional HTTP writes. Under `/api/tables/v1` each operation maps in order to a tool with the `tables_` prefix.

| Path | Methods | Tool suffixes |
| --- | --- | --- |
| `/tables` | GET, POST | list, create |
| `/tables/{id}` | GET, PATCH | get, rename |
| `/tables/{id}/fields` | POST | add_field |
| `/tables/{id}/fields/{field}` | PATCH | rename_field |
| `/tables/{id}/rows` | GET, POST | list_rows, add_row |
| `/tables/{id}/rows/{row}` | GET, PATCH, DELETE | get_row, edit_row, delete_row |
| `/tables/{id}/members` | GET | list_members |
| `/tables/{id}/members/{account}` | PUT, DELETE | share, revoke |
| `/tables/{id}/export` | GET | read |

Defer formulas, relations, saved views, table deletion, launcher publishing and execution of user code. No access to other modules' collections.

`tables_read` is read-only and paired with `GET /tables/{id}/export`. It returns the table's `stube:tables:collection:<uuid>` resource link; MCP `resources/read` on that link returns the same `application/zip` archive as REST under the host's approved read-tool and `Authz` view checks.

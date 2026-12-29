# Records service

## Context

The SDK Collections helper assumes one shared collection and one private collection per member, with module-owned SQL. A family needs arbitrarily named inventories. A future Wasm guest must be able to define its own schema without running migrations. Keep the existing helper intact.

## Goals / Non-Goals

Support typed documents with consistent access checks from the first write through export. Keep specialized storage in existing modules. No user-supplied SQL, computed expressions, cross-module reads or public generic data endpoint.

## Decisions

1. Add an optional Records capability and a fallible `ModuleCtx` accessor. Bind module identity at registration and derive actor, household and transaction from host context. Mirror Rust operations in versioned WIT using an opaque collection resource, typed field/value variants, lists, optional revisions and result errors. Guests cannot supply a connection or impersonate an actor. Bump the additive module contract minor to 1.36 (web contract unchanged), update bindings, fakes and compatibility tests. A module lacking the capability receives no handle.
2. Use the core migration runner’s schema and tenant policies. Store `core.record_collections` (module, management mode, title, revision), `core.record_fields` (collection, name, kind, ordinal) and `core.record_rows` (collection, revision, JSONB values) under forced RLS. Include household_id in every key and foreign key. Use UUIDv7 identities and field IDs as JSON keys. Avoid per-collection DDL. Keep decimals as canonical decimal strings with numeric comparisons, dates as ISO calendar dates, text and Boolean as native values. Missing optional fields are blank. Reject unknown keys, invalid types, duplicate column names and type changes. Additive fields leave existing rows untouched.
3. Use core authorization tuples on collection global IDs. The immutable owner_id preserves ownership for private collections created before grant tuples existed. All access requires current household membership. The creator owns a user-managed collection, can rename it, change schema and grant reader or editor to current members. Only the owner can inspect grants. Editor includes read and row writes. Module-managed schema changes require the owning module's authorized provisioning context. Enforce caller rights on data in either mode. A module's namespace alone confers no household rights. No public raw write path around module logic.
4. Lock the collection during schema mutation and validate writes against the current schema in the same transaction. Compare revisions atomically. Use gateway idempotency shared with MCP and reauthorize before replay. Commit the row, Changes entry and CloudEvents outbox together. Emit `dev.stube.records.record.created`, `.updated` and `.deleted` (same prefix) with global row subject, collection ID, revision and changed field IDs. Keep events server-only, omit values, consume none. Change feeds check collection grants, including for deleted rows. Grant changes advance the ACL epoch. Resync on stale visibility.
5. Compile allowlisted field IDs and operators to parameterized queries. Start with one equality filter, one ascending or descending sort, blank last and ID tie-breaker. Default 50, maximum 100 rows. Bind opaque continuation to actor, household, module, collection, query, schema and visibility. Recheck permissions before each page. Live pages can reflect concurrent changes.
6. Export a consistent read snapshot as UTF-8 schema.json and rows.jsonl with format version, stable IDs, names, types and revisions. Stream through the caller's authorized response without durable server scratch files. A client can save both files. Preserve empty collections and decimal precision.

## Risks / Trade-offs

JSONB scans can be costly. Use bounded pages, document size limits and statement timeouts. Add indexes only for measured queries. Arbitrary triggers inside a write would extend locks and permit recursion. Reserve automation for post-commit event consumers. Future transition triggers need revision-aware evaluation before values disappear.

## Migration Plan

Apply schema-only migrations and grants before enabling the capability. On rollback disable consumers and retain the schema. Drop rows, fields and collections in that order only on an empty installation or after verified export and explicit destructive approval.

## Bounds

Allow 256 fields with trimmed names and titles of up to 256 UTF-8 bytes. Even fully JSON-escaped labels leave room for IDs and types under the 1 MiB gateway replay budget. Limit individual text values to 64 KiB, signed decimal strings to 256 bytes without exponents, and the serialized cell map to 256 KiB. Preserve decimal scale and require valid YYYY-MM-DD dates.

## Open Questions

Defer destructive schema evolution until a recoverable conversion is specified.

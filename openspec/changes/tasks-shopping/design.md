# Design

## Context

The web shell already hosts module bundles. Two signed-in members can open the same household from separate phone browsers without a native release.

## Goals / Non-Goals

Support one shopping trip, including correcting a mistaken check. No shopping history service, cross-module dependencies or background sync.

## Decisions

- Register Tasks under a Cargo feature. Use SDK db, authz and MCP, a ClientSurface, empty settings schema, resolver, exporter and purge. No CloudEvents emitted or consumed. No SDK changes.
- Create `m_tasks.shopping_items` with household_id, UUIDv7 id, trimmed label (1–200 characters), checked and integer revision. Primary key (household_id, id), forced RLS via core.enable_tenant_isolation. A schema-only migration creates the table. Roll back by restoring the pre-upgrade backup and running the previous binary.
- In the shared service, require a signed-in account and household edit permission for every interactive operation, including list. Define view and edit on tasks/item through household:edit. Use principal-scoped transactions and respect module enablement and scopes. Core membership changes move the ACL epoch. A phone discards old rows on denial, session or household change and fetches anew.
- Send local UUIDs in paths and global IDs to the resolver. Read in UUID order. POST creates an unchecked row. PUT sets an explicit boolean with an expected revision, atomically advancing it on change. A stale write returns conflict and prompts a fresh read. Use gateway idempotency before revision comparison, subject to current access. An old replay response must never replace a newer snapshot.
- Under the export host’s job scope, write only for an owner-authorized household target. Skip every account target. Export UTF-8 shopping.json with IDs, labels, state and revisions. No detached files on ordinary writes. Treat labels as untrusted text on both surfaces.

## Risks / Trade-offs

A stationary phone can be stale. Show a refresh action and refresh on foreground and after writes. Ignore obsolete responses and flag failed refreshes. Do not mark anything bought before confirmation. This first list retains checked items until purge.

## Implementation sequence

The shared read and add service lands before its two transport adapters so pagination, access checks and writes can be tested independently. Both adapters use that service and commit the response with the write. SDK 1.17 supplies transactional MCP replay through nextcloud-files-import task 2.1b. This covers the retry requirement without waiting for unrelated work in mcp-host group 10. Authorize before returning a stored result on either surface. Use SDK pages with a sealed cursor bound to the caller, household and shopping operation.

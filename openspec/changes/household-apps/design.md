# Launch the original grid

## Context

The public client surface describes static apps such as Notes. Its manifest can outlive a session. Publishing a table there by name would disclose private inventories. Tables already supplies an authorized grid and the current member's role.

## Goals / Non-Goals

Open the same records from either launcher with the caller's current rights. Support one default grid per publication. Keep the existing module, scopes, bundle and sign-in. Exclude custom layouts, scripts, templates, installation and offline publication caches.

## Decisions

1. Extend the non-exhaustive SDK ClientSurface with an optional declaration for dynamic apps. Use a flag and the module's own versioned GET /apps endpoint so a contribution cannot direct authenticated requests elsewhere. Omit the flag by default and on static child apps. This cross-cutting launcher contract is additive. Bump the module contract minor, mirror the declaration in the manifest schema and generated clients and preserve old modules. No Module or ModuleCtx method, host service, bundle metadata or web context change. A WIT representation needs only a boolean.
2. Tables owns m_tables.apps with household_id, UUIDv7 app ID, collection ID, name and icon. Use forced RLS, a household-scoped primary key and unique (household_id, collection_id). Keep the ID independent of the name. A trimmed nonempty name of at most 80 characters and a shared built-in icon are required. Store no rows, permissions or URLs in the entry. No cross-schema query or foreign key into Records.
3. Pair the four routes and tools in the proposal through one service. Require Tables enablement and the relevant scope. Use the module-bound Records list and open operations with the active principal to filter discovery and check read access before checking ownership, reporting conflicts or revealing details. Records owns its transactions. Only the immutable creator can publish or remove an entry. Recheck current membership in the Tables write transaction. Never expose a hidden collection through counts, guessed IDs or retries. Use the same authorization on both transports, including replay. Serialize competing publications with the unique key. Delete by app ID so an old retry cannot remove a replacement. Retain the collection reference in scoped retry state for reauthorization after removal.
4. Return a list of entries with global app ID, name and icon. Resolve the app ID through authenticated detail to obtain the table ID. Use local UUIDs in REST paths and stube:tables:app:<uuid> in links. Route through the declaring module's existing bundle or Hub screen. Treat names as text and accept only that module's app IDs and built-in icons. Never accept executable content or navigation targets from the list.
5. The existing grid rechecks Records rights for each operation. Opening via an app revalidates the publication on launch and resync. Unpublishing ends that route while leaving direct table access intact. Grant changes advance the Records ACL epoch. Track publication visibility with a parent relation from the app to its collection through SDK authorization tuples, added and removed in the publication transaction to advance the epoch. This relation grants no additional collection rights. No new CloudEvents emitted or consumed.
6. Refresh entries on launcher entry, publication changes and visibility resync. Clear on sign-out, household switch, disablement, failed refresh or lost access. Discard late responses from previous sessions. Keep static navigation usable if a provider fails. Use existing launcher controls and the Tables owner menu on web and Hub. Explain that publishing preserves sharing and removal keeps the table.

## Risks / Trade-offs

- A stale launcher can briefly show an old entry. Recheck before rendering any grid and clear stale content on denial.
- A shared manifest cannot tell who can read a table. Fetch authorized entries separately and keep results in session memory only.
- Publishing makes a shortcut visible to existing readers. Show the audience before confirmation and keep management owner-only.

## Migration Plan

Apply the Tables schema-only migration before enabling discovery. Existing tables start unpublished. Metadata stays in PostgreSQL and can be read in a database dump. The portable schema.json and rows.jsonl export is unchanged and no extra files land on disk. Roll back by disabling the contribution and routes while retaining metadata. Remove publication relations and drop only the apps table after explicit approval and verified backup.

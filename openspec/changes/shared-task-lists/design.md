# Design

## Context

Tasks already authorizes each transaction and replay against household edit.

## Goals / Non-Goals

Preserve old IDs and completion semantics while allowing both kinds in each list. No per-list ACL or SDK changes.

## Decisions

Create forced-RLS m_tasks.lists. Materialize the two default UUIDv7 rows on first authorized discovery with a unique household and legacy key. Nullable household-qualified foreign keys on shopping_items and chores retain old rows. NULL denotes the native default for that table. Explicit selections resolve inside the transaction. Bind cursors to the selected ID. Export list metadata and associations as household JSON. No CloudEvents change.

## Risks / Trade-offs

Concurrent discovery may race. Insert defaults in fixed order with conflict handling. Rename under a row lock to reject stale revisions.

## Migration Plan

Apply schema-only migration 3. Restore the pre-upgrade backup and previous binary for rollback.

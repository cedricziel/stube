# Tasks

Each group is one PR. Start with the named failing tests. Extend Rust, WIT and test fakes together as operations land.

## 1. Private collection storage

- [x] 1.1 Fail `collections_isolate_same_id_across_households` before adding schema-only migrations, forced RLS, scoped keys and rollback instructions.
- [x] 1.2 Fail `ungranted_collection_matches_missing_id`, `missing_capability_gets_no_handle` and `second_module_cannot_open_inventory` before adding the optional SDK capability, contract minor bump, host binding and private create/open/list.

## 2. Share a collection

- [x] 2.1 Fail `only_owner_manages_current_member_grants` and `grant_retry_advances_epoch_once` before adding owner, reader and editor checks and scoped grant management.
- [x] 2.2 Fail `revoked_reader_must_resync` before invalidating visibility and checking permissions on replay.

## 3. Typed columns

- [ ] 3.1 Fail `rename_keeps_values_and_field_ids`, `editor_cannot_change_schema` and `managed_schema_requires_provisioning` before implementing title and field changes with revisions.
- [ ] 3.2 Fail `invalid_types_and_lossy_changes_leave_schema_intact` before adding typed validation and gateway-aligned size limits.

## 4. Record mutations

- [ ] 4.1 Fail `reader_cannot_write`, `stale_revision_preserves_winner` and `invalid_document_rolls_back` before implementing transactional create, get, patch and delete.
- [ ] 4.2 Fail `retry_emits_one_change_and_event` and `rollback_emits_nothing` before exposing mutations with atomic change and event recording, including deletion.

## 5. Query inventory

- [ ] 5.1 Fail `equal_prices_page_once`, `reject_unknown_filter_and_excess_limit` and `cursor_cannot_cross_query_or_grant` before adding bounded filters, sorting and continuation.

## 6. Portable snapshot

- [ ] 6.1 Fail `export_round_trips_empty_and_populated_schema` and `revoked_export_returns_no_bytes` before streaming schema and rows from one snapshot.

## 7. SDK integration

- [ ] 7.1 Fail `inventory_uses_only_public_records_contract` in a consumer fixture spanning create, rename, query and export. Verify WIT package version and existing native compatibility. Update stube-core-extension and stube-module guidance. Run focused Rust and database tests, architecture, spec-check, make check, verify and applicable required CI checks.

# Tasks

One group per PR. Write each named failing test first. For every route change run make api-client, update affected clients and run make api-check. Record missing surfaces and evidence in the owning issue.

## 1. Private inventory

Requires: structured-records group 3 ("Typed columns")

- [x] 1.1 Fail `missing_scope_hides_tool_and_forbids_route`, `hidden_and_missing_table_problem_parity`, `disabled_tables_is_unreachable` and `inventory_create_list_get_rename_parity` before registering the module, scopes, routes and tools with shared authorization and retry handling.
- [x] 1.2 Fail `field_add_rename_parity_denial_and_retry` before exposing stable typed fields through both adapters.

## 2. Maintain rows

Requires: structured-records group 5 ("Query inventory")

- [x] 2.1 Fail `row_crud_parity_denial_retry_and_conflict` before mapping conditional writes and reads to Records.
- [x] 2.2 Fail `filtered_pages_match_across_transports` and `foreign_table_is_hidden` before exposing list queries.

## 3. Share inventory

- [x] 3.1 Fail `member_grants_parity_owner_only_and_retry` and `revocation_blocks_replay` for grants and replay. Compare never-granted and revoked requests with missing IDs on both transports before exposing list, grant and revoke operations.

## 8. Stream unknown-length ZIP entries

Risk: unknown-length table exports need streaming without a multi-GB buffer or a wrong size, and a failed producer must not leave a complete-looking archive.

- [x] 8.1 Add `write_stream` with a ZIP64 local header, 64-bit descriptor and 32-bit central fields when the final sizes fit, covering `an_unknown_length_entry_is_readable_and_uses_zip64`, `an_unknown_length_stream_that_fails_leaves_no_final_zip` and `an_unknown_length_entry_uses_zip64_at_the_32_bit_boundary`. Verify `cargo test -p stube-zip-stream` passes, including `unzip -t` on the small `rows.jsonl` archive and no central directory or end record after a failed stream. The 32-bit boundary is proved in memory without a multi-GB fixture.

## 4. Save a copy

Requires: structured-records group 6 ("Portable snapshot"); household-tables group 8 ("Stream unknown-length ZIP entries")

- [x] 4.1 Fail `export_archive_parity`, `revoked_resource_link_is_denied` and `oversized_mcp_resource_directs_to_rest_export` before serving the archive and authorized MCP resource.

## 5. Build a table on web

- [x] 5.1 Fail `web_inventory_schema_and_rows` before adding discovery, table and column editing, grid and row detail.
- [x] 5.2 Fail `web_filter_sort_share_export_and_revoke` and `web_stale_edit_keeps_draft` before completing controls and resync.

- [x] 5.3 Fail `a_phone_shows_rows_before_anything_is_asked`, `a_phone_says_what_is_filtered_and_sorted` and `a_filter_that_finds_nothing_does_not_call_the_table_empty` before moving the filter and the sort order of a narrow window behind one button.
- [x] 5.4 Fail `a_row_opens_at_its_first_value_and_anywhere_on_it` and `a_row_without_a_first_value_says_what_opens` before the first value of a row takes the place of the column with **Open**.

## 6. Maintain inventory in Hub

- [x] 6.1 Fail `hub_inventory_compact_and_wide` before wiring discovery, table and field management, row editing and queries in Hub.
- [x] 6.2 Fail `hub_share_export_and_clear_revoked_grid` and `hub_conflict_keeps_input` before completing grants, save and recovery.

## 7. Prove the household workflow

- [x] 7.1 Fail `web_owner_hub_editor_inventory_round_trip` covering cross-client changes, REST and MCP reads and revoked access. Document the workflow and update stube-module guidance. Run focused server, Flutter and web tests, accessibility and visual review, make check-dart-visuals, make spec-check, make check, verify and applicable required CI checks.

  [PR #3005](https://github.com/cedricziel/stube/pull/3005) records the separate `make check` runs, focused retries and shared checks. No single local run passed in full. Both live tests passed on `09982641c`. Three Photos tests timed out locally and passed on another machine at the same revision with unchanged timeouts. Apps revision `4fdc75540` passed `make api-check` with matching inputs and generated outputs.

## 9. Keep an open row across signing in again

- [x] 9.1 Fail `a_typed_row_comes_back_with_its_table`, `a_retried_add_keeps_its_key`, `a_row_deleted_meanwhile_keeps_what_was_typed`, `a_table_gone_meanwhile_says_so` and `a_retried_load_still_opens_the_form` before keeping Hub's open row form, guarded by `a_typed_row_is_shown_to_no_other_account`.
- [x] 9.2 Fail `a_form_waits_while_another_table_opens`, `a_form_waits_after_going_back_from_a_failed_load`, `saving_a_deleted_row_keeps_what_was_typed` and `a_deleted_row_with_no_answer_can_be_saved_again` before keeping the waiting form and the typed text of a deleted row, guarded by `a_refused_table_drops_the_waiting_form`, `an_open_form_wins_over_a_waiting_one` and `saving_into_a_gone_table_keeps_nothing`.
- [x] 9.3 Fail `a_refused_app_link_drops_the_form_403` and `_404`, `an_unshared_table_drops_the_waiting_form`, `a_refused_list_drops_the_waiting_form`, `a_table_gone_at_the_restored_row_check_keeps_nothing`, `reloading_a_deleted_row_keeps_what_was_typed` and `deleting_a_deleted_row_keeps_what_was_typed` before dropping what is no longer allowed and keeping the typed text of a gone row only, guarded by `another_household_gets_nothing`, `another_account_gets_nothing`, `another_server_gets_nothing`, `signing_out_keeps_nothing`, `a_sign_in_that_ends_keeps_nothing` and `reloading_in_a_gone_table_keeps_nothing`.
- [x] 9.4 Fail `a_table_answering_before the_list_without_it`, `a_row_said_gone_stays_so_when_the_next_check_fails`, `a_delete_confirmation_closes_when_the_row_is_gone` and `a_gone_row_check_answering_before a_delete_conflict` before closing a restored form whose table is unlisted and keeping a gone row gone, with every pair of requests in flight answered in both orders.

# Tasks

Start each task with the named failing test. Land groups in order, one PR each.

## 1. Isolate the household list

- [x] 1.1 `shopping_isolated_by_household` proves the Tasks module migration, forced RLS and tenant purge. Register the feature and update stube-module.
- [x] 1.2 `mixed_shopping_resolution_hides_denials`, `account_exports_omit_shopping` and `shopping_json_preserves_state` cover permissions, resolution and portable export before members enter data.

## 2. Add and read groceries in the shared service

- [x] 2.1 `second_member_reads_milk`, `guest_cannot_add_or_read`, `shopping_cursor_is_personal` and `invalid_label_rejected` exercise shared services.

## 3. Expose groceries over REST and MCP

Use the transactional replay shipped in nextcloud-files-import task 2.1b (SDK 1.17). Verify live household access before returning stored results.

- [x] 3.1 `shopping_list_add_parity`, `retry_add_once` and `revoked_replay_denied` cover REST, MCP, denied requests and replay. Regenerate clients with make api-client and check affected apps.

## 4. Mark a purchase

- [ ] 4.1 `check_and_correct_parity`, `guest_and_foreign_update_denied`, `stale_check_conflicts` and `retry_check_preserves_correction` cover conditional writes over REST and MCP. Regenerate clients and check affected apps.

## 5. Shop from two phones

- [ ] 5.1 `shopping_phone_shows_confirmed_state` and `denial_discards_late_response` cover the accessible module web view, audience, retry and refresh. Update the UI guidance and user guide.
- [ ] 5.2 `two_members_confirm_purchase` exercises two independent mobile sessions. Record the synthetic two-phone result separately. Run focused tests, web checks, make check, verify and all applicable required CI checks.

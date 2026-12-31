# Tasks

One group per PR in order. Start with the named failing tests. Coordinate SDK, Records, WIT and Tables edits with their owners first. For each API change run make api-client, update affected apps and compatibility evidence, regenerate the guide and run make api-check. Keep [#2849](https://github.com/cedricziel/stube/issues/2849) open for missing surfaces.

## 1. Declare the shopping action

Requires: tasks-shopping group 2 ("Add and read groceries in the shared service")

- [x] 1.1 Fail `reject_unregistered_action` and `action_contract_round_trips_wit` before adding the capability, validated descriptor and host-bound invocation contract needed for safe Tasks dispatch. Update module and extension skills, fakes and semver checks.

## 2. Add the item once

- [x] 2.1 Fail `shopping_action_rechecks_member_and_list`, `foreign_action_denied` and `lost_ack_after_purchase_never_readds` before contributing the Tasks action with atomic receipt and tenant purge.

## 3. Bind a pantry comparison

Requires: household-tables group 3 ("Share inventory")
Requires: structured-records group 4 ("Record mutations")

- [x] 3.1 Fail `comparison_requires_tables_opt_in_and_current_grant` and `renamed_decimal_stays_bound` before exposing bounded host bindings through Records and WIT. Update SDK guidance and Tables registration.

## 4. Protect comparison bindings

- [x] 4.1 Fail `same_generation_bind_requires_identical_source`, `different_owner_with_reader_access_cannot_take_over_binding` and `disabled_binding_rejects_delayed_registration` before storing owner-bound comparisons. Keep migration 0013 intact with both tenant tables. Allow exact retries and require a newer generation to change sources. Verify rejected requests leave the binding unchanged. Disable clears source references and retains the last generation so delayed retries cannot reactivate it.

## 5. Preserve rapid crossings

- [x] 5.1 Fail `rapid_rearm_yields_two_receipts`, `blank_low_and_rollback_emit_none`, `foreign_receipt_invisible` and `higher_generation_rebind_isolates_old_receipts` before recording private matches with the outbox. Test concurrent activation, value-free events and a new row reaching the same revision in a later generation.

## 6. Store personal rules

- [ ] 6.1 Fail `only_owner_can_manage_rule` and `workflow_export_and_purge_isolated` before registering Workflows, tenant storage, resolver, settings, export and purge. Update module guidance. Keep the launcher hidden until usable.

## 7. Deliver an authorized action

- [ ] 7.1 Fail `reordered_duplicate_delivery_one_run` and `automation_parent_stops_chain` before routing matching events through Jobs with durable run identity and bounded retries.
- [ ] 7.2 Fail `revoked_before_write_blocks_dispatch` and `disable_or_edit_cancels_pending` before binding execution to live grants and generation. Verify across households and worker restarts.

## 8. Configure through REST and MCP

- [ ] 8.1 Fail `rule_parity_approval_denial_and_replay` and `stale_edit_conflicts` before exposing rule operations through shared services and generated clients.

## 9. Inspect and retry

- [ ] 9.1 Fail `history_parity_redacts_after_revocation` and `concurrent_retry_parity_one_effect` before exposing paged history, detail and guarded retry through REST and MCP.

## 10. Configure on web

- [ ] 10.1 Fail `web_launcher_to_confirmed_pantry_rule` and `web_revoked_picker_clears` before adding the accessible guided editor and launcher entry. Update UI inventories and verify keyboard navigation.

## 11. Recover on web

- [ ] 11.1 Fail `web_run_detail_retry_and_denial` before showing safe run reasons, progress and retry controls.

## 12. Configure in Hub

- [ ] 12.1 Fail `hub_launcher_to_pantry_rule_compact_and_wide` and `hub_household_switch_clears_rule` before adding the in-app editor and launcher. Update UI inventories and check large text.

## 13. Recover in Hub and demonstrate

- [ ] 13.1 Fail `hub_retry_reflects_web_run_and_revocation` before adding run inspection and safe retry. Document the guide and record authorized, denied and retry evidence across all four surfaces in #2849.
- [ ] 13.2 Run `pantry_crossing_end_to_end`, focused checks, make check, verify and every applicable required CI check. Propose scheduled triggers separately only after this demonstration passes.

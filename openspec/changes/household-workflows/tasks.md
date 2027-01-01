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

- [x] 6.1 Fail `only_owner_can_manage_rule` and `workflow_export_and_purge_isolated` before registering Workflows, tenant storage, resolver, settings, export and purge. Update module guidance. Keep the launcher hidden until usable.

## 7. Declare a trusted comparison subscriber

- [x] 7.1 Fail `comparison_subscriber_requires_capability_and_exact_event` and `record_match_contract_round_trips_wit` before declaring a live household comparison subscriber and host-minted read-only matches on the delivery transaction. Check SDK and WIT parity. Registration alone must never grant access to a binding.

## 8. Preserve automation identity in the queue

- [x] 8.1 Fail `automation_parent_migrates_existing_rows`, `mixed_lineage_never_deduplicates` and `retry_supersedes_only_same_lineage` before storing the nullable host parent on jobs and events. Keep pending deduplication and retry supersession separate for ordinary work and each automation root. Verify fresh databases, upgrades, both enqueue orders and unchanged same-parent behavior.

## 9. Stop automation chains

- [x] 9.1 Fail `automation_parent_stops_chain`, `spawned_job_scope_keeps_parent` and `foreign_transaction_never_inherits_parent` before propagating host-stamped automation causation across delivery, Jobs, restart and the outbox. Retry the same job. Forward the original parent through ordinary subscribers and prevent a second automation. Verify module data cannot forge or clear it and private inputs never enter public payloads.

## 10. Match trusted Records deliveries

- [x] 10.1 Fail `foreign_receipt_never_claimed` and `wrong_collection_keeps_receipt` before binding private matches to the registered consumer and the host's actual household delivery. Reject mismatched events, stale generations, snapshots and automation parents. A rejected or rolled-back delivery preserves legitimate receipts. Consume only in the same transaction as successful subscriber work.

## 10b. Protect the registered consumer

- [x] 10b.1 Fail `another_consumer_cannot_rebind_or_disable` before storing the host-selected subscriber with the authorized Records binding. Preserve the consumer on exact retries, generation changes and disable. Reject another consumer even for the same creator. Never let a consumer adopt a legacy binding with no subscriber. Obtain the name from the registered contribution when the host wires activation.

## 11. Hand crossings to Jobs

- [x] 11.1 Fail `reordered_duplicate_delivery_one_run`, `enqueue_rollback_preserves_receipt` and `old_generation_cannot_select_new_input` before storing one run per crossing and enqueueing an opaque Job in the delivery transaction. Replay seeded private matches for revisions 5, 2, 5, 2. Require two runs through concurrent retries, restart and expiry of queue deduplication.

## 11b. Verify committed crossings through the household lane

- [x] 11b.1 Fail `committed_stock_crossings_reach_jobs` before completing the handoff. Bind a real Records row at stock 3 and minimum 3 and commit stock 2, 1, 3, 2 through the authorized writer. Deliver the actual outbox through the registered subscriber. Force enqueue failure and verify the receipt survives with no run or job. Retry successfully and require exactly two runs and two Jobs for revisions 2 and 5, with no remaining receipts. Keep this proof separate from seeded replay.

## 12. Bind action dispatch to the host Job

- [x] 12.1 After group 11b, fail `dispatch_refuses_untrusted_job` and `action_transaction_is_single_use` before extending the SDK and WIT at the next coordinated minor. Only a host-authorized household Job may request execution of its bound run. Deny missing or mismatched authority. The target receives one host-prepared transaction carrying the verified principal and private automation parent. Clones cannot take a second transaction. Preserve ordinary action calls, existing modules and Debug redaction. Include fakes and contract parity.

## 12b. Keep the shopping write in the authorized transaction

- [x] 12b.1 After group 12, fail `shopping_action_preserves_parent`, `foreign_action_transaction_denied`, `viewer_cannot_add_shopping_item` and `waiting_purchase_rechecks_revoked_access` before using the supplied transaction for the existing Tasks access checks, item, search effect and action receipt. Recheck access after waiting and on replay. A denied attempt creates no item or receipt. Never fall back to a new transaction on failure. Preserve household-only destinations, ordinary calls, chosen-person sharing and takeover after an owner leaves.

## 12c. Hold source access through the target commit

- [x] 12c.1 After groups 10b and 12b, fail `source_grant_serializes_with_action_commit` and `inactive_binding_denies_action` before adding the host Records check inside the supplied household transaction. Lock the collection before checking the live source, creator, registered consumer, row and active generation. Exercise both grant removal orders with database barriers. In `membership_removal_and_rejoin_without_regrant_denies_action` and `revoked_reader_while_blocked_on_membership_denies_action`, require fresh visibility after locking membership, including concurrent removal and rejoin without a new reader grant. Reject a foreign household, stale or disabled binding and changed source. Keep these locks until the caller commits or rolls back.

## 12c2a. Carry approved inputs and the exact match through the SDK

- [x] 12c2a.1 After #3310 and 12c.1, fail `matched_enqueue_requires_host_receipt`, `default_matched_enqueue_never_falls_back` and `comparison_approval_defaults_closed` before extending the SDK and WIT to 1.57. The cross-cutting concern is preserving the consenting member's authority across Records delivery, Jobs and a target module's write. Keep authority private to the host. Modules may submit confirmed inputs under the current authenticated request and pass a host-issued match back to Jobs. They cannot select an execution key, caller, parent, scope ceiling or approval. Keep existing 1.56 and earlier consumers working and deny unsupported approval paths. Check WIT shape, registry limits, redaction and the owning skill.

## 12c2b-schema. Keep approvals separate across membership changes

- [x] 12c2b-schema.1 After 12c2a, fail `execution_dedup_uses_rule_identity` and `expired_grant_renewal_never_revives_approval` before adding core/db 0015 and core/authz 0008. Check clean installation. In `approval_tables_enforce_forced_household_isolation`, verify forced isolation on both tables, including denied reads and writes. In `natural_expiry_then_in_place_renewal_denies_old_consent`, reject an approval update after wall-clock expiry in the original transaction, then renew the same tuple in a later transaction without restoring prior approval. Link each approval to current membership and any required direct reader or editor grant. Enforce a single execution per household, rule, generation, row, revision and action across distinct bindings. Stamp the approval identity at crossing commit so later consent cannot authorize an older receipt.

## 12c2b-upgrade. Verify existing household access across migration and rollback

- [x] 12c2b-upgrade.1 After 12c2b-schema, retain `approval_upgrade_keeps_members_and_groups` and `record_approvals_rollback_and_reapply` as upgrade tests. Seed existing memberships and group grants on core/db 0014 and core/authz 0007. Verify access after upgrade, execute the documented rollback of schema and tracking rows in one transaction, accept the previous versions and reapply both migrations.

## 12c2b. Store a generation's approval

- [x] 12c2b.1 After 12c2b-upgrade, fail `approval_cannot_move_to_another_generation` and `expired_reader_grant_denies_confirmation_waiting_on_collection_lock` before accepting a confirmation in the caller’s household transaction. Bind approval to the confirmed rule, exact version, source binding, consumer, authenticated principal, household, approved scope ceiling, action, target and confirmed input. Reject another household and absent access. Check wall-clock grant expiry after acquiring all locks for both new approvals and idempotent confirmations. Serialize edit and disable against dispatch. In `approval_grant_trigger_denial_is_hidden` and `other_approval_trigger_denials_stay_internal`, distinguish a direct grant lost during insert from unrelated database exceptions and verify rollback.

## 12c2b-rejoin. Prove prior consent stays invalid

- [x] 12c2b-rejoin.1 After 12c2b, retain `fresh_approval_does_not_revive_earlier_receipts`, `reader_rejoin_purges_grant_and_requires_regrant_before_fresh_approval` and `owner_rejoin_restores_access_without_reviving_old_approval`. Invalidate approval on source or access loss and membership termination. Never revive pending authority on rejoin. Exercise owner and reader rejoin, grant revocation and reconfirmation. In `expired_reader_grant_denies_idempotent_confirmation_waiting_on_approval_lock`, block a repeat confirmation on the saved approval until the direct grant expires, then verify denial without changing the saved row. Verify membership removal in both commit orders with the delivery tests in 12c2c.

## 12c2c-mint. Carry a committed crossing's approval through delivery

- [x] 12c2c-mint.1 After 12c2b-rejoin, fail `match_origin_is_private_and_clone_bound` and `consumed_match_keeps_its_original_approval`. While consuming a matching crossing, retain its stamped approval, household, event and exact subscriber in the host-only match. A clone shares its mint. A structurally identical match minted independently or during redelivery cannot borrow that identity. Preserve unapproved matches as observations with no authority. A later approval must never replace a missing or stale stamp. Verify two rules on one event, rollback and delivery retry, no foreign delivery, no identifiers in debug output, no additional public payload, WIT or module access.

## 12c2c. Bind one execution to one Job

- [x] 12c2c.1 After 12c2c-mint, fail `approval_cannot_move_to_another_crossing` before attaching the exact event, binding, generation, row, revision and Job to a single host-issued execution in the same delivery transaction. Verify the match belongs to the current host delivery, household and subscriber. Two rules matching one event with distinct inputs cannot exchange approvals. Retry each independently. Reject a foreign household, stale or disabled generation and reused match. Prove atomic rollback, one effect on redelivery and a stable key on lost acknowledgement. Keep the Job payload limited to the run ID. Recheck the creator's membership and direct grant, and refuse a lapsed grant in `lapsed_grant_refuses_matched_enqueue`. Refuse a caller's deduplication key in `matched_enqueue_refuses_a_dedup_key`, because the crossing already makes the Job unique. A refusal leaves no Job even when the handler commits. Accept one match and refuse another in the same delivery in `refused_match_does_not_undo_an_accepted_one`. Lock a binding before its receipts, the order source deletion uses, and prove it with `uncommitted_rebind_blocks_delivery_before_its_receipts`.

## 12c2c-membership. Serialize membership removal with delivery

- [x] 12c2c-membership.1 After 12c2c, retain both commit orders with the gateway membership fixture. In `membership_removal_before_matched_enqueue_denies`, hold removal uncommitted, prove enqueue waits and require `JobError::Forbidden` after removal commits with no Job or execution. In `matched_enqueue_before_membership_removal_commits_job`, hold the accepted delivery open and prove removal waits for commit. Require removal to clear consent while preserving the original execution identity and Job. The default refusal fails these tests by never waiting or accepting the authorized handoff. Exercise dispatch races separately in 12c3.

## 12c3. Authorize the claimed Job

- [x] 12c3.1 After 12c2c-membership, fail `revoked_before_write_blocks_dispatch` and `cancelled_action_rolls_back` before the host resolves the registered action and checks the live Job, approved generation, creator, household, scopes, module enablement and source access. Hold these checks through target commit. Exercise both commit orders with barriers, including grant removal and rule edits. Verify rollback on cancellation and connection loss. Never accept caller-supplied identity, authority or execution keys. In `dispatch_before_revocation_commits_the_action`, prove the other commit order. Keep the claim's heartbeat running while its action waits, in `waiting_action_keeps_its_lease`. Refuse a cancelled Job or a replaced claim at the commit in `guarded_commit_needs_the_current_uncancelled_claim`, and never report a replaced claim as final in `replaced_claim_is_unavailable_and_the_new_one_writes_once`. Stop for a disabled account and a deleted household in `disabled_account_stops_the_action` and `household_deleted_after_the_claim_stops_the_action`. Prove both orders of a role change in `action_keeps_the_role_it_locked_while_a_change_waits` and `action_that_waits_for_a_role_change_runs_with_the_new_role`. Deny a Job of another household in `job_without_its_own_execution_is_denied`, and run the same path in a separate worker in `standalone_worker_runs_the_approved_action`. No migration, WIT or contract version changes.

## 12d-suspended. Stop rules of a suspended household

- [x] 12d-suspended.1 After 12c3, fail `household_suspended_after_the_claim_stops_the_action` and `lifted_suspension_never_revives_a_stopped_job` before a dispatch also requires that the household is not suspended. Answer `Stopped`, write nothing and keep the approval, so a later crossing works again once the suspension ends.

## 12d-handoff. Deliver only approved crossings

- [x] 12d-handoff.1 After 12c3, fail `unapproved_crossing_leaves_no_run_or_job` and `refused_rule_does_not_block_another_rule` before the pantry subscriber hands its match to the approved enqueue. Send no deduplication key. Treat `Forbidden` as final for that match, keep no run for it and handle the rest of the event. Any other failure rolls the delivery back. Move the existing delivery tests to real, approved Records crossings and keep every case they cover.

## 12d. Execute an authorized shopping action

- [x] 12d.1 After 12d-suspended and 12d-handoff, fail `disable_or_edit_cancels_pending` and `lost_ack_after_purchase_never_readds` through the worker before replacing the unavailable handler. Repeat the revocation cases through the worker. Test household isolation, terminal denial after grants return and bounded transient retries using the same execution key even after item removal. Extend `reordered_duplicate_delivery_one_run` to require exactly two unchecked shopping additions. Record the outcome on the run. In `stopped_retry_says_the_item_may_exist`, add a Workflows migration that marks a run that stops or fails after an earlier attempt as uncertain. Keep activation unavailable until this passes.

## 13a. Let Workflows manage its own comparison

- [x] 13a.1 After 12c3, fail `comparison_management_defaults_closed` and `comparison_management_round_trips_wit` before adding check, bind and disable to `ComparisonApprovals` and WIT at the next coordinated contract minor. Each takes the member and the caller's household transaction. The check covers the source, the action, its target and its input. Existing implementations compile unchanged, because the new methods refuse by default. Update module and SDK guidance.

## 13b-store. Change a comparison inside the caller's transaction

- [x] 13b-store.1 After 13a, fail `bind_and_disable_roll_back_with_the_caller` and `creator_disables_without_the_source_store` before giving the Records store check, bind and disable in a supplied household transaction. The existing calls open a transaction and use the same code. Refuse a transaction of another household. Lock the collection before membership and the comparison. Disable finds the source module from the stored binding, so it needs neither source access nor a running source module.

## 13b. Serve comparison management from the host

- [x] 13b.1 After 13b-store, fail `rule_and_binding_roll_back_together`, `module_cannot_name_another_consumer`, `input_cannot_name_another_target` and `hidden_source_or_list_matches_missing` before giving a module with the capability a host service for check, bind, disable and confirm. Route a source to the Records store of the module that owns its collection, and require that module's opt-in. Accept only a comparison subscriber and a rule of the calling module. In check, resolve the target as the signed-in member before taking a lock. In confirm, check the view permission in the supplied transaction. Validate the input with the registered action. The target must belong to the action's module and be the only object the input names. Require read scope on the source module and write scope on the action's module, and take the scopes for the approval from the host. Test another household, another member's binding, a source in a module without opt-in and turning off while the source module is off.

## 13c-create. Create and read rules that stay off

- [x] 13c-create.1 After 13b, fail `rule_definition_parity_and_denial`, `rule_create_replays_once`, `rule_hides_its_definition_after_access_ends` and `rule_list_pages_only_own_rules` before exposing create, list and read through one service in REST and MCP. Store the chosen row, both fields and the target with the rule in a Workflows migration that also allows empty approved scopes while a rule is off. A rule starts off, with no binding, approval or effect. After access to the source or the list ends, return only the rule's ID, revision, on or off state and that it is not available. Decide that with one view check in the read transaction, never with the host's check, which locks the source. Extend export to the new columns with the same rule. Regenerate the clients.

## 13c-change. Edit, turn off and delete rules

- [x] 13c-change.1 After 13c-create, fail `stale_edit_conflicts`, `rule_turns_off_without_source_access` and `deleted_rule_leaves_nothing` before exposing edit, turn off and delete through the same service in REST and MCP. An edit only of a rule that is off. Reject a stale revision with 409. Turning off and deletion work after source access ended. Regenerate the clients.
- [x] 13c-change.2 Fail `purge_removes_rules_and_bindings_for_the_household_and_deleted_accounts` before removing a deleted account's rules, runs and comparison bindings, and a purged module's bindings.

## 13d. Turn a rule on with consent

- [x] 13d.1 After 12d and 13c-change, fail `rule_activation_requires_confirmation`, `edit_of_active_rule_requires_new_approval` and `activation_failure_leaves_rule_off` before exposing activation through REST and MCP. The request names the revision the member reviewed. The MCP tool always asks for confirmation. Bind, approve and turn on in one transaction. An edit that changes the source, target or label starts a new generation and cancels pending work. Activation while stock is already low adds nothing.

## 13e. Name the table in the question

- [x] 13e.1 Fail `activation_question_names_the_table` before Tables resolves its collections by name for members who can view them. Until then the question names the list and label, and shows the table, row and fields only as IDs.

## 14a. Show what a rule did

- [x] 14a.1 After 13d, fail `history_parity_redacts_after_revocation`, `history_shows_each_outcome` and `history_pages_only_own_runs` before exposing paged history and detail through REST and MCP. Show an uncertain run as one whose item may already be on the list. Record each run's source and list, and fail `history_follows_the_run_source` before hiding runs by access to those (D5). Show a running run as uncertain. Export the owner's runs under the same hiding rule.

## 14b. Let the host repeat an approved execution

- [x] 14b.1 Fail `repeat_keeps_the_execution_identity`, `repeat_refuses_ended_consent` and `ended_job_is_reported` before the host lets a module ask whether the Job of its execution ended and start that Job again (D10). Change the public contract additively.

## 14c. Retry a run

- [x] 14c.1 After 14a and 14b, fail `concurrent_retry_parity_one_effect` and `ended_job_shows_as_failed_and_uncertain` before exposing guarded retry through REST and MCP. A run can stay marked as running after its Job ended, because the worker died, an operator cancelled the Job or the outcome could not be saved. Show such a run as failed and uncertain, and allow its retry. A run whose Job was cancelled before its first attempt never started: show it as failed and not uncertain. Keep an uncertain mark when a retry starts, until the run succeeds. Fail `stale_attempt_cannot_end_a_retried_run`: an attempt from before the retry must not write its outcome on the run. The attempt number starts again with each retry, so the run needs its own retry count. Fail `retry_refuses_final_and_hidden_runs`. Store the Job's ID on the run at handoff, and tell clients whether a run can be retried.

## 15a. See and switch rules on web

- [x] 15a.1 Fail `web_launcher_lists_and_switches_rules` and `web_revoked_rule_clears` before adding the launcher entry and the list of the member's rules. A rule is turned on only after a review of its condition, item and audience from freshly read data, and turned off directly. Update the UI skills and verify keyboard navigation.

## 15b. Create a rule on web

- [x] 15b.1 Fail `web_launcher_to_confirmed_pantry_rule` and `web_revoked_picker_clears` before adding the accessible guided editor. It picks a table, a row, the stock and minimum fields, a shared list and a label, and shows the same review before the member confirms. Creating and turning on are two requests. When the second is refused or unanswered, return to the list, which shows whether the rule is on.

## 15c. Change or delete a rule on web

- [x] 15c.1 Fail `web_edit_discloses_cancelled_work` and `web_delete_asks_first` before adding edit and delete. Editing uses the same guided editor and needs the rule to be off. Say before confirmation that a change cancels additions that are still waiting. A stale revision keeps the draft and offers the newer rule.

## 16. Recover on web

- [x] 16.1 Fail `web_run_detail_retry_and_denial` before showing safe run reasons, progress and retry controls.

## 17. Use Workflows in Hub

- [x] 17.1 Fail `hub_launcher_to_pantry_rule_compact_and_wide` and `hub_household_switch_clears_rule` in Hub before changing what they show is missing. Hub hosts the web bundle, so no second editor is built. Check the launcher entry and its icon, Back from every page, large text and touch targets.
- [x] 17.2 Fail `hub_retry_reflects_web_run_and_revocation` in Hub's host page before changing what it shows is missing.

## 18. Explain and demonstrate

- [x] 18.1 Write the user guide and record authorized, denied and retry evidence across all four surfaces in #2849.
- [x] 18.2 Run `pantry_crossing_end_to_end`, focused checks, make check, verify and every applicable required CI check. Propose scheduled triggers separately only after this demonstration passes.

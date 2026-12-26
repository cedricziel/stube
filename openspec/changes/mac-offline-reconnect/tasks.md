# Tasks

Each group is a separate reviewed PR. Start each task with the named failing tests. Run focused tests, verify and required CI on each layer.

## 1. Show offline edits without enabling writes

- [x] 1.1 Fail `legacy_difference_has_no_baseline` and `verified_install_survives_restart`. Persist verified identity and digest outside the editable directory. Keep old differences untrusted.
- [x] 1.2 Fail `offline_reopen_shows_pending`, `other_household_cannot_read_journal` and `linked_draft_is_excluded`. Inspect stable bounded files through OfflineCopy and show counts and last check in Hub. Update stube-ui.

## 2. Prevent publication to a moved document

- [x] 2.1 Fail `guarded_replace_races_parent_move`, `revoked_write_precedes_mismatch` and `legacy_server_rejects_guarded_body`. Prove fresh unkeyed preflight, keyed refusal and no mutation through the gateway in `gateway_checks_destination_without_publishing`. Add the destination check to Files replacement, preserve legacy clients, test idempotent retry, regenerate with make api-client and run make api-check. This unblocks safe writes without new grants.

## 3. Recover interrupted edits before exposing upload

- [x] 3.1 Fail `lost_reply_keeps_later_edit`, `stop_exports_unsent_snapshot` and `revocation_blocks_resume`. Share reconciliation decisions with Linux, stage exact retries and protect recovery through process death. Update stube-feature and run Linux regressions.

## 4. Send reviewed edits from Hub

Land each subsection in its own PR. Keep the screen disconnected until the Files guard lands and the authenticated Hub path passes its checks.

### 4.1 Review one existing document

- [x] 4.1 Fail `only_confirmed_documents_publish`, `malformed_intent_is_retained_without_requests`, `unsupported_server_stays_receive_only`, `legacy_refusal_never_downgrades_or_drops_draft`, `readable_revoked_write_sends_zero_bytes`, `missing_ambiguous_stale_or_unsupported_check_sends_zero_bytes` and `substituted_file_requires_consent`. Require a fresh check and guarded replacement. Retain uncertain drafts.

### 4.2 Read the exact Mac entry

- [x] 4.2 Fail `same_bytes_do_not_hide_atomic_replacement` and `case_and_unicode_aliases_are_unavailable`. Read identity and bytes together from the sandboxed folder.

### 4.3 Transfer once and stop promptly

- [x] 4.3 Fail `resume_requires_fresh_204_and_final_guard`, `interrupted_append_needs_new_consent_and_check_before_head` and `stop_during_check_returns_before_late_response`. Report confirmed offsets and stop without automatically resending bytes.

### 4.4 Show the consent decision

- [x] 4.4 Fail `enter_defaults_to_cancel_without_consent`, `changed_identity_requires_fresh_consent` and `narrow_evening_at_double_text_keeps_accessible_actions`. Show the destination, replacement visibility, progress, Stop and uncertain outcomes in a widget harness.

### 4.5 Bind the decision to the current account and destination

- [x] 4.5 Fail `mac_consent_to_controller_household`, `mac_consent_to_controller_rename`, `mac_consent_to_controller_stop` and `mac_consent_to_controller_send`. Exercise the real controller through the screen and recheck the Home listing. Verify success, move and permission loss against the disposable gateway.

### 4.6a Respect the current session grant

- [x] 4.6a Fail `mac_consent_to_controller_no_core_write`, `mac_consent_to_controller_refresh_reduced` and `scope_follows_only_the_current_session`. Keep actual grants in memory and stop on a reduced grant without changing requested scopes.

### 4.6b Open the reviewed edit from Hub

- [x] 4.6b Fail `hub_review_verified_document`, `hub_denied_review_keeps_draft`, `hub_stop_keeps_pending_edit`, `hub_denied_then_edited_again` and both `hub_lost_response_edit_before_check` orderings. Connect the account-scoped offline folder to review, persist verified history and document manual publication. Repeat `check_now_verifies_both_copies` against the integrated path. No local additions or privileges by default.

## 5. Bring back remote edits and keep both drafts

Regression coverage for 5.1 includes `renamedRollbackEdit` and `saveDuringFinalSwap`. Preserve the resolved spelling and keep both saves when an editor races rollback.

- [x] 5.1 Fail `remote_edit_updates_unchanged_copy`, `editor_race_keeps_displaced_bytes` and `hidden_remote_keeps_local`. Stage verified updates and expose recoverable originals.
- [x] 5.2 Fail `receive_only_missing_saved_copy`, `two_writers_keep_both`, `reviewed_version_changed_again`, `local_digest_changed_during_review` and `denied_resolution_preserves_drafts`. Explain how to check again if Finder cannot show a saved copy, including in receive-only sessions. Show both drafts, keep the server sibling outside enrollment and require a fresh decision after another change.

## 6. Reconnect while Hub is open

Land 6.1a and 6.1b in dependency order as separate PRs.

- [x] 6.1a Fail `foreground_and_reconnect_coalesce`, `stop_cancels_queued_pass`, `former_member_cannot_resume`, `manual_and_reconnect_coalesce`, `idle_page_receives_on_reconnect`, `opening_page_aborts_stalled_reconnect` and `stop_during_reconnect`. Share one authorized receive-only pass per binding between manual and foreground checks.
- [x] 6.1b Fail `foreground_checks_paired_folder_outside_settings`, `quick_resume_rechecks_after_cancelled_lookup`, `resume_during_switch_checks_settled_home_refused_*`, `reconnect_during_review_never_sends` and `old_household_cannot_resume`. Connect foreground and network recovery signals to the active account and document foreground limits.
- [ ] 6.2 Fail `mac_conflict_visible_to_owner_only`. Verify REST, MCP, web and embedded Files observations and denial with synthetic data. Record real Mac offline restart, reconnect, Finder and second-client evidence separately on #1824. Run focused Rust, Dart, native and web tests, make check, visual and spec checks, verify and all applicable required CI.

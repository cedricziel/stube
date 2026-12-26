# Tasks

Each group is a separate reviewed PR. Start each task with the named failing tests. Run focused tests, verify and required CI on each layer.

## 1. Show offline edits without enabling writes

- [ ] 1.1 Fail `legacy_difference_has_no_baseline` and `verified_install_survives_restart`. Persist verified identity and digest outside the editable directory. Keep old differences untrusted.
- [ ] 1.2 Fail `offline_reopen_shows_pending`, `other_household_cannot_read_journal` and `linked_draft_is_excluded`. Inspect stable bounded files through OfflineCopy and show counts and last check in Hub. Update stube-ui.

## 2. Prevent publication to a moved document

- [x] 2.1 Fail `guarded_replace_races_parent_move`, `revoked_write_precedes_mismatch` and `legacy_server_rejects_guarded_body`. Prove fresh unkeyed preflight, keyed refusal and no mutation through the gateway in `gateway_checks_destination_without_publishing`. Add the destination check to Files replacement, preserve legacy clients, test idempotent retry, regenerate with make api-client and run make api-check. This unblocks safe writes without new grants.

## 3. Recover interrupted edits before exposing upload

- [ ] 3.1 Fail `lost_reply_keeps_later_edit`, `stop_exports_unsent_snapshot` and `revocation_blocks_resume`. Share reconciliation decisions with Linux, stage exact retries and protect recovery through process death. Update stube-feature and run Linux regressions.

## 4. Send reviewed edits from Hub

- [ ] 4.1 Fail `only_confirmed_documents_publish`, `check_now_verifies_both_copies` and `unsupported_server_stays_receive_only`, `legacy_refusal_never_downgrades_or_drops_draft`, `readable_revoked_write_sends_zero_bytes`, `missing_ambiguous_stale_or_unsupported_check_sends_zero_bytes`, `resume_requires_fresh_204_and_final_guard` and `substituted_file_requires_consent`. Add local consent, guarded manual publication, progress and stop. No local additions or privileges by default.

## 5. Bring back remote edits and keep both drafts

- [ ] 5.1 Fail `remote_edit_updates_unchanged_copy`, `editor_race_keeps_displaced_bytes` and `hidden_remote_keeps_local`. Stage verified updates and expose recoverable originals.
- [ ] 5.2 Fail `two_writers_keep_both`, `reviewed_version_changed_again`, `local_digest_changed_during_review` and `denied_resolution_preserves_drafts`. Show both drafts, keep the server sibling outside enrollment and require a fresh decision after another change.

## 6. Reconnect while Hub is open

- [ ] 6.1 Fail `foreground_and_reconnect_coalesce`, `stop_cancels_queued_pass` and `former_member_cannot_resume`. Schedule one authorized pass per binding and document foreground limits.
- [ ] 6.2 Fail `mac_conflict_visible_to_owner_only`. Verify REST, MCP, web and embedded Files observations and denial with synthetic data. Record real Mac offline restart, reconnect, Finder and second-client evidence separately on #1824. Run focused Rust, Dart, native and web tests, make check, visual and spec checks, verify and all applicable required CI.

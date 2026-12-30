# Tasks

One group per PR in order. Start with the named failing tests. Run focused checks, verify and required CI on each PR.

## 1. Store private Mac observations

- [x] 1.1 Fail `pairing_preset_only`, `contact_replay_preserves_time` and `contact_rejects_local_details_and_agents`. Add isolated storage and user-only contact through Files. Document the observation exemption, update stube-module and regenerate with make api-client. Keep enrollment disabled.

## 2. Distinguish two reported Macs

- [x] 2.1 Fail `single_pairing_is_scoped`, `pairings_two_macs_one_home` and `pairings_hidden_from_shared_editor_and_other_home`. Prove collection and single-row reads, including files_sync_pairings parity including stale and missing rows. Update stube-module and regenerate with make api-client. This lets the owner identify separate observations.

## 2a. Require confirmation even for unattended agents

- [x] 2a.1 Fail `mandatory_tool_refuses_unattended`, `mandatory_tool_consent`, `two_pairing_prompts_differ` and `mandatory_tool_preserves_existing_defaults`. Add the shared SDK flag and host checks before exposing stop. Test using synthetic tools with two global IDs, bump the SDK minor contract, update owning skills, run architecture and semver checks. This group can proceed independently from groups 1 and 2.

## 3. Record a stop for exactly one pairing

- [x] 3.1 Fail `stop_confirmation_declined_or_unavailable`, `changed_pairing_invalidates_confirmation`, `agent_rest_stop_denied`, `stop_rest_mcp_same_target`, `unapproved_stop_denied`, `stop_replay_rechecks_membership_and_edit` and `late_register_cannot_undo_stop`. Require groups 2 and 2a. Add keyed stop and approved tool replay with both global IDs and always_confirm enabled. Race contact against stop and prove another pairing and session survive. Regenerate with make api-client, update affected consumers and run make api-check. This unblocks a durable request while a Mac is away.

## 4. Bind enrollment to the original Mac folder

- [x] 4.1 Fail `binding_code_survives_restart`, `corrupt_enrollment_blocks_fallback` and `stop_before_register_both_orders`. Persist opt-in and recovery identity across uncertain registration and offline detach. Keep enrollment disabled.

## 5. Preserve Mac work through interruption

- [x] 5.1 Fail `detached_ack_after_sign_in`, `restart_at_each_detach_boundary`, `stop_recovery_without_space_blocks_resume`, `offline_stop_retries_ack_after_restart` and `old_ack_cannot_stop_new_pairing`. Bind registration and pending recovery to the local account, household and binding. Reuse local Stop and keep unsent drafts. This unblocks safe disconnect before enabling registration.

## 6. Protect transfers and staged replacements

- [x] 6.1 Fail `stop_before_staged_install`, `edit_lost_after_contact`, `stop_between_chunks_blocks_publish` and `lost_contact_reply_needs_fresh_read`. Require the individual live check for each transfer request and install. Keep enrollment disabled.

## 7. Honor the request in Mac Hub

- [x] 7.1 Fail `upgrade_keeps_unenrolled_sync`, `rollback_blocks_enrolled_sync`, `mac_reconnect_stop_before_download`, `check_now_missing_registration` and `revoked_grant_never_resumes`. Gate manual, foreground, reconnect and reviewed transfers, including existing bindings. Offer opt-in and preset selection. Show the label, code and recovery state in Offline folder. Run native and Dart regressions including disabled or older servers.

## 8. Finish from web and Apple Hub

- [x] 8.1 Fail `phone_selects_work_mac_by_label`, `two_mac_codes_age_independently`, `cancel_or_stop_only_selected_mac`, `lost_stop_reply_reloads_without_resend` and `denied_or_switched_home_clears_rows` in Files web. Reuse folder details in embedded Files. Fail `hub_files_stop_without_handoff` at compact and wide sizes with denied access and large text. Update stube-ui and member guidance.

## 9. Verify both Macs

- [x] 9.1 Fail `closed_mac_stop_then_reconnect_keeps_both_drafts` against a disposable gateway. Record synthetic REST, MCP, web and Hub results and remaining physical Mac, iPhone and iPad proof on #1824. Check Finder copies, offline restart, revoked access and the unaffected second Mac. Run focused Rust, web, Dart and native tests, make check-dart-visuals, make spec-check, make check, the verify skill and every applicable required CI check.

## 10. Explain a finished background stop

- [x] 10.1 Fail `background_remote_stop_is_explained_on_reopen`, `ended_folder_shows_while_the_server_stalls`, `ended_folder_hides_after_pairing_again`, `ended_folder_never_returns_after_an_ordinary_copy_stops`, `ordinary_stop_hides_prior_folder_when_marker_fails`, `unreadable_draft_stays_above_the_ended_folder`, `another_household_hides_the_ended_folder`, `late_ended_read_never_leaks_after_household_change`, `ended_folder_follows_the_screen_language` and the `ended_names_only_the_newest_finished_stop` cases (`requested`, `preserved`, `missing folder`, `symlink folder`, `damaged record`, `damaged newer hides row`, `invalid marker`, `unreadable marker`, `ordinary stop hides prior row`, `ordinary stop without history writes no marker`, `marker failure never blocks detach`, `invalid name`, `traversal name`, `another household`, `another account`, `detached stop`, `newest of two`, `missing newest never falls back`, `unfinished newest never falls back`). Add `MacStop.ended()`, the scoped non-JSON hidden-stop marker for ordinary stops, and one row on Offline folder while no folder is paired, with HubTexts in English and both German registers. Leave existing folder wording and the transient stale label unchanged; add Member guidance and run the focused Mac tests, Dart analyze and format, `make check-dart-visuals`, `make spec-check` and required CI. This closes no physical-device proof on #1824.

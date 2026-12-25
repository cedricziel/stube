# Try a Nextcloud folder

## 1. Decide whether to copy

- [x] 1.1 Start with `preview_stays_inside_selected_folder` and `denied_source_never_exposes_credentials`. Let a member connect on their computer and inspect one folder using read-only requests.
- [x] 1.2 Start with `cancel_leaves_both_libraries_intact` and `preview_marks_unknown_space_and_unreadable_subtrees`. Show the intended destination, size, exclusions, name collisions and gaps before confirmation.

## 2. Open a verified copy in Files

- [x] 2.1a Start with `move_locks_path_before_private_create_checks_readers`, `private_create_never_adopts_an_unsettled_file`, `private_create_rest_replay`, `shared_parent_blocks_resume` and `share_during_copy_refuses_publish`. Guard REST creation and stat in Files and regenerate the API.
- [x] 2.1b Start with `keyed_tool_replays_once`, `non_replayable_refusal_releases_the_key` and `replay_rechecks_access`. Wire the existing idempotency store into MCP for the missing replay prerequisite.
- [x] 2.1c Start with `shared_parent_blocks_resume`, `share_during_copy_refuses_publish`, `group_membership_race_blocks_private_create_rest_and_mcp` and `private_create_rest_mcp_replay`. Add the Files privacy condition and advertise support. Reject unsupported servers. Amend Files creation scenarios, update the owning skill, run `make api-client` and `make api-check`.
- [x] 2.1d Start with `private_retry_after_share`, `interrupted_private_settlement` and `replacement_before_private_settlement_preserves_type_and_blocks_replay`. Bind guarded REST retries to the committed node and recheck privacy before publication or replay.

- [x] 2.2 Start with `holiday_copy_keeps_dates_and_empty_folders`, `conflict_never_overwrites` and `denied_write_stops_copy`. Copy the confirmed tree into a fresh private folder with existing Files operations.
- [x] 2.3 Start with `changed_source_or_wrong_hash_blocks_success` and `private_copy_listing_matches_rest_and_mcp`. Verify bytes, account for every entry and link to the folder. Test both authorized and uninvited accounts.

## 3. Finish after a disruption

- [x] 3.1 Start with `resume_against_running_files`, `resume_after_disconnect_or_full_quota` and `lost_create_reply_reuses_key`. Keep progress locally and resume without duplicates, including a restart halfway through a file.
- [x] 3.2 Start with `revoked_access_stops_resume` and `switching_households_hides_receipt`. Recheck both accounts, guard saved progress and offer a way to forget it. Document a trial and its limits using synthetic files.
- [ ] 3.3 Run focused client and Files checks, the `verify` skill and all applicable required CI checks on the PR.

# Tasks

## 0. Keep private storage claims with the owner

- [x] 0.1 Start with `retention_charges_only_the_authorized_owner`. Add owner-checked retention and its WIT mapping so an editor cannot reclaim private history. Verify the SDK and blob service.

## 1. Keep a recoverable copy for the Home owner

- [x] 1.1 Start with `home_overwrite_survives_gc_across_writers`. Add the reversible schema and owner-only history object, retaining the previous distinct bytes through REST, WebDAV and the streaming service intended for MCP (files_write is not registered). Run deletion-enabled blob collection after expiring claims and grace. Amend the active Files scope and replacement scenarios in the same PR.
- [x] 1.2 Start with `history_quota_failure_preserves_both_versions`, `history_never_follows_copy_or_purge`, `history_ends_when_the_file_leaves_home` and `retention_releases_history_after_membership_loss`. Add `history_cannot_renew_editor_claims`, `history_uses_committed_blob_size_before_settlement` and `pending_replacement_is_not_a_retried_create`. Cover quota, replacement, rename, copy, trash, purge and ownership loss. Update Files storage guidance and the owning module skill.

## 2. Let the owner inspect and reverse a save

- [x] 2.1 Start with `versions_rest_mcp_owner_only`. Return identical history to the owner and deny shared editors, links and foreign households. Regenerate with `make api-client` and verify `make api-check`.
- [x] 2.1a Start with `only_the_private_retry_can_publish_before_replacement`. Check pending imports have no visible history and denied writes retain no save before the authorized retry.
- [x] 2.2 Start with `restore_rest_mcp_swaps_once` and `restore_rechecks_access_and_tag`. Implement conditional restore, REST response replay and one update event. Check `unpublished_import_has_no_history` rejects restore before publication. Verify sync cursors and maximum-depth restoration. Regenerate with `make api-client` and verify `make api-check`.

- [ ] 2.3 Start with `recover_budget_across_files_surfaces` using the private creation and transactional MCP replay from #1601. Recheck current access before replay, and prove the owner can restore and undo across both surfaces.

## 3. Recover from file details

- [x] 3.1 Start with `owner_can_cancel_restore_and_undo` and `stale_restore_prompts_refresh`. Check lost-response retry and revoked access. Add the version details, sharing warning, confirmation and undo. Document the one-save limit and demonstrate recovery in the Files guide.
- [ ] 3.2 Run focused Files and web tests, `make check`, the verify skill and applicable required CI checks. Confirm an owner recovers the budget and a recipient cannot browse its history.

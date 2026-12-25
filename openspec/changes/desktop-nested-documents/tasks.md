## 1. Receive nested documents

- [x] 1.1 Fail `unsupported_unicode_stops_before_transfer`, `ambiguous_siblings_stop_before_download`, `moved_conflict_stays_missing`, `local_only_is_reported`, `nested_download_requires_opt_in`, `linked_ancestor_never_receives_download`, `missing_known_path_pauses_discovery` and `denied_subfolder_stops_before_transfer`. Let a member opt into receiving new managed documents, including nested edits and comparison.

## 2. Publish new documents

- [x] 2.1 Fail `unsupported_local_descendant_stops_before_transfer`, `move_during_download_stops_creation`, `unsafe_unicode_names_are_not_created`, `create_409_retains_draft`, `offline_nested_creations_converge`, `new_name_conflict_keeps_both`, `denied_create_preserves_local` and `lost_create_reuses_request`. Create folders and files safely and document platform support and limits.
- [ ] 2.2 Verify the two-client outcome on Linux, run focused Dart checks, spec-check, the verify skill and applicable PR checks.

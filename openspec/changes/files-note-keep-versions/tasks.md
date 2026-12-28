# Tasks

## 1. Keep a displaced blob

- [x] 1.1 Start with a `keep` test in `stube-blobs`. Add `Blobs::keep` with a denying default and its WIT mapping.

## 2. Keep every save of a note

- [x] 2.1 Start with `every_note_save_is_kept`. Add the migration and append instead of replacing for notes, over REST and WebDAV.
- [x] 2.2 Start with `note_versions_survive_moves_and_go_with_the_file`, `a_full_quota_refuses_the_note_save` and `a_note_keeps_the_save_it_had_before_the_update`. Cover trash, move, copy, purge and member departure.

## 3. List and restore

- [x] 3.1 Start with `note_versions_page_and_restore`, `shared_note_versions_deny_viewers_and_outsiders` and `home_versions_stay_private_in_a_shared_folder`. Page the REST route, apply the audience rule, keep restore working for every editor. Run `make api-client`.
- [x] 3.2 Start with `note_versions_rest_mcp_parity`. Page `files_versions` with denied variants.

## 4. Saving by rename

- [x] 4.1 Start with `an_overwriting_move_keeps_the_notes_versions`.

## 5. Details

- [x] 5.1 Start with the web tests `lists every version of a note` and `restores a chosen version`. Extend the history section, load it lazily, measure the bundle, update the guides.

## 6. Review findings: who pays

- [x] 6.1 Start with `keep_charges_the_actor_and_grants_no_claim` and `an_editor_fills_only_their_own_storage`. Charge the writer for what they displace, without a claim.

## 7. Review findings: who sees a version

- [x] 7.1 Start with `a_version_stays_with_the_shared_folder_it_was_saved_in`, `hidden_versions_leave_no_trace_on_a_renamed_note` and `versions_are_shut_to_links_leavers_and_lost_access`. Record the space of each version and decide visibility in one place.

## 8. Review findings: saving by rename and copy

- [x] 8.1 Start with `a_save_by_rename_never_repeats_a_number`, `an_identical_save_by_rename_adds_no_version`, `a_restored_note_keeps_what_it_handed_over_apart` and `a_copy_over_a_note_keeps_its_versions`. Hand the history over on move and copy.
- [x] 8.2 Start with the generator test `only a GET is paged through`. Run `make api-client`.

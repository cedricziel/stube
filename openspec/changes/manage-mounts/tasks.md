# Tasks

One group, one PR, in this order, commit scope `files`. Each task names the failing test that proves it, written first.

## 1. A household admin manages mounted folders in Files

- [x] 1.1 The server says what is wrong with a mount, how many items it holds and what the last scan left out; prove with `tests/mount_loss.rs::an_admin_sees_what_a_scan_found_and_what_is_wrong`, `household_removed_from_allow_list_becomes_unavailable`, `tests/mount_scan.rs::a_full_scan_that_failed_is_reported`, and for denied access `tests/mounts.rs::member_cannot_see_mounts` and `an_admin_of_another_household_does_not_learn_that_a_mount_exists`. Run `make api-client`.
- [x] 1.2 Asking for a scan brings a returned folder back at once; prove with `tests/mount_loss.rs::a_scan_asked_for_brings_a_returned_disk_back_at_once` and `tests/mount_scan.rs::rescan_of_an_unavailable_mount_is_conflict`.
- [x] 1.2a A disk that hangs holds one thread, however often the page, a scan request or the recovery job looks at it; prove with `src/root_look.rs::ten_looks_at_a_hung_disk_start_one`.
- [x] 1.3 The Mounts page attaches, explains, scans and detaches; prove with `web/test/mounts.test.ts`.
- [x] 1.4 The page and its dialogs fit 360 px, and work in Hub's host; prove with `clients/packages/stube_module/web/e2e/files-mounts.test.ts`. Write the guide `docs/files-mounts.md`, with pictures from `guide-pictures.test.ts`.

## 2. A server admin chooses households in Admin

Requires: manage-mounts group 1 ("A household admin manages mounted folders in Files").

- [x] 2.1 A server admin sees the households by name; prove with `stube-identity` `tests/api_households.rs::a_server_admin_sees_every_household_by_name_and_nothing_else` and `only_a_server_admin_sees_the_households`. Run `make api-client`.
- [x] 2.2 Admin → Storage lists the server's folders with their path and the households that may use each, for a server admin only; prove with `web/system/test/admin/mounts.test.ts` (server admin, household admin, refused step-up, axe). Picture it in `docs/files-mounts.md` from `web/system/test/browser/guide-pictures.test.ts`.

## 3. The assistant manages mounted folders

Requires: manage-mounts group 1 ("A household admin manages mounted folders in Files").

- [x] 3.1 The tools for list, attach, scan and detach give the REST result and refuse the same people; prove with `stube` `tests/files_mount_tools.rs` through the real server.
- [x] 3.2 `src/mount_tools.rs` documents the `ParityExemption` of the server admin's routes and of a scan that confirms something. The type names a tool, so it cannot record a route.

## 4. A server admin adds and removes folders in the app

Requires: manage-mounts group 2 ("A server admin chooses households in Admin") and files group 24 ("External mounts: safe opener")

Each task is one PR, in this order. No folder can be picked in an app before 4.1 and 4.2 are merged.

- [x] 4.1 The core tells a module whether an opened folder overlaps the server's own; prove with `stube/src/server_folders.rs` (`the_folder_itself_one_above_and_one_inside_overlap`, `a_protected_folder_bound_to_a_second_place_overlaps`, `a_folder_swapped_after_it_was_opened_is_judged_as_what_was_opened`, `the_files_the_settings_were_read_from_are_the_servers_own`, `what_cannot_be_told_overlaps`) and `stube-sdk` `ctx::tests::a_folder_overlaps_while_nobody_can_tell`.
- [x] 4.2 The scan walks with the opener, and a mount that overlaps the server's own folders is unavailable with a warning, while the server starts; prove with `scan::tests` (`a_folder_swapped_for_a_link_during_a_scan_lists_nothing_outside`, `a_root_swapped_during_a_scan_is_not_left`), `a_folder_that_overlaps_the_servers_own_stays_unavailable`, `a_folder_that_overlaps_the_servers_own_is_not_opened`, `a_household_withdrawn_during_a_scan_gets_nothing_more` and `a_mount_that_overlaps_the_servers_own_folders_does_not_stop_the_start`.
- [x] 4.3 The core keeps `instance_audit` for server admins only, and instance settings take `If-Match`; prove that a household owner and admin get 403, that the server's role cannot change an entry, that an entry outlives its account, that a failed change leaves no entry, and that an old version answers 412.
- [x] 4.4 A server admin adds, renames and removes folders over the API; prove each refusal (absolute path, `..`, hidden folder, link, other filesystem, top folder itself, server's own folder also when bound inside a top folder, limits), the denied callers, a folder swapped for a link between adding and opening, the audit entries, and that a newer restore makes the folder unavailable until it is confirmed.
- [x] 4.5 Admin → Storage adds, renames, confirms and removes folders, with the guide and its picture; prove with `web/system/test/admin/mounts.test.ts`.
- [x] 4.6 A disk that gives no answer does not stop the server from starting; prove with `src/config.rs::a_disk_that_gives_no_answer_only_warns` and `tests/mounts_admin.rs::a_disk_that_gave_no_answer_at_startup_says_so`.

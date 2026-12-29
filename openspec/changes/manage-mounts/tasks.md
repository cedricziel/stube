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

- [ ] 3.1 The tools for list, attach, scan and detach give the REST result and refuse the same people; prove with parity cases through the real server.
- [ ] 3.2 The server admin's routes carry a documented `ParityExemption`; prove with the parity check at startup.

## 4. Adding and removing a folder from the app is designed

- [ ] 4.1 Amend the proposal, design and specs, and have them reviewed for security before anything is built.

# Tasks

One group is one PR. Start each task with the failing test it names. Record results from simulators and from real devices separately in #3437.

## 1. What a member may change

- [x] 1.1 Add `can_edit` to the space listing. Prove with `a_space_says_whether_the_caller_may_change_it` in `server/crates/stube-files/tests/spaces.rs`.

This lets every client show a viewer's space as read-only.

## 2. Uploading without wider rights

- [x] 2.1 Add the scope `core:upload`, included in `core:write`, and ask for it on the upload, blob check and attach routes. Prove with `write_access_to_the_core_includes_uploading_and_not_the_reverse` in `stube-sdk`, `create_needs_only_the_upload_scope_beside_its_own` in `server/crates/stube-files/tests/uploads.rs` and `the_upload_scope_opens_uploads_and_nothing_else` in `server/crates/stube/tests/blobs.rs`.

This unblocks a sign-in that can save files and nothing else.

## 3. The sign-in on the server

Requires group 2, and group 1 "A sign-in for the Watch on the server" of `hub-watch-direct-connection`.

- [x] 3.1 Preregister `stube-files-provider` and turn the Watch's code into one function with a client and a scope list. Prove with failing tests in `server/crates/stube-identity/tests/files_provider_sign_in.rs`: `it_cannot_start_a_request`, `it_gets_only_files_and_uploads` and `a_hub_that_only_reads_gives_only_reading`. The Watch's tests stay green unchanged.
- [x] 3.2 Add `POST /api/v1/me/files-provider-sign-ins`. Prove with failing tests in the same file: `only_hub_starts_a_sign_in`, `a_code_works_once`, `a_code_of_the_watch_is_refused`, `signing_out_of_hub_ends_it`, `ending_it_keeps_hub`, `a_new_one_replaces_the_last` and `nobody_ends_that_of_another_member`.
- [x] 3.3 Run `make api-client` and add the flow to the `verify` skill. The server names the sign-in in one language, as it names every other one.

The sign-in can be created, listed and ended.

## 4. The shared Swift package reads

- [x] 4.1 Generate the read operations the package needs into `StubeAPI`, including `POST /nodes/stat`. Prove with a failing test in `clients/tools/stube_api_gen/test/swift_test.dart`.
- [x] 4.2 Add `clients/swift/StubeFiles` with items, listings and changes. Prove with failing Swift tests: `spacesAreTheTopLevel`, `viewerItemsAreReadOnly`, `mountedFilesAreLeftOut`, `pagesUntilTheEnd`, `changesSpanSpaces`, `lostSpaceIsDeleted`, `expiredStateListsAgain`, `deniedNodeDisappears`, `aFileMovedToAnotherSpaceStays`, `aTokenStaysShortWithManySpaces` and `aDownloadNeverMixesVersions`.
- [x] 4.3 Redeem, store and renew the sign-in. Prove with failing Swift tests: `redeemsOnce`, `oneRenewalAtATime`, `storesBeforeUse` and `endedSignInStopsAsking`.
- [x] 4.4 Run the package's tests in CI for changed paths, on Linux where the types allow it.

This unblocks both extensions.

## 5. Browse and open on iPhone and iPad

Requires groups 3 and 4.

- [ ] 5.1 Add the extension target, its Keychain group and the principal class with listing and whole-file downloads. Prove with the failing test `opensThroughTheSystem`, which reads a file through the registered place on a simulator. Check on a real device that read-only items appear.
- [x] 5.2 Add **Show in Files** to Hub's settings, in English and German, with its states: off, connecting, on, server needs an update, ended. Prove with failing widget tests in `clients/apps/general/test/files_place_test.dart`, including sign-out and household switch.
- [x] 5.2a Keep the place while Hub holds its account. Prove with failing tests `signing in again keeps the entry, cancelled or done` and `asking for another address keeps the entry` in `clients/apps/general/test/files_entry_test.dart`, with one test there for each way it goes.
- [x] 5.3 End access without losing a draft. Prove with failing Swift tests `removesThePlaceWhenNothingWaits` and `keepsThePlaceWhileADraftWaits`.
- [x] 5.4 Add the extension to the signing lanes and their entitlement checks. Prove with failing tests for `signed_entitlements.rb`. The owner creates the identifiers and profiles.
- [x] 5.4a Give the iOS extension the app group that the App Store asks for, then turn its switch on. Prove with a failing test in `test_fastlane_config.py` that `Info.plist` and the entitlements name the same group, and with an upload that Apple accepts. The owner registers the group and renews the profile.
- [ ] 5.5 Attach a document from a shared space to a mail on a real iPhone, end the sign-in on the web, and record both in #3437. Write the guide.

A member attaches a Stube document to a mail without opening Hub.

## 6. Finder on the Mac

Requires group 5.

- [x] 6.1 Add the macOS extension target with the same package. Prove by building it and running the package's tests for macOS.
- [x] 6.2 Add **Show in Finder** to Hub, with the state for a place that is turned off in System Settings. Prove with failing widget tests `showsTheWayToSystemSettings` and `turnsOffWithoutAServer`.
- [x] 6.3 Keep unsent drafts when the place is removed, and name their folder. Prove with the failing test `namesTheFolderOfUnsentDrafts`.
- [ ] 6.3a Put the extension into the signed Mac build, with Hub's own Keychain group first. Prove with failing tests for `verify_mac.py` and `test_fastlane_config.py`, then update an installed Hub and see that it stays signed in. The owner creates the Mac profile. Remove the place with nothing waiting, with an edit waiting and right after a save, and note each time what the kept folder holds and whether Hub can open it after a restart.
- [x] 6.3b Let the system look for changes of other people while Hub runs. Prove with the failing tests `onlyASignedInPlaceLooksForChanges` and `looks_for_changes_while_hub_is_open`.
- [ ] 6.4 Open a document from Finder on a real Mac and record it. Extend the guide.

A member opens shared documents from Finder.

## 7. Save

Requires group 5.

- [x] 7.1 Generate `POST`, `PUT`, `PATCH` and `DELETE` for the Files operations into `StubeAPI`, sharing the work of group 2 of `hub-watch-direct-connection`. Prove with failing tests in `swift_test.dart`.
- [x] 7.2 Upload in resumable parts and create or replace the file. Prove with failing Swift tests: `resumesAfterADrop`, `lostReplyAddsOneVersion`, `takenNameLeavesTheOtherFileAlone`, `equalBytesAreAdopted` and `helperFilesStayLocal`.
- [ ] 7.3 Keep both drafts. First prove on a device that the system reports a waiting edit as pending, because the place is only kept while it does; in the simulator an overwritten read-only file was not reported. The simulator does report a saved edit (iOS 27.2). Measure on the device how long that takes while it is busy; if eight seconds are not ample, ask `waitForChanges(below:)` first, and prove that it answers after the sign-in ended. Prove with failing Swift tests: `staleDraftIsSavedBeside`, `refusedDraftIsKept` and `conflictTwiceMakesTwoCopies`.
- [x] 7.4 Rename, move, create folders and trash. Prove with failing Swift tests: `renameKeepsTheItem`, `lostRenameShowsTheServersName`, `trashNeverDeletes` and `spacesCannotBeChanged`.
- [ ] 7.5 Run the proof from the proposal against a throwaway server with two members, then on a real Mac, and record both.

Two members change the same document, and both drafts exist.

## 8. Previews, keep downloaded and the trash

Requires group 7.

- [x] 8.1 Show previews. Prove with failing Swift tests: `previewsComeFromTheServer` and `noPreviewIsNoError`.
- [x] 8.2 Show the trash and restore from it. Prove with failing Swift tests: `trashShowsWhatTheServerHolds`, `restoreReturnsToItsFolder` and `aRepeatedDeletionStaysInTheTrash`.
- [x] 8.3 Offer **Keep Downloaded** and **Stop Keeping Downloaded** in Finder's context menu. Prove with the failing Swift tests `keptFolderDownloadsItsFiles` and `aKeptFileIsToldOnceAlsoAfterARestart`, and with `test_finder_gets_its_own_menu_entries`.
- [ ] 8.3a Keep a folder on a real Mac, go offline and open every file in it, also one that somebody added later. Restart the Mac, then stop keeping it. Check that Finder shows no second entry of its own. Record it in #3437.
- [x] 8.4 Store anchors and kept items also for an identifier longer than a file name may be, and never let an expired anchor repeat without end. Build 11 stored neither on a real Mac and asked the server 14 times a second. Prove with failing Swift tests: `aPlaceWithLongIDsRemembersWhereItWas`, `aPlaceWithLongIDsRemembersWhatItKeeps` and `anAnchorOnlyExpiresWhenThereIsANewOne`.

A member prepares a folder for a flight.

## 9. Large files, search and Open in Hub

Requires group 7.

- [ ] 9.1 Read parts of a file on the Mac. Prove with failing Swift tests: `readsOnlyThePartAskedFor` and `changedFileStartsAgain`.
- [ ] 9.2 Search the place on macOS 26 and later. Prove with failing Swift tests: `searchMatchesTheApi` and `searchShowsNothingHidden`.
- [x] 9.3 Add **Open in Hub** to Finder's context menu. Prove with the failing tests `aFileOpensInHubByItsAddress` and `test_finder_gets_its_own_menu_entries`; `a_link_for_another_household_object_is_not_found` in `scheme_link_test.dart` covers a file that is gone.
- [ ] 9.3a Use **Open in Hub** on a real Mac, with Hub closed and open, and in German. Record it in #3437.
- [x] 9.3b Let a link open Files again when its page could not open before, such as right after Hub started. Prove with the failing test `a_link_opens_files_again_after_it_could_not_open` in `scheme_link_test.dart`.

A member finds a file in Finder and opens its versions in Hub.

## Workflow follow-up

- Decide about **Offline folder** after a week of use on two real Macs, in #1824.
- Folders shared one by one and Android are separate changes under #3437.
- Run the focused checks and the `verify` skill before every PR, and pass every applicable required CI check.

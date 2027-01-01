# Tasks

One group is one pull request, at most about 500 changed lines with its tests, without
generated files. In each task the named tests come first and fail. Each group runs its focused
checks and the `verify` skill, and passes every applicable required CI check. A group that
changes the API runs `make api-client`. New server tests are in
`server/crates/stube/tests/contacts_kept.rs` and `calendar_kept.rs`, unless another place is
named. Groups 2 to 5 reach `main` in order, and group 3 not before group 2: no write without a
condition replaces anything before the version is kept. Groups 3 and 4 are one stack and are
merged in one go, because a person must be able to get a replaced version back without the API.

## 1. A contact added in Thunderbird is in Stube

About 300 lines. Overwrites nothing and needs no migration.

- [x] 1.1 Start with `thunderbird_adds_a_contact` in `tests/contacts.rs`, with the recorded 4.0 card under synthetic names, and `a_converted_card_has_no_etag`. Create without a condition, and convert 4.0 only there.
- [x] 1.2 Start with `two_creations_at_once_keep_one`, `an_existing_card_still_needs_a_condition`, `same_uid_elsewhere_stays_refused`, `conditional_writes_answer_as_before` (each condition with 3.0 and 4.0) and `creating_without_a_condition_is_denied_like_with_one`.
- [x] 1.3 Amend `shared-address-book`. Change the warning in `docs/household-contacts.md`: new contacts arrive, changes and deletions do not.

## 2. Deleted contacts are kept

Two pull requests, about 450 lines each. An assistant or a script can bring a deleted contact back.

- [x] 2.1 Start with the Tasks tests of `deletion_seen_by`, which pass unchanged, and `the_owner_and_viewers_are_stored`, `access_that_ended_hides_older_deletions`, `who_left_finds_nothing_older`, `a_later_owner_sees_only_what_they_saw`, `an_unknown_or_deleted_collection_is_refused` and `a_default_collection_stores_nobody` in `stube-sdk`. Move the handlers to `collections::added`, raise the contract's minor version, run `make semver` and update the `stube-module` skill.
- [x] 2.2 Start with `every_way_to_delete_is_kept`, `a_move_is_not_a_deletion`, `who_saw_it_is_stored`, `limits_drop_the_oldest`, `purge_passes_over_locked_rows`, `kept_contacts_are_nowhere_else` (search, sync, export, resolve, birthdays, log), `kept_contacts_end_after_30_days` and `kept_contacts_go_with_book_account_and_household`. Add migration 0008, keeping and the daily job.
- [x] 2.3 Start with "says that a deleted contact can come back for 30 days" on web and in Hub. Say it in the question before deleting, in English, German and formal German, and in the contacts guide. It is in the pull request of 2.4, which is merged together with that of 2.2.
- [x] 2.4 Start with `deletions_parity`, `deletions_are_denied`, `nobody_in_the_list_means_nobody` (an empty `seen_by`, over REST and MCP), `a_phone_that_moves_did_not_delete`, `earlier_versions_of_one_contact_are_limited`, `deleted_before_the_share_stays_unknown`, `restored_contact_is_on_every_surface`, `restoring_keeps_the_current_version`, `an_older_version_can_be_found_and_the_last_one_stays`, `restoring_into_a_full_book`, `repeated_restore`, `restoring_always_asks` and `old_version_stays_apart_from_a_moved_contact`: after a contact with a kept version moves from Household to Private, others see at most what they saw before, nothing of the new place or of later changes, and restoring in Household leaves the private contact alone. Add the two routes and tools.

## 3. Thunderbird changes and deletes contacts

About 350 lines. Closes the loss of A in #3681 together with group 4.

- [x] 3.1 Start with `thunderbird_changes_a_contact`, which sends the recorded 3.0 edit and compares every line, `unknown_lines_survive_a_4_0_edit`, `old_offline_edit_keeps_the_newer_version`, `same_edit_twice_keeps_one`, `semicolon_in_a_note_stays`, also with an escaped semicolon in a name and an address and a comma in the note, where the parts of `N` and `ADR` stay the same parts, `delete_without_a_condition`, `delete_of_nothing_is_404`, `write_only_caller_learns_nothing` and `an_edit_at_the_same_time`. Accept both, and amend `shared-address-book` and `member-address-books`.

## 4. Recently deleted contacts on web and in Hub

About 400 lines. A person finds and restores what Thunderbird replaced. Groups 3 and 4 are merged together.

- [x] 4.1 Start with "restores a deleted contact", "says which version a row is", "asks before it replaces the current version", "says when it is too late" and "offers nothing where you can only see", on web at 360 pixels with an axe check, and the Hub test that opens the page. Add **Recently deleted** to the menu of each book, in English, German and formal German.
- [x] 4.2 Update the contacts guide, with pictures at desktop and phone width and their command. Remove the warning.
- [x] 4.3 Repeat the Thunderbird check of 1 January 2027 on the same set-up: add, change, delete, online and offline, and a note with a semicolon. Record the result and its limits in #2635 and update the contacts row.

## 5. The same for events

Four pull requests, about 450 lines each.

- [x] 5.1 Start with the tests of 2.2 to 2.4 for events, `a_series_comes_back_with_its_changed_days`, `some_days_of_a_series_are_an_edit`, `a_subscription_keeps_nothing` and `restored_event_rings_once`. Add the migration, keeping, routes and tools.
- [x] 5.2 Start with `submit_my_changes_anyway`, `same_event_twice_keeps_one`, `event_delete_without_a_condition`, `subscribed_event_stays_read_only` and `conditional_event_writes_answer_as_before`. Accept both, and amend `member-calendars` and `household-calendar`.
- [x] 5.2a Start with `changed_after_it_was_deleted` for events and contacts. List a deleted version as an earlier one when the event or contact is there again.
- [x] 5.2b Start with `semicolon_stays_after_a_deletion`, `real_backslash_stays_in_a_new_contact` and `unseen_deletion_changes_nothing`. Compare a contact that is added again with its last deleted version (decision 3).
- [ ] 5.3 Start with the screen tests of 4.1 for events. Add **Recently deleted** to the menu of each calendar that can be changed, and update the calendar guide with pictures. Repeat the Thunderbird check for "Submit my changes anyway" and update the events row in #2635. Close #3681 when its list is done.

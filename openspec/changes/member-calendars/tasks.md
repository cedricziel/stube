# Tasks

One group is one pull request, at most about 500 changed lines with its tests. Sizes
are estimates without generated files. Each group runs its focused checks and the
`verify` skill, and passes every applicable required CI check. A group that changes
the API runs `make api-client`.

## 1. Accept ordinary events from a phone

About 480 lines. A member's phone appointments arrive and stay unchanged.

- [x] 1.1 Start with `finds_each_logical_line_and_its_bytes` and `folds_without_splitting_a_character`. Add the helper crate `stube-content-lines`.
- [x] 1.2 Start with `keeps_ordinary_events_byte_for_byte`, over synthetic samples in the shape of common clients (one-off, all-day, yearly, monthly by weekday, changed and left-out days, alarms, unknown properties, a zone defined in the file), and `refuses_two_uids_methods_and_tasks`. Rewrite `stube-ical` on `calcard-next`, pinned exactly, and drop `chrono`. Check `cargo deny`.
- [x] 1.3 Start with `bounds_size_nesting_and_parts`. Enforce the limits of design decision 6.
- [x] 1.4 Start with `phone_saves_a_one_off_event` and `guest_cannot_save_any_event` through the gateway, and the web test "shows events that do not repeat weekly". The current list must keep working with the new events.

## 2. Delete an event

About 380 lines. People can remove what they no longer need, on the phone too.

- [x] 2.1 Start with `phone_deletes_with_the_current_etag` and `stale_or_denied_delete_keeps_the_event`. Add `DELETE` to CalDAV.
- [x] 2.2 Start with `delete_event_parity` and `retried_delete_answers_once`. Add REST and `calendar_delete_event` for a whole event.
- [x] 2.3 Start with "asks before deleting and restores the list on failure". Add Delete to the web list.

## 3. Work out the days of an event

About 420 lines. Unblocks the month view of group 5.

- [x] 3.1 Start with `days_match_the_independent_reader` over the samples of group 1, with their expected days written by a script beside `docs/calendar/test_pickup.py`. Expand a range in `stube-ical`.
- [x] 3.2 Start with `refuses_to_expand_a_rule_with_too_many_steps` and `stops_after_the_time_or_byte_budget`. Add the guard of design decision 8.

## 4. Ask for a time range

About 480 lines. A person or assistant can ask what happens this week.

- [x] 4.1 Start with `existing_events_are_found_before_they_are_indexed`. Add the range columns, fill them on write and in a daily job.
- [x] 4.2 Start with `occurrences_parity`, `guest_gets_no_occurrences` and `hostile_event_does_not_hide_the_others`. Add `GET /occurrences` and `calendar_list_occurrences`.
- [x] 4.3 Start with `phone_asks_for_a_time_range` and `unknown_filter_is_refused`. Support `time-range` in `calendar-query`, and raise the request limit to 64 KiB and 200 paths.

## 5. See the month

About 490 lines. Calendar looks like a calendar on web and in Hub.

- [x] 5.1 Start with "marks today and lists its events", "moves by month and back to Today" and "clears the month on denial". Replace the list with the month view. Keep the month grid local to Calendar, as its first use.
- [x] 5.2 Start with "arrow keys move between days" and "fits 360 pixels", with an axe check. Extend `clients/packages/stube_module/web/e2e/calendar.test.ts` for Hub.
- [x] 5.3 Update the Calendar section of the `stube-ui` skill and the guide in `docs/calendar`, with a refreshed picture from synthetic data.

## 6. Create an event from fields

About 500 lines. An assistant can add any appointment. Unblocks the form of group 8.

- [x] 6.1 Start with `writes_a_zone_that_other_programs_agree_with` for zones with a yearly rule, without a clock change and with irregular changes.
- [x] 6.2 Start with `create_event_parity`, `create_needs_a_calendar`, `guest_cannot_create` and `create_retry_after_revocation`. Add the `calendars` table with the shared calendar only, its authorization type, `GET /calendars`, `POST /events` and their tools. `GET /occurrences` gains `calendar`.

## 7. Change one day or the series

About 490 lines. Unblocks editing in group 9.

- [x] 7.1 Start with `change_keeps_every_other_line`, `moves_one_day` and `deletes_one_day_that_was_moved`. Edit the content lines in `stube-ical`.
- [x] 7.2 Start with `update_event_parity`, `changed_days_need_consent`, `stale_change_keeps_newer_event` and `foreign_household_event_is_not_found`. Add `PATCH`, `recurrence_id` on `DELETE`, and `calendar_update_event`.

## 8. Add an event with a real form

About 480 lines. A person can add any appointment without a phone.

- [x] 8.1 Start with the shared component test "offers a time picker". Add `type="time"` to `TextField` in `@stube/ui` and both component lists.
- [x] 8.2 Start with "starts on the chosen day without a repeat", "all day hides the times", "saves every repeat the server offers" and "retries the same save". Build the form on group 6, naming the shared audience until group 13 adds the choice. Remove the old form.

## 9. Change and delete from the form

About 420 lines. A person can correct any event on web and in Hub.

- [x] 9.1 Start with "asks for this day or the whole series", "keeps a repeat it cannot show", "says how many changed days would be lost" and "shows the newer version after a conflict".
- [x] 9.2 Start with the Hub test "changes one day inside Hub". Remove `ical.js` and update the guide.

## 10. A private calendar for each member

About 500 lines. A member can keep an event that nobody else can find, over REST and MCP.

- [x] 10.1 Start with `owner_and_admin_find_no_private_event`, which tries every route, tool, CalDAV address, list, export and error text, and `shared_uid_is_free_in_a_private_calendar`. Add the private calendar, `calendar_id` on events and `collections.rs`, and take every query through it.
- [x] 10.2 Start with `existing_events_stay_shared_with_their_etags`, `two_first_requests_make_one_calendar`, `first_open_makes_calendars_for_every_member_at_once` and `audit_is_unchanged_when_a_member_starts_using_calendar`. Subscribe to `membership.created` for people who join later, and to `membership.updated` for guests who become members.
- [x] 10.3 Start with `private_write_leaves_no_event_activity_or_search_document`, `household_export_leaves_private_out_with_a_fixed_note` and `account_export_holds_only_my_private_events`.
- [x] 10.4 Start with `put_creates_only_in_a_named_calendar`. Require `calendar` when `PUT` and `calendar_put_event` create.
- [x] 10.5 Update the `stube-module` skill with the private and shared pattern.

## 11. Keep the private calendar safe when someone leaves

About 380 lines. Ships in the same release as group 10.

- [x] 11.1 Start with `removed_member_and_owner_get_nothing`, `returning_member_finds_their_events`, `private_calendar_is_deleted_after_30_days` and `deleted_account_leaves_no_private_event`. Add the subscriber and the daily job.
- [x] 11.2 Start with `guest_keeps_their_private_calendar_only` over REST, MCP and CalDAV.

## 12. Both calendars on the phone

About 320 lines. A private appointment made on the phone stays private.

- [x] 12.1 Start with `phone_finds_both_calendars`, `same_address_shows_each_member_their_own` and `household_calendar_keeps_its_address`. Add `/dav/calendar/private/`.
- [x] 12.2 Update the setup steps, including phones that need the account added again.

## 13. Choose and change the calendar of an event

About 490 lines. A person decides who sees an event, and can change their mind.

- [x] 13.1 Start with `move_event_parity`, `moved_event_has_no_old_id`, `move_into_a_foreign_calendar_is_not_found` and `retried_move_makes_one_event`. Add the route and the tool with `always_confirm`, with `mcp_confirm` coverage.
- [x] 13.2 Start with "starts in Private and names the audience", "shows or hides each calendar" and "says who gains and who loses sight on a move". Add the choice to the form and the month view, with the sentence about who runs the server.

## 14. Read a complete export file

About 490 lines. Unblocks the import screen; an assistant can already import small files.

- [x] 14.1 Start with `splits_an_export_into_events_with_their_zones`, `reports_what_is_left_out_and_why` and `event_without_uid_is_imported_once`.
- [x] 14.2 Start with `import_parity`, `dry_run_stores_nothing`, `import_is_all_or_nothing`, `foreign_calendar_is_refused_before_reading`, `private_events_need_consent_in_shared` and `standing_approval_cannot_import`. Add the route and the tool with `always_confirm`, with `mcp_confirm` coverage.

## 15. Import with a preview

About 420 lines. A person moves their calendar in without help.

- [x] 15.1 Start with "shows counts and reasons before importing", "asks what to do with different events" and "retries the same import". Allow Calendar's file choice in Hub on Android, with a test in `clients/apps/general`.
- [x] 15.2 Write the guide for moving a calendar in, and check it with a synthetic export of 5,000 events.

## 16. Save a calendar as one file

About 430 lines. A person can leave with everything.

- [x] 16.1 Start with `one_file_round_trips_every_event`, `two_zones_with_one_name_keep_their_times` and `foreign_calendar_cannot_be_saved`. Add the export route with its `ParityExemption` and the `ObjectResolver`.
- [x] 16.2 Start with "saves the calendar" on web and `saves_a_calendar_file` in `object_saver_test.dart` for Hub.

## 16a. Do not list a calendar that is as it was

About 250 lines, for calendars and address books. A phone that reads `getctag` gets a few hundred bytes instead of the full list.

- [x] 16a.1 Start with `the_tag_of_a_calendar_follows_every_change` and `the_tag_of_a_book_follows_every_change`.

## 17. Refresh a large calendar quickly

About 450 lines. A phone with an imported calendar refreshes without loading the full list.

- [ ] 17.1 Start with `sync_names_only_what_changed`, `moved_event_is_removed_for_others` and `old_token_after_an_access_change_lists_again`. Record changes, keep removed names for 30 days and add `sync-collection`.

## 18. Show that a person can switch

About 150 lines of guide and results.

- [ ] 18.1 Follow the [checklist](https://github.com/cedricziel/stube/issues/1829#issuecomment-8200630367) of the device trial. With synthetic data on two phones, web and Hub: import, add, change one day, keep one event private, remove a member, export and open the file in another program. Record versions and results in #1829. Turn Calendar on by default only when this passes.
- [ ] 18.2 Run `make check`, the `verify` skill and applicable CI.

## 19. This and all following days

About 1,700 lines in four layers. A weekly class moves to another time from March on, and the weeks before stay ([#2653](https://github.com/cedricziel/stube/issues/2653), decision 9a).

- [x] 19.1 Start with `the_two_parts_have_every_day_once`, `the_number_of_times_is_shared_out`, `the_first_day_means_all_days` and `a_series_changed_from_a_day_on_elsewhere_stays`. Split a series without changed days in `stube-ical`.
- [x] 19.2 Start with `days_changed_later_go_along`, `days_changed_before_stay`, `a_day_that_was_changed_goes_on_as_the_series` and `another_time_says_how_many_days_it_loses`. Give each changed, left-out and added day to its part.
- [x] 19.3 Start with the denied cases: `nobody_else_splits_a_private_series`, `a_private_series_goes_on_in_private`, `a_caller_who_may_not_read_learns_nothing` and `a_retry_makes_one_new_event_and_shows_it_only_with_access`. Then `two_people_split_one_series_once`, `a_limit_keeps_the_series_whole`, `a_series_goes_on_the_same_through_rest_and_mcp`, `a_phone_with_an_old_tag_gets_both_parts`, `the_question_names_the_day` and `a_new_series_that_rings_for_others_always_asks`. Run `make api-client`.
- [x] 19.4 Start with "offers the following days, but not on the first day", "changes this and all following days", "goes back from the question with what was typed" and "the choice of days works with the keyboard and fits a phone". Add the choice to the menus and the form, and to the guide.

## Spec amendments

- "This and all following days" was a non-goal. People who come from another calendar expect it, so it is group 19 and a requirement of its own.
- `GET /occurrences` and `calendar_list_occurrences` also say with `first` which day starts a series. A client needs it to leave out "This and all following days" there without reading the whole event.

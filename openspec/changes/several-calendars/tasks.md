# Tasks

One group is one pull request, at most about 500 changed lines with its tests. Sizes are
estimates without generated files. Each group runs its focused checks and the `verify`
skill, and passes every applicable required CI check. A group that changes the API runs
`make api-client` and updates the generated Dart client.

The import pull requests of `member-calendars` (groups 14 to 16) are merged first. Groups
1 to 3 ship in one release, so that no calendar can be made whose owner cannot leave
cleanly. Groups 8 to 11 ship in one release, so that sharing, its screens and the phone
agree and nobody loses a shared calendar when its owner leaves.

Groups 8 to 11 are built in this order. The type gets its share roles in the fifth step, and
the fifth and sixth are merged together. Until then the core refuses every share, and the
tests write the access themselves.

1. 11.1 and 8.4: a shared calendar outlives its owner, and the export of a guest.
2. 8.1, 10.1, and the audience in 9.3: see or change.
3. 8.2: the end of a share, deletion and restore.
4. 8.3: the tools of the core.
5. 8.5, group 9 and 11.4: the panel, the screens and the guide.
6. 11.2, 11.3 and 11.5: take over, and the export of the household.

## 1. Add a calendar

Three pull requests, about 1,000 lines without tests and generated files, 2,300 with them:
the table and the view (about 25, 220 with tests), reading any number of calendars (about
430, 550 with tests) and adding one (about 480, 1,450 with tests). The tests that try every
way in for an owner, an admin and a member take most of it. A person or an assistant can add "Club" and put events in it that nobody
else finds.

- [x] 1.1 Start with `default_calendars_ignore_added_ones` and `existing_events_keep_calendar_and_etag`. Add the migration, the view, and hand the view to `Collections`.
- [x] 1.2 Start with `query_without_the_calendar_shows_too_little`. Add the type `calendar/added` without share roles, its resolver, `added.rs`, name, colour and number of events in the list, and take `Store` from two places to any number.
- [x] 1.3 Start with `owner_finds_no_added_calendar` and the same for an admin and a member, which try every route, tool, CalDAV address and error text, and `create_calendar_parity`, `retried_creation_makes_one_calendar`, `guest_adds_no_calendar`, `twenty_first_calendar_is_refused` and `misleading_names_are_refused`. Add `POST` and `PATCH /calendars`, their tools.
- [x] 1.4 Start with `import_move_and_export_reach_an_added_calendar` and `added_calendar_leaves_no_name_in_audit_events_or_logs`.

## 2. See calendars by name and colour

Four pull requests, about 850 lines without generated token files: the colours (30 and
the token files), every calendar in the screens (370), adding one (490) and Hub with the
guide (130). A person adds a calendar on web and in Hub and tells its events apart.

- [x] 2.1 Start with the contrast pairs in `make tokens-check`. Add the eight colours to `design/tokens`.
- [x] 2.2 Start with "adds a calendar that only you see", "renames it and changes its colour" and "says which field is wrong". Add **New calendar** and the menu of a calendar.
- [x] 2.3 Start with "offers every calendar in the form, the import and the move" and "names the calendar of each event without colour". Replace `kind` by the calendar in all screens, and keep the lock for Private.
- [x] 2.4 Start with `saves_an_added_calendar` in `object_saver_test.dart`. Let Hub save the new object type. Update the guide with a picture from synthetic data, and with what the audit shows.

## 3. Delete, restore and leave

About 1,900 lines in three pull requests, about half of them tests. A person can undo a deletion, and what only they saw is kept and removed
like Private.

- [x] 3.1 Start with `deleted_calendar_is_unknown_everywhere`, `restored_calendar_keeps_ids_and_etags`, `only_the_owner_deletes_or_restores`, `delete_calendar_parity`, `retried_deletion_answers_once` and `standing_approval_cannot_delete_a_calendar`. Add `DELETE`, `restore`, `deleted=true` and the tools.
- [x] 3.2 Start with `calendar_is_gone_after_30_days`, `returning_owner_finds_added_calendars`, `deleted_account_leaves_no_added_calendar` and `added_calendars_wait_for_a_guest`. Extend the subscriber and the daily job.
- [x] 3.3 Start with `account_export_holds_my_added_calendars`, also for a guest. Nobody else can view an added calendar yet. Group 8 adds the rule for shared ones.
- [x] 3.4 Start with the tests of the dialogs for leaving a household, removing a member and deleting an account, each "says that calendars only … can see are deleted", in `web/system` and in Hub. Add the sentences of design decision 7 for calendars that nobody else sees, without a name or a number.
- [x] 3.5 Start with "says how many events go and that they can come back" and "restores a calendar". Add the question and **Deleted calendars** to the screens.

## 4. Added calendars on the phone

About 810 lines in two pull requests, half of them tests. "Club" is on the phone with its name and colour.

- [x] 4.1 Start with `phone_finds_added_calendars_with_name_and_colour`, `default_addresses_and_etags_are_unchanged` and `foreign_deleted_and_unknown_addresses_answer_alike`. Add the addresses, `calendar-color` and `current-user-privilege-set`.
- [x] 4.2 Start with `phone_colour_becomes_the_nearest_own_colour`, `phone_cannot_rename_a_calendar` and `mkcalendar_is_refused`. Add `PROPPATCH` and the table `calendar_display` with the own colour. Group 5 adds hiding.
- [x] 4.3 Update the setup steps with what a phone can and cannot change.

## 5. Keep what a person hides

About 330 lines. An assistant or the API can hide a calendar for one person. Unblocks the
list of group 6.

- [x] 5.1 Start with `display_parity`, `own_choice_is_invisible_to_others`, `hidden_events_do_not_use_up_the_answer` and `display_of_a_foreign_calendar_is_not_found`. Add `PATCH /calendars/{id}/display`, its tool, and `shown` on `GET /occurrences` and its tool.
- [x] 5.2 Start with `choices_go_with_the_account` and `choices_end_with_the_access`: the row of a hidden calendar goes with the private calendar, as the own colour does, and both go when the person loses the calendar.

- [x] 5.3 Start with "keeps a hidden calendar hidden after a reload", "a choice that fails is put back", "shows only the calendar that was saved to", "a link shows its event and leaves the choice as it is" and "an older server is asked for nothing that it does not know". Keep the choice of today's list, and say in the guide that phones still show a hidden calendar.

## 6. The list at the side

About 460 lines. A person switches calendars on and off, and it stays so.

- [x] 6.1 Start with the shared component test "shows a colour and keeps the tick readable". Add `swatch` to `Checkbox` in `@stube/ui` and to the `ui-components` skill.
- [x] 6.2 Start with "groups calendars by who sees them" and "drops a calendar that is gone". Build the column, with own colour in the menu. Below 860 pixels it is the panel of group 13, which is built together with this group.
- [x] 6.3 Start with the Hub test "hides a calendar inside Hub". Refresh the guide and its picture.
- [x] 6.4 Start with "goes back to the calendar's own colour": a person who once picked a colour can undo it on the page, and then follows the owner's changes again. The API has it already with a colour of null. The list has to say whether the colour is their own choice.

## 7. See a day by the hour

About 1,150 lines with tests, in two parts: the layout, and the page. A person sees how full a day is.

- [x] 7.1 Start with the pure tests "puts overlapping events in lanes", "splits an event at midnight", "moves 24 hours and more above the hours", "places both hours of the autumn change" and "leaves the missing hour of spring empty". Add the layout functions.
- [x] 7.2 Start with "shows one day with all-day events above", "opens the rest behind +n", "says when events are missing" and "reads as a list in order of time", with an axe check. Build the hour grid with one column, and the choice between Day and Month with `RadioGroup`.
- [x] 7.3 Start with "opens with the last view". Keep it in the browser for each household and account. Until group 12, Month is the first view on a wide screen.

## 8. Share a calendar over the API and through an assistant

About 550 lines, in two pull requests if it grows: 8.4 comes first. A person can let a chosen member or the household see or change a calendar.
The screens follow in group 9.

- [x] 8.1 Start with `chosen_member_sees_and_others_do_not`, `whole_household_without_guests`, `editor_cannot_share_or_rename`, `viewer_cannot_change_an_event` and `private_and_household_cannot_be_shared`. Add `seen_by`, `can_change`, owner and people to the list, and 403 for a write to a "can see" calendar. The questions and the import go by who sees the calendar.
- [x] 8.2 Start with `ended_share_answers_like_an_unknown_calendar`, over REST, MCP and CalDAV in one test, `deleted_calendar_loses_its_shares`, `ended_share_refuses_a_stored_answer` and `share_during_a_deletion_ends_with_it`, with both orders forced by the locks and not by time. Deletion and restore take the household lock first.
- [x] 8.3 Start with `share_question_names_the_person_or_household`, which fails when the number of events, the events marked private or the people who join later are missing or stand after a name, `share_question_without_a_count_says_all_its_events`, `share_question_shows_an_instruction_as_a_name`, `files_share_question_is_unchanged`, byte for byte for a file and a folder, `share_question_tells_an_app_without_the_scope_nothing` and `module_without_an_answer_is_asked_as_before`. Let the core ask the module of an object what a share gives, and let its services take an added calendar and the household. The input of the tools stays closed for calendars, so nobody is asked for a share that the missing roles then refuse. Amend the sharing spec of `authorization`.
- [x] 8.4 Start with `guest_export_leaves_out_a_shared_calendar`: the owner becomes a guest, an editor adds an event, and the account export holds neither the events nor the name, also when it was asked for before. As a member again the owner gets it. Decide when the job reads.
- [x] 8.5 Start with `calendar_share_parity`, `calendar_share_needs_calendar_write`, `album_is_refused_as_before` and `share_moves_the_epoch`. Add the share roles to the type and open the input of the four core tools for an added calendar and the household, in the fifth step above. `editor_cannot_share_or_rename` then expects 403 for a share too.

## 9. Share a calendar on web and in Hub

About 450 lines. A person shares without an assistant and knows who gains what.

- [x] 9.1 Start with the shared component tests "asks before it shares" and "asks before it raises a role". Add `confirmShare` to `SharePanel` and to the `ui-components` skill.
- [x] 9.2 Start with "names who gains sight and how many events", "shares with a chosen person and the household" and "clears the calendar after its share ends". Show a guest who is named as "guest, can't see this now", with a way to end the share. Say in the menu of a calendar of the whole household that hiding is the way out of it. Open the panel from the menu of a calendar.
- [x] 9.3 Start with "shows an event without Save when I can only see it" and "says that the owner can share it with more people" and "offers Rename and Delete only to the owner" and "offers in a context menu only what I can do". All are a must before the roles are on. The context menus (`ItemMenus.svelte`, `item-actions.ts`) follow `can_change` and `owner`: no Move to and no Delete for an event in a calendar that the person can only see, no such calendar as a target of a move, no "New event here" without a calendar that they can change, and Rename and Delete calendar only for the owner. Name the audience in the form, the move and the import.
- [x] 9.4 Update the guide: who can see what, what the audit shows, what happens when someone leaves.

## 10. Shared calendars on the phone

About 220 lines. A chosen person has the calendar on the phone and cannot damage it.

- [x] 10.1 Start with `can_see_calendar_is_read_only_on_the_phone`, `can_change_calendar_lists_its_privileges` and `ended_share_leaves_the_phones_list`. Answer refused writes with `need-privileges`. Add the case to `sync-collection` when group 17 of `member-calendars` is there.

## 11. Shared calendars without their owner

About 430 lines. Others keep a shared calendar when its owner leaves.

- [x] 11.1 Start with `shared_calendar_outlives_its_owner`, `calendar_that_nobody_sees_is_deleted`, `deleted_account_leaves_what_others_see` and `late_return_makes_no_second_owner`, with both orders forced by the locks. Extend the job.
- [x] 11.2 Start with `household_export_holds_only_what_everyone_sees`. Add those calendars and the new fixed note.
- [x] 11.3 Start with "offers to take over a calendar without an owner". Say in the list that the owner has left.
- [x] 11.4 Start with "says that shared calendars stay" for the same three dialogs, in `web/system` and in Hub. Add the sentences of design decision 7 for shared calendars, without a name or a number.
- [x] 11.5 Start with `returning_owner_owns_it_again`, `take_over_parity`, `viewer_takes_over_only_when_nobody_can_change`, `second_take_over_conflicts` and `take_over_during_a_return`, with both orders forced. Add the route and its tool with `always_confirm`.

## 12. See a week and a work week

About 560 lines with tests. A person plans a week.

- [x] 12.1 Start with "starts the week where the person lives", "leaves out the locale's weekend" and "draws bars over several days". Give the hour grid more columns.
- [x] 12.2 Start with "arrow keys move between days", "Page Down moves by a week" and "Enter opens the day", with an axe check, and a browser test at 860 pixels. Make Week the first view on a wide screen.
- [x] 12.3 Update the `stube-ui` skill, the guide and its pictures.

## 13. On a narrow screen

About 330 lines. The same calendar works on a phone in the browser and in Hub.

- [x] 13.1 Start with "opens with Day at 360 pixels", "opens the calendars as a panel and returns the focus", "fits a week into 360 pixels" and "has touch targets of 44 pixels in Day".
- [x] 13.2 Extend `clients/packages/stube_module/web/e2e/calendar.test.ts` for Hub, with Back closing the panel first. Add pictures at phone width.

## 14. Add an event at an empty hour

About 150 lines. A person taps 15:00 on Thursday and types a title.

- [x] 14.1 Start with "opens the form at the hour that was chosen", in Day, Work week and Week, "ends at midnight after 23:00", "opens the hour after the missing one", "an event above the hour still opens itself" and "adds no tab stop and no name for empty hours". Pointer and touch only. The keyboard path is **New event** on the chosen day, with the test "New event starts on the chosen day in each view".
- [x] 14.2 Extend the guide by one sentence for touch and one for the keyboard.

## 15. Show that it holds

About 150 lines of guide and results.

- [x] 15.1 Measure a week over 12 calendars with 20,000 synthetic events in all. It answers within 3 seconds, or says that it is incomplete. Measure the list of these calendars too, and an import of 20,000 events: other changes of access in the household wait for it. The results are in `design.md` under "Measured".
- [ ] 15.2 Follow the [checklist](https://github.com/cedricziel/stube/issues/1829#issuecomment-8200630367) of the device trial. With synthetic data on two phones, web and Hub: go through the proof in the proposal. On each phone also change a name and a colour, try to add a calendar and write to a "can see" one. Record versions and results in #1829 and #2453.
- [x] 15.3 Run `make check`, the `verify` skill and applicable CI.

## 16. Nothing hidden in the hours

- [x] 16.1 Start with "a day without today opens about an hour before its first event", "says that an event is later and scrolls to it" and "says how many events are earlier and follows the scrolling". Open the hours at the first event, and name the events outside them at each edge.

## 17. A calendar that fits a phone

- [x] 17.1 Start with "Week on a phone is a strip of seven days and the list of one", "a phone shows a kept work week as the week and keeps it for a wide window", "Day on a phone lists the day below the hours", "Import and Refresh are in the menu" and "a month of six weeks fits its window".
- [x] 17.2 Keep the choice of view in one place in all views; start with "the view chips stay where they are in every view".

## 18. Read an event before changing it

- [x] 18.1 Start with `a_click_shows_what_is_set_and_changes_on_edit`, `another_time_zone_is_named_only_when_its_clock_differs`, `a_day_of_a_repeating_event_opens_at_once_and_edit_asks_which`, `saving_and_cancelling_lead_back_to_the_short_view`, `back_goes_from_the_form_to_the_short_view_to_the_calendar`, `who_may_only_look_gets_the_view_without_edit` and `the_address_of_an_event_opens_the_short_view`. An event opens as text with what is set, and Edit opens the form.
- [x] 18.2 Extend `clients/packages/stube_module/web/e2e/calendar.test.ts` for Hub and the guide with a picture.

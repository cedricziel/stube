# Tasks

One group is one pull request, at most about 500 changed lines with its tests. Sizes are
estimates without generated files. Each group runs its focused checks and the `verify` skill,
and passes every applicable required CI check.

## 1. Read and write reminders in the file

About 350 lines, in `stube-ical`. The only visible change: `has_reminder` is
false for an event that has nothing but `ACTION:NONE`.

- [x] 1.1 Start with `reads_the_reminders_of_common_apps`: relative, whole-day, fixed-time, end-related, repeated, email and `ACTION:NONE` alarms, over synthetic samples.
- [x] 1.2 Start with `keeps_other_alarms_byte_for_byte`, `changes_only_the_trigger`, `one_day_gets_its_own_reminders`, `refuses_two_at_one_time` and `never_reads_past_the_limits`.

## 2. A tool can always ask for one call

About 300 lines, in the SDK, the MCP host and the consent page. Without it an assistant could
make other people's phones ring without a yes. It stops at the two values that Calendar needs.
Take the next free contract version when the pull request is opened, planned as 1.41.

- [x] 2.1 Start with `a_call_that_always_asks_ignores_the_standing_choice`, `a_call_that_always_asks_does_so_for_a_tool_that_never_does`, `a_call_that_always_asks_is_refused_without_a_gate`, `an_app_that_cannot_ask_is_refused_and_nothing_runs`, `a_stored_result_does_not_ask_again`, `a_module_without_an_answer_asks_as_its_tool_does`, `an_older_yes_does_not_cover_a_call_that_reaches_others_by_now` and `a_late_yes_does_not_cover_a_call_that_reaches_others_by_now`.
- [x] 2.2 Start with `consent_says_which_calls_always_ask` and `consent_does_not_promise_changes_without_a_question`. Amend `mcp-host` and the `stube-module` skill.

## 3. Reminders through REST and MCP

About 450 lines. An assistant or an app sets a reminder that a phone rings for.

- [x] 3.1 Start with `reminders_through_rest_and_mcp_are_the_same`, `a_change_without_reminders_keeps_them` and `a_stale_revision_changes_no_reminder`.
- [x] 3.2 Start with the denied cases: `can_see_cannot_set_a_reminder`, `guest_and_outsider_cannot_set_a_reminder` and `reminders_reach_no_log_audit_or_activity`.
- [x] 3.3 Start with `a_new_event_asks_only_for_a_reminder_that_rings_for_others`: with one, with several, without one, only for the caller, and with an unknown calendar and a foreign one.
- [x] 3.4 Start with `an_event_with_a_time_refuses_a_reminder_after_its_start` for both APIs, with the reminder unnamed, named by `id` alone, moved and left out, and `reads_a_reminder_after_the_start_that_a_phone_left`.
- [x] 3.5 Start with `the_standing_choice_never_covers_a_reminder_for_others`: another time, a second one, one removed or kept, an event that cannot be read, and an app that cannot ask, for all three tools. Then `an_event_as_text_with_a_new_alarm_asks`, also for an alarm of one day on another day or the series, `the_move_names_the_reminder` and `a_yes_from_before_the_share_does_not_count`. Say in the guide that this question always comes. Run `make api-client`.

## 4. Reminder in the form

About 450 lines, on the web and in Hub.

- [x] 4.1 Start with `adds_an_event_with_a_reminder`, `shows_a_reminder_that_fits_no_choice`, `keeps_a_reminder_of_another_app`, `adds_and_removes_a_second_one` and `says_who_is_reminded`.
- [x] 4.2 Start with `whole_day_changes_what_the_reminder_means`, `whole_day_switched_off_asks_for_another_time`, `only_this_day_has_its_own` and `the_move_says_who_will_be_reminded`. Check 320 px, text at 200 %, keyboard and axe.
- [x] 4.3 Update the guide and its picture of the form, and amend `member-calendars`.

## 5. Hear it ring

- [ ] 5.1 Follow the [checklist](https://github.com/cedricziel/stube/issues/1829#issuecomment-8200630367) of the device trial. With synthetic data on an iPhone and an iPad, and on a Mac: a reminder from Hub rings, one from the iPhone shows its time in Hub, a whole-day one rings at 9:00, and the three points of decision 5. Record versions and results in #1829.

# Tasks

One group is one pull request, at most about 500 changed lines with its tests. Sizes are
estimates without generated files. Each group runs its focused checks and the `verify` skill,
and passes every applicable required CI check.

## 1. Read and write reminders in the file

About 350 lines, in `stube-ical`. No visible change.

- [ ] 1.1 Start with `reads_the_reminders_of_common_apps`: relative, whole-day, fixed-time, end-related, repeated, email and `ACTION:NONE` alarms, over synthetic samples.
- [ ] 1.2 Start with `keeps_other_alarms_byte_for_byte`, `changes_only_the_trigger`, `one_day_gets_its_own_reminders`, `refuses_two_at_one_time` and `never_reads_past_the_limits`.

## 2. Reminders through REST and MCP

About 400 lines. An assistant or an app sets a reminder that a phone rings for.

- [ ] 2.1 Start with `reminders_through_rest_and_mcp_are_the_same`, `a_change_without_reminders_keeps_them` and `a_stale_revision_changes_no_reminder`.
- [ ] 2.2 Start with the denied cases: `can_see_cannot_set_a_reminder`, `guest_and_outsider_cannot_set_a_reminder` and `reminders_reach_no_log_audit_or_activity`.
- [ ] 2.3 Start with `the_question_names_a_reminder_for_others`, `a_new_event_with_a_reminder_for_others_asks`, `a_new_event_with_a_reminder_only_for_me_does_not_ask`, `a_new_event_without_a_reminder_does_not_ask` and `an_unknown_calendar_asks_like_a_foreign_one`. Run `make api-client`.

## 3. Reminder in the form

About 450 lines, on the web and in Hub.

- [ ] 3.1 Start with `adds_an_event_with_a_reminder`, `shows_a_reminder_that_fits_no_choice`, `keeps_a_reminder_of_another_app`, `adds_and_removes_a_second_one` and `says_who_is_reminded`.
- [ ] 3.2 Start with `whole_day_changes_what_the_reminder_means`, `only_this_day_has_its_own` and `the_move_says_who_will_be_reminded`. Check 320 px, text at 200 %, keyboard and axe.
- [ ] 3.3 Update the guide and its picture of the form, and amend `member-calendars`.

## 4. Hear it ring

- [ ] 4.1 With synthetic data on an iPhone and an iPad, and on a Mac: a reminder from Hub rings, one from the iPhone shows its time in Hub, a whole-day one rings at 9:00, and the three points of decision 5. Record versions and results in #1829.

## 1. Web Tasks

- [x] 1.1 Make `named lists mix tasks and survive rename` pass for a new list, its two task types and navigation.
- [x] 1.2 Update `shopping_phone_shows_confirmed_state`, `weekly_chore_on_two_phones` and `denied_chore_clears_names` for one workspace. Verify retry keys, shared updates and denied access. Update the household guide.
- [x] 1.3 Make `the same list keeps its draft across aliases and rejected writes` pass so a member can correct a rejected entry.
- [x] 1.4 Make `list names count Unicode characters after trimming` pass for the same 80-character limit as Hub.
- [x] 1.5 Make the desktop sidebar check pass in a fresh 1250 × 840 shell window. Opening Tasks must expose Shopping directly alongside the current list when space permits. Confirm the compact picker at phone width.

## Browser evidence

Chromium with a fresh disposable server and synthetic household at each size passed at 1250 × 840 and 390 × 844. Open Tasks from /app/tasks/shopping. Confirm the sidebar on desktop and the picker on a phone. Create Trip, add Pack, assign Water plants weekly starting January 3, rename to Summer, switch to Shopping and back, complete and undo Pack, then complete Water plants. Reload the selected list and confirm Pack is open and Water plants is due January 10. The desktop sidebar assertion failed at the original 480-pixel default width.

## 2. A list at a glance

- [x] 2.1 Start with "says in words and colour which tasks are due", "shows untouched first lists in German and leaves renamed ones" and "keeps the list's actions in one menu and the bottom quiet". Update the household guide and its pictures.
- [x] 2.2 Show the same German names on the Hub phone app's Tasks screen; prove with the app test `a_first_list_has_its_german_name_and_is_not_renamed_by_it`.
- [x] 2.3 Show these names in search results on the web and in Hub; prove with `an_untouched_first_list_is_found_under_its_german_name`, the launcher test `a_first_list_has_its_%s_name` and the app test `search_names_an_untouched_first_list_in_german`.
- [ ] 2.4 Show these names on the Watch, which still uses the stored ones.

## 3. A task in one row

- [x] 3.1 Put a checkbox before each task and its details right below the title, keep the field for a new task to one line and shorten on a phone who sees the list. Start with `box_title_and_menu_share_a_row_with_who_and_when_below`, `a_refused_tick_is_taken_back` and `a_new_task_is_one_line_until_somebody_is_at_it` in `rows.test.ts`. Update the household guide and its pictures.
- [x] 3.2 Take several ticks in quick succession over a slow connection. Start with `five_quick_ticks_are_all_taken_and_sent_one_after_another`, `a_refused_tick_goes_back_alone_and_is_named`, `the_others_wait_while_a_reply_is_lost` and `the_keyboard_stays_at_its_place_in_the_list` in `quick.test.ts`.
- [x] 3.3 Send the ticks that wait after the window closed and open another list while they are sent. Start with `closing_the_window_still_sends_the_ticks_that_wait`, `a_lost_reply_after_closing_can_be_sent_again_from_its_toast`, `without_a_sign_in_the_ticks_that_wait_stop`, `a_window_opened_again_shows_the_ticks_that_wait` and `a_tap_on_another_list_works_with_*` in `quick.test.ts`.

## 4. A task in one row in Hub

- [x] 4.1 Put a checkbox before each task in Hub's native Tasks, with its details right below the name. Start with `a single and a weekly task have the same row` and `a box waits for the change before it without turning grey` in `tasks_corrections_test.dart`. Update the household guide and its pictures.
- [x] 4.2 Take several ticks in quick succession in Hub, as the web does. Start with the group `several ticks` in `tasks_corrections_test.dart` and with `task_ticks_test.dart`, which covers their end and signing in again.
- [x] 4.3 Say in Hub that a task is weekly, who does it and when it is due in the web's words. Start with `a weekly task says when it is due` in `tasks_corrections_test.dart` and with `task_due_test.dart`, which covers other years and the days when the clocks change.
- [x] 4.4 Put the field for a new task and its button in one row in Hub, and show its other choices while somebody uses it. Start with `a new task has one row until somebody uses it` in `tasks_corrections_test.dart`. Update the household guide.
- [x] 4.5 Put the actions of the list in Hub in a menu beside its name, and say who sees it in a few words on a phone. Start with `a few words on a phone open who sees the list` in `tasks_corrections_test.dart`. Update the household guide and its pictures.
- [x] 4.6 Take the day for the due words in Hub from the zone the device is in now, as Home's Today does. Start with `a weekly task is due by the day of the phone` in `tasks_corrections_test.dart`.

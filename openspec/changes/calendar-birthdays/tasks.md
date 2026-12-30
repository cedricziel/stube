# Tasks

One group is one pull request, at most about 500 changed lines with its tests. Sizes are
estimates without generated files. Each group runs its focused checks and the `verify` skill,
and passes every applicable required CI check. A group that changes the API runs
`make api-client`.

The five are one stack. Groups 3 to 5 are merged together: before group 5 the screens would
offer to open a birthday as an event.

## 1. Let a module offer dates to another

About 430 lines. Unblocks groups 2 and 3. Nobody sees a difference yet.

- [ ] 1.1 Start with `date_source_runs_as_the_caller`, `module_that_is_off_offers_no_dates`, `job_reads_no_dates` and `foreign_objects_and_days_are_dropped`, with two fake modules. Add `DateSource`, `Dates`, the capability `dates`, `ctx.dates()` and the host part in the `stube` crate.
- [ ] 1.2 Start with `two_sources_of_one_kind_stop_the_start` and `kind_of_another_module_is_refused`. Add the validator, the WIT interface with its parse test, and raise the minor contract version. Run `make semver`.
- [ ] 1.3 Update the `stube-module` and `stube-core-extension` skills, and the amendment of `core-foundation`.

## 2. Contacts offers birthdays

About 400 lines. Unblocks group 3.

- [ ] 2.1 Start with `every_write_notes_the_birthday`, which creates, changes, imports, moves and saves by phone, and `older_cards_get_their_birthday_without_a_new_etag`. Add the migration and fill older cards.
- [ ] 2.2 Start with `birthdays_fall_on_the_right_day` for 29 February, a year that is not known, the day of birth and the turn of a year, and `birthdays_only_from_books_of_the_caller` for a private, an added, a deleted and a foreign book, a group card and a token without `contacts:read`. Contribute the `DateSource`.

## 3. Birthdays in the answers of the calendar

About 490 lines. An assistant can answer "whose birthday is it this week?".

- [ ] 3.1 Start with `birthdays_parity` over REST and MCP, `birthdays_come_between_events_and_pages`, `calendar_works_without_contacts` and `failing_contacts_leave_the_events`. Add the migration, the entry in the list and the fields `birthday` and `birthdays`. Run `make api-client`.
- [ ] 3.1a Start with `connected_assistant_accepts_birthdays`: keep the output schemas of `calendar_list_calendars`, `calendar_list_occurrences` and `calendar_set_display` as they were published before this change, and hold answers with birthdays to them. Prove that it fails for a new value of `kind`.
- [ ] 3.2 Start with `others_never_get_a_private_birthday` for a member, an owner, an admin, a guest and another household, and `birthday_follows_the_contact`, which moves, deletes and restores, shares and ends a share, removes a member and makes one a guest, and asks as each person after every step.
- [ ] 3.3 Start with `calendar_scope_alone_shows_no_birthdays` and `birthdays_leave_no_trace`, which looks for the name and the date in every table outside Contacts and search, and in the log.
- [ ] 3.4 Start with `no_write_reaches_the_birthdays`, which tries every route, tool and CalDAV address that takes a calendar or an event.

## 4. Hide them and choose the colour

About 220 lines. A person who does not want birthdays switches them off for all their devices, over REST and MCP.

- [ ] 4.1 Start with `display_parity_for_birthdays`, `retried_colour_answers_once`, `somebody_elses_entry_is_not_found` and `new_calendar_takes_another_colour_than_birthdays`. Let `display` take the entry.

## 5. See them on web and in Hub

About 460 lines and pictures. A person opens the calendar and sees the birthdays of their contacts.

- [ ] 5.1 Start with "shows a birthday with and without an age", "says Birthday in words" and "hides birthdays" in the tests of the calendar page, in month, week, day and day list, at 360 pixels and with an axe check. Add the group "From Contacts", and keep its four phrases in one file, chosen by the field `birthdays`.
- [ ] 5.2 Start with "opens the contact of a birthday", "offers no change of a birthday" and the Hub test "goes from a birthday to the contact and back". Open the contact.
- [ ] 5.2a Start with "never offers Birthdays to write into", which opens the form for a new event, the menu of an empty day, moving and importing, once with another calendar and once with Birthdays alone, and "offers only the colour for Birthdays", without export and lock.
- [ ] 5.3 Describe birthdays in `docs/calendar/README.md` and `docs/household-contacts.md`, with one picture and its command: whose birthdays a person sees, that the contact is the place to change them, and that phones show them from the contacts.
- [ ] 5.4 Add a step to the device checklist in #1829, and run the `verify` skill and applicable CI.

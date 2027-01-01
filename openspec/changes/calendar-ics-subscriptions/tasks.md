# Tasks

One group is one pull request, at most about 500 changed lines with its tests. Sizes are
estimates without generated files. Each group runs its focused checks and the `verify` skill,
and passes every applicable required CI check. A group that changes the API runs
`make api-client`. In each task the named tests come first and fail.

Groups 1, 2, 3a and 3b can be merged one by one. Groups 4 to 8 are one stack and are merged together.
The first release is groups 1 to 10, and the form to subscribe comes last in it. Contract 1.59
and migration 0011 of Calendar are reserved for this change. New Rust tests about subscriptions
are in `server/crates/stube/tests/calendar_subscriptions.rs`, unless another place is named.

## 1. The contract for a guarded request

About 300 lines. Unblocks group 2. Nobody sees a difference yet. No mail, push or
notification is part of it.

- [x] 1.1 Start with `http_outbound_without_capability_is_capability_error` and `outbound_types_show_no_url` in `stube-sdk`, which formats a request, an answer and every error with `{:?}` and `{}`. Add `OutboundRequest::get`, `OutboundResponse`, `EgressError`, the trait `HttpOutbound` with `check` and `send`, and `ctx.http_outbound()`.
- [x] 1.2 Start with `host_list_that_nobody_enforces_stops_the_start` in the registry tests. Refuse `Hosts::Allow` until patterns are built.
- [x] 1.3 Start with the parse test of `http-outbound.wit`. Add the interface, raise the contract from 1.58 to 1.59, run `make semver`, and update the `stube-module` and `stube-core-extension` skills.

## 2. The guarded client

Seven sequential pull requests, each independently buildable and tested, about 3,280 changed
lines including tests, local TLS fixtures and documentation. Unblocks group 5. Closes the
risk that a module reads from the home network.

- Address rules and URL validation: about 425 lines.
- Checked resolver and Identity switch: about 555 lines.
- Single GET client and local TLS fixtures: about 800 lines.
- Time and response-size bounds: about 245 lines.
- Redirects: about 425 lines.
- Production telemetry privacy: about 275 lines.
- `[http_outbound] deny`, service registration, operator guide and deploy pass-through:
  about 560 lines.

- [x] 2.1 Start with Identity's `ipv4_mapped_and_cgnat_refused`, `own_networks_cover_the_lan` and `configured_networks_are_refused`, moved to a new crate `stube-egress`, where they fail to build. Move the address rules and the checked lookup there and let Identity use them. Identity's other tests pass unchanged.
- [x] 2.2 Start with `only_https_on_443_without_user_name`, `encoded_loopback_is_refused`, `name_in_the_home_network_is_refused_before_connect` (private IPv4, the IPv6 /64 of an interface that the process sees, a denied range) and `only_a_checked_address_is_dialled`, whose resolver gives another answer the second time. Add `check` and `send` for GET. Also cover module-supplied `Accept` values: only printable ASCII up to 1024 bytes; control characters including tabs, C1 controls and values over the documented bounded byte length fail with `Reason::Header` before any lookup (`accept_control_and_overlong_are_refused_before_lookup`, `accept_is_printable_ascii_and_bounded`). Cover mixed public and private DNS answers (`mixed_answers_never_fall_back_to_unchecked`, `mixed_answers_are_rechecked_on_every_hop`): only checked public results are dialled on every hop, never an unchecked answer.
- [x] 2.3 Start with `each_redirect_is_checked` (public, private, `http:`, a name that resolves inward), `fourth_redirect_is_refused`, `redirect_to_a_private_address_reaches_nobody`, `redirect_carries_nothing_of_the_first_address`, where a second server records every header and the target, for an absolute and a relative `Location` and one with a fragment, and `answer_names_the_last_server`. Add the loop. The answer host comes only from the last hop URL, ignoring any contradictory response header; a complete bounded 4xx/5xx response yields that host, while an aborted, oversized or timed-out transfer yields only an error and no new host.
- [x] 2.4 Start with `announced_and_unannounced_size_end_at_the_limit`, `slow_answer_ends_in_time_over_all_redirects`, `a_request_only_lowers_limits`, `proxy_variables_are_ignored` and `wrong_certificate_fails`. Add the limits.
- [x] 2.5 Start with `no_record_has_path_or_query`, which reads all log lines and spans at the finest level for a good, a redirected and a failed request (no path, query, host or body), `identity_deny_list_counts_too`, `malformed_deny_range_stops_the_start` and `worker_gets_the_client_too`. Add `[http_outbound] deny`, register the service in server and worker, and amend `notifications-and-outbound`. Prove the production subscriber caps transport records, including the `rustls` target through the `log` facade bridge and exported spans, in an isolated process (`transport_library_records_are_capped_through_production_subscriber`), while `no_record_has_path_or_query` covers our own records.
- [x] 2.6 Start with a check in `scripts/tests` that the operator guide names `[http_outbound] deny` where it describes running in a container. Write the note of design decision 1: what a container does not see, how to find the prefix of the home, an example, and what to do when the prefix changes.

## 3a. Cancelled events

About 720 lines. A person sees at once which event of an imported calendar is cancelled.

- [x] 3.1 Start with `cancelled_series_and_cancelled_day` in `stube-ical`, and `cancelled_parity` and `other_days_answer_as_before` in `tests/calendar.rs`, which compares with the published schema and asks as a person without access and from another household. Add `cancelled` to the days over REST and MCP.
- [x] 3.2 Start with "says that an event is cancelled" in the tests of the calendar page, in month, week, day and day list, at 360 pixels, with an axe check, and "a cancelled event is no longer the next one" in `watch_today_test.dart`. Show it on web and Hub, and in English, German and formal German.
- [x] 3.5 Update `docs/calendar/README.md` for cancelled events, with one picture and its command.

## 3b. What a feed needs of a file

About 1,510 lines. A feed and an import tell one usable UID apart, and keep a private UID private.

- [x] 3.3 Start with `alarms_are_taken_out_and_nothing_else`, with folded lines, an alarm without an end and the word `VALARM` in a text, and `left_out_event_names_its_uid`, `event_without_one_uid_is_told_apart`, for none, an empty one, two different ones, the same one twice and damage before and after it, and `import_still_names_an_event_without_uid`, `left_out_event_says_that_it_is_private`, in `stube-ical`. Add them. Amend `calendar-reminders`.
- [x] 3.4 Start with `a_damaged_file_with_a_private_mark_asks_for_every_event`, `changed_lines_keep_the_private_marks_of_a_mixed_file_private`, `sound_files_mark_private_parts_and_leave_other_uids_public`, `a_uid_with_a_trailing_space_stays_a_different_uid`, `sound_files_with_common_structure_stay_precise` and `a_damaged_file_without_a_private_mark_imports_as_before` in `stube-ical`, and `damaged_files_with_private_marks_ask_before_replacing` in `calendar_import`. Keep a sound file precise, make a file with a private mark ask for every event when it cannot be assigned, amend `member-calendars` and the user guides.

## 4. Store a subscription that nobody can write to

About 480 lines. Unblocks group 5.

- [x] 4.1 Start with `other_household_reads_no_subscription` in the tests of the migration and `address_opens_only_for_its_calendar`. Add `0011_subscriptions.sql` with both tables, and the sealed address.
- [x] 4.2 Start with `subscription_is_the_same_in_both_lists`, over REST and MCP, `retried_subscription_makes_one_calendar`, `retry_after_losing_the_calendar_is_not_found`, `guest_and_missing_scope_subscribe_to_nothing`, `twenty_first_calendar_is_refused` and `wrong_address_is_refused_without_repeating_it`. Add `POST /subscriptions` and the field `subscription`.
- [x] 4.3 Let only a person enter an address, as design decision 3 says. Write the exemption from parity at the top of the file, as `save.rs` does, and register none.
  - Start with `web_and_hub_sessions_subscribe`, which signs in on the web and goes through the real handoff of the app.
  - Start with `no_delegated_client_enters_an_address`, a table of an API grant of a registered client and of one with a metadata document, both after a token exchange, a personal access token, a service account, a share link, `stube-app`, `stube-tv`, and a token that is not `User` but names `stube-web`. Each gets 403, also with a malformed body and with headers that claim the web, and leaves no row, job or request.
  - Start with `gateway_refuses_other_credentials_as_before`, with 401 for a token for `/mcp`, an expired one and an app password.
  - Start with `no_tool_takes_an_address`, which reads the input of every Calendar tool in `tools/list`, and `tools_name_the_fixed_form`, which finds `/calendar/subscribe` without a query in the two descriptions.
- [x] 4.4 Start with `no_write_reaches_a_subscription`, which tries every route, tool and CalDAV address that takes a calendar or an event, as owner, as a person who "can change", as a stranger and from another household, and `phone_may_only_read_a_subscription`. Make the place read-only.
- [x] 4.5 Start with `nobody_else_finds_a_subscription` for the household owner, an admin, a member, a guest and another household, on REST, MCP, CalDAV, search and `objects/resolve`, and `only_the_owner_learns_the_server`.

## 5. Read the feed

About 500 lines. A school event appears, moves and is cancelled without another step. The tests
use a scripted `HttpOutbound` that counts requests.

- [ ] 5.1 Start with `import_reports_are_unchanged`, which fixes today's answers of an import. Move comparing and writing from `Store` to functions over a household transaction.
- [ ] 5.2 Add `calendar.feed`.
  - Start with `school_event_appears_moves_and_is_cancelled`, which checks one event, one ID and the new revision after each step over REST, MCP and CalDAV, `moved_day_of_a_series_moves_again`, `missing_event_leaves_every_surface`, `same_feed_changes_no_etag` and `same_uid_elsewhere_stays`.
  - Start with `private_events_are_never_stored`, for an unshared calendar, which looks for title, text and `UID` in every table and log line, `one_private_day_leaves_out_the_series_and_counts_once`, `private_and_skipped_are_counted_apart` and `only_the_owner_learns_the_private_count`.
  - Start with `event_that_becomes_private_leaves_every_surface`, which finds it over REST, MCP, CalDAV with its tag, search, `objects/resolve` and an export before, and nowhere right after the read and before any other job runs, `private_and_damaged_event_is_removed`, `only_private_events_left_is_a_success` and `public_again_is_there_once`.
- [ ] 5.3 Start with `repeated_job_stores_once`, `older_read_never_wins`, `read_during_deletion_stores_nothing` and `replaced_read_changes_nothing`, which lets the older read end well and fail, before and after the newer one, and compares events, state, reason, times, counts and server. The scripted client holds an answer until the test lets it go. Add `attempt` and the checks before and after the request.
- [ ] 5.4 Start with `hourly_and_immediate_jobs_do_not_swallow_each_other`, `reads_are_spread_over_the_hour`, `pages_and_phones_cause_no_request` and `feed_job_of_one_household_leaves_the_other`. Add `calendar.feeds` and the queue.
- [ ] 5.5 Start with `subscription_has_no_alarm_anywhere`, for the owner and a person with whom it is shared, on REST, MCP and CalDAV.

## 6. When the source fails

About 480 lines. A family keeps its events when the school's server does not answer, and sees how old they are.

- [ ] 6.1 Start with `failure_keeps_events_and_last_success`, a table of 404, 500, no answer, a refused address, a wrong certificate, a web page, half a file and structure damage, `works_again_after_a_failure`, `only_the_owner_learns_the_reason` and `key_that_is_gone_asks_for_the_address`. Add the states and `damaged` over REST and MCP.
- [ ] 6.2 Start with `sudden_emptiness_keeps_events`, `new_empty_calendar_is_current`, `failure_after_private_events_changes_nothing`, `damaged_feed_changes_nothing` (a missing `END:VEVENT`) and `one_bad_line_skips_only_its_event` (a raw line break in one `DESCRIPTION`, the others refresh). Add the rules of design decision 5.
- [ ] 6.3 Start with `event_without_uid_fails_the_whole_refresh`, where one stored event is moved, one is missing, one is new and one has no `UID`, and events, last success and counts stay, `every_unusable_uid_fails`, a table of closed events with a missing, empty, unusable or two different `UID` lines, `an_event_without_an_end_is_damaged`, `event_that_turns_unusable_keeps_its_last_copy` with the `RR@LE` row, `absent_uid_is_removed_from_a_good_feed`, `first_read_without_uid_stores_nothing`, `repaired_feed_is_followed_again` and `no_uid_reason_shows_no_title`. Add `damaged` and `no_uid`, with `damaged` before `no_uid`.
- [ ] 6.4 Start with `owner_sees_the_server_that_answered`, over REST and MCP, after a good answer and a 404, `answer_from_the_first_server_clears_it`, `no_answer_keeps_the_last_server`, `incomplete_answer_keeps_the_last_server` for an aborted, oversized and timed-out transfer and `nobody_else_sees_the_server_that_answered`. Add `answered_by`.
- [ ] 6.5 Start with `feed_above_a_limit_changes_nothing` for size and 5,001 events, `endless_repetition_hides_no_other_event` and `slow_feed_delays_no_other_job`.
- [ ] 6.6 Start with `refresh_parity`, `retried_refresh_reads_once`, `refresh_within_a_minute_reads_nothing`, `only_the_owner_refreshes` with 403 for a viewer and 404 for a stranger and another household, and `refresh_of_a_normal_calendar_is_refused`. Add `POST /calendars/{id}/refresh` and `calendar_refresh_calendar`.
- [ ] 6.7 Start with `feed_secret_is_nowhere`, which looks for the path and the query in every table, all log lines at the finest level, answers, questions and errors, after a subscription, a read, a redirect to another server, a failure and a share. The name of that server is in no log line either.

## 7. Sharing, leaving, ending and taking it out

About 500 lines. A subscription can be shared and ended without surprises.

- [ ] 7.1 Start with `share_and_its_end_reach_every_surface`, which reads as a viewer on REST, MCP and CalDAV before and after, also after a change of the feed, `viewer_loses_an_event_that_becomes_private`, on REST, MCP, CalDAV, search and in an export of the household, `viewer_learns_nothing_of_private_events`, also when all events are private, and `share_question_tells_of_later_events_and_not_of_private_ones`. Adapt the question of an assistant.
- [ ] 7.2 Start with `ending_a_subscription_leaves_the_rest`, with the same `UID` in Private, `end_parity`, `retried_end_answers_once`, `only_the_owner_ends_it` with 403 and 404, `restored_subscription_is_read_again` and `delete_and_restore_end_a_read_under_way`, which lets the old read end well and fail before the job of the restore begins, and after it. Clear `attempt` in both, adapt the question, and ask for a read after a restore.
- [ ] 7.3 Start with `taking_over_deletes_the_address`, `calendar_without_owner_keeps_no_address`, `address_is_gone_after_30_days` and `taking_over_ends_a_read_under_way`, which lets the old read end well and fail after the new owner has entered an address, and the same for an address that the hourly job deletes. Clear `attempt` and `answered_by` with the address. Amend `several-calendars`.
- [ ] 7.4 Start with `export_has_events_and_no_address`, which looks for both server names too, for the account of the owner, another account, the household before and after a share, and an owner who is a guest. Extend `calendar.json`.
- [ ] 7.5 Start with `feed_rests_while_the_owner_is_a_guest`, `feed_rests_after_the_owner_left`, `returning_owner_is_read_again` and `switched_off_calendar_reads_nothing`. Ask for the owner's access before and after the request.

## 8. Enter a new address, and limit requests

About 470 lines. A family keeps its calendar and its shares when the school sends a new address,
or after taking one over. No person can make the server send requests without end.

- [ ] 8.1 Start with `new_address_shows_in_both_lists`, over REST and MCP, `new_address_keeps_events_and_shares`, `old_address_gets_no_request`, `retried_address_reads_once`, `only_the_owner_sets_an_address` with 403 and 404, also from another household, `address_of_a_normal_calendar_is_refused`, `new_address_ends_a_read_under_way`, which lets the old read end well and fail before the new job begins, and after it, and `new_address_clears_the_reason_and_the_server`. Run the three tables of 4.3 on this route too, where a refused caller gets 403 also for an unknown calendar. Add `PUT /calendars/{id}/address` with the same check of the caller, the same fixed body parser as subscribing so a malformed body repeats no address, and clear `attempt` with it.
- [ ] 8.2 Start with `eleventh_request_changes_and_queues_nothing`, a table of subscribing and a new address with the web session, and a restore and a refresh over REST and MCP, which mixes the four over several calendars and checks 429, `Retry-After`, the rows and the jobs, `deleting_gives_no_request_back`, `limit_rolls_with_the_oldest_request`, `limited_request_works_later_with_the_same_key`, `retried_request_counts_once`, `refused_and_needless_requests_count_nothing`, also those of a delegated client, `two_requests_at_once_share_the_last_place`, `limit_of_one_person_leaves_others_and_the_hourly_read`, also in another household, and `who_may_not_refresh_never_learns_the_limit`. Add the one rule to the four.

## 9. Look after a subscription on the web and in Hub

About 450 lines. A person sees the state, refreshes, enters a new address and stops, all on the screen. It is used as soon as group 10 adds the form.

- [ ] 9.1 Start with "says when it was last refreshed", "tells only the owner why", "names the server that answered only to the owner", "counts private events apart from unreadable ones and only for the owner", "refreshes on request and shows the result", "says when to ask again" and "says that nobody's address is in use" in the tests of the calendar page, at 360 pixels, with an axe check. Add the state and the menu.
- [ ] 9.2 Start with "asks for a new address when it is needed", "keeps the old one when the new one is wrong", "says that a feed can lead to another server" and "forgets the address when it closes". Add the form for a new address.
- [ ] 9.3 Start with "shows a subscribed event without a way to change it", "is no choice for a new event, a move or an import", "shares only to see", "tells of later events before a share and of no private ones", "a subscribed cancelled event is shown as cancelled" and "asks before it stops following". Adapt form, menus, share panel and question.

## 10. Subscribe on the web and in Hub

About 380 lines and pictures. A person pastes an address and sees the school event. This completes the first release.

- [ ] 10.1 Start with "subscribes and shows the first events", "says at the address what is wrong", "keeps what was typed when the limit is reached", "says that a feed can lead to another server", "opens empty and with a bare route from a link with a query or a fragment", "sends nothing before the person does" and "offers it to no guest" in the tests of the calendar page, at 360 pixels, with an axe check. Add the form and the route `/calendar/subscribe`, with the address field of group 9.
- [ ] 10.2 Start with the Hub test "subscribes and sees the event without leaving Hub", which opens the bundle in the module view. Fix what it finds.
- [ ] 10.3 Describe it in `docs/calendar/README.md`, with one picture and its command: where to find an address, that it is like a password, that only a person enters it and an assistant cannot, that a feed can lead to another server and what that one learns, what to do when an event has no ID, how to enter a new one, that a share includes events which the feed adds later, that private events are never stored and which old copies Stube cannot call back, what others see, what "last refreshed" means, the limit of 10 in an hour, a phone's own alerts, and how to stop.

## 11. Prove it from end to end

About 260 lines. Everyone can check the claim of step 2 of #2635.

- [ ] 11.1 Start with `synthetic_feed_from_end_to_end` in `server/crates/stube/tests/calendar_feed.rs`: a real HTTPS server with a test certificate, reached through the real client with a test resolver, that redirects once to a second server, shows a school event, moves it, cancels it, fails, is empty, sends an event without a `UID` and makes one event private. The subscription is made with a web session. REST, MCP and CalDAV agree after each step. The same test without the test resolver shows that the server is refused.
- [ ] 11.2 Set the row "iCalendar subscriptions" in `docs/compatibility.yaml` to Implemented with that test, leave the results of named apps as U, and run the compatibility, test and build commands of `website/`.
- [ ] 11.3 Add to the `verify` skill that a throwaway server refuses `https://127.0.0.1/` at once and `https://localhost/` in the job, with a web session, and answers 403 to a personal access token. Run it, `make spec-check` and every applicable required CI check.
- [ ] 11.4 Try the shipped `deploy/compose/compose.yaml` with both deny lists in a real container, with the bare variables unset and then set in `.env`. Docker is needed; this has not been done.

## Workflow follow-up

- Add a step with a real public school calendar to the device checklist in #1829, for web, Hub on a phone and a phone's own calendar app. Record it in #2635.
- Tick step 2 of #2635 only with that evidence.

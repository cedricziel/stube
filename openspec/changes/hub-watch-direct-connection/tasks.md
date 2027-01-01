# Tasks

One group is one PR. Start each task with the failing test it names. Record simulator and real Watch results separately in #2618.

## 1. A sign-in for the Watch on the server

- [x] 1.1 Preregister `stube-watch` with its own scope list and refuse it at `/oauth/device_authorization`. Prove with failing tests in `server/crates/stube-identity/tests/watch_sign_in.rs`: `the_watch_cannot_start_a_request`, `the_tv_still_gets_no_tasks`, `the_watch_gets_only_tasks_and_calendar` and `a_narrowed_token_hands_on_no_more`.
- [x] 1.2 Add the migration and `POST /api/v1/me/watch-sign-ins`. Prove with failing tests in the same file: `only_hub_starts_a_sign_in`, `a_code_works_once`, `a_code_expires_after_a_minute`, `a_retry_makes_a_new_code`, `too_many_codes_are_refused`, `lost_access_kills_the_code` and `a_refresh_retry_kills_the_code`, and with `no_code_reaches_the_log` in `watch_log.rs`, which needs a process of its own.
- [x] 1.3 Link the new family to Hub's. Prove with failing tests: `signing_out_of_hub_ends_the_watch`, `switching_households_ends_the_watch`, `ending_the_watch_keeps_hub` and `nobody_ends_the_watch_of_another_member`.
- [x] 1.4 Run `make api-client` and `make api-check`, and add the flow to the `verify` skill. Prove by running the skill against a throwaway server.

This unblocks the switch in group 3. The Watch sign-in can be created, listed and ended.

## 2. Swift client that can write

- [x] 2.1 Generate `POST` and `PUT` with a JSON body and `Idempotency-Key`, and add the Tasks and Calendar operations and watchOS. Prove with failing tests `writes_with_a_key` and `refuses_other_methods` in `clients/tools/stube_api_gen/test/swift_test.dart`, and `sendsBodyAndKey` and `readsProblem` in `StubeClientTests.swift`.

This unblocks reading lists in group 3 and changing them in group 5.

## 3. Read shared lists without the iPhone

Requires groups 1 and 2.

- [x] 3.1 Add **Use the Watch without iPhone** to Hub, in English and German, with its states: off, connecting, connected, server needs an update, Watch not reachable, address not reachable. Prove with failing tests in `clients/apps/general/test/watch_direct_test.dart`: `hands_the_code_to_the_watch`, `says_what_is_missing` and `never_sends_its_own_tokens`, also with large text.
- [x] 3.2 Redeem, store and renew the sign-in on the Watch. Prove with failing Swift tests: `redeemsOnce`, `oneRenewalAtATime`, `storesBeforeUse`, `lateRetryIsNotSent` and `endedSignInIsDeleted`.
- [x] 3.3 Read shared lists directly, with the iPhone as second path. Prove with failing Swift tests: `phoneOffReadsList`, `refusalStaysRefused`, `unreachableServerUsesPhone` and `privateListStaysAway`. Read the shared examples in `watch_shopping_test.dart` too.
- [x] 3.4 Amend `add-hub-watch-companion`, `docs/household-tasks.md` and the `stube-ui` skill. Compile the Watch target for release on a Mac.
- [ ] 3.5 Check on a real Watch with the iPhone switched off, and record the result in #2618.

A member sees current shared lists with the iPhone switched off.

## 4. Keep the list readable without a connection

Requires group 3.

- [x] 4.1 Store the list opened last for four hours. Prove with failing Swift tests: `reopensOffline`, `offersNoChangesOffline`, `deletesAfterFourHours`, `deletesWhenAccessEnds` and `storesNoChores`.
- [ ] 4.2 Check on a real Watch in flight mode after closing the app, and explain the four hours in the guide. Count ended sign-ins over a week of normal use and record the result in #2618.

A member reads the shopping list in a shop without reception.

## 5. Add and tick off without the iPhone

Requires group 3.

- [x] 5.1 Add, tick off and undo directly. Prove with failing Swift tests: `tickOffDirectly`, `lostReplyAddsOnce`, `retryStaysOnItsPath`, `conflictAsksAgain` and `deniedChangeChangesNothing`.
- [ ] 5.2 Compare the result with REST, MCP, the web and Hub on a throwaway server, including with access denied. Do the shopping trip from the proposal with a real Watch and record it in #2618.

A member finishes a shopping trip with only the Watch.

## 6. Chores and Today without the iPhone

Requires group 5.

- [x] 6.1 Read and complete chores directly. Prove with failing Swift tests on the shared examples: `dueChoresMatchHub`, `completesOnce`, `lostReplyCompletesOnce` and `otherPeoplesChoresStayAway`.
- [ ] 6.2 Show Today directly with the Watch's own date and time zone. Prove with failing Swift tests: `nextEventMatchesHub`, `hiddenCalendarStaysHidden`, `midnightStartsANewDay` and `deniedCalendarKeepsChores`.
- [ ] 6.3 Update the guide and check both on a real Watch with the iPhone switched off.

A member checks the day and finishes a chore with only the Watch.

## 7. A count that stays current

Requires group 3.

- [ ] 7.1 Refresh the count in the background. Prove with failing Swift tests: `backgroundRefreshUpdatesCount`, `hourOldCountDisappears`, `deniedRefreshClears` and `widgetHoldsNoCredential`.
- [ ] 7.2 Watch the face on a real Watch for a day, record how often it refreshed in #2618, and describe that in the guide.

A member sees on the watch face that something was added.

## Workflow follow-up

- Finish the open checks of `add-hub-watch-companion` on a real Watch before group 3 starts. They show whether the screens themselves work.
- Run the focused checks and the `verify` skill before every PR, and pass every applicable required CI check.

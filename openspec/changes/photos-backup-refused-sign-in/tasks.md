# Tasks

## 1. Photos app: stop and say why (scope `app-photos`)

Tests under `clients/apps/photos/test/`.

- [x] 1.1 Stop a run whose fresh sign-in is refused, without signing out or using an attempt: `a_refused_fresh_token_stops_the_run_and_counts_nothing`, `refused_earlier_requests_stop_the_run_and_send_no_more` and `a_refused_refresh_still_ends_the_session` in `backup/foreground_backup_test.dart`.
- [x] 1.2 Do the same for the household read before the run: `at_the_household_read_ends_the_run_and_signs_nobody_out` in `backup/backup_run_start_test.dart`.
- [x] 1.3 Say why on the Backup page until a run goes through: `a_refused_sign_in_is_said_until_a_run_goes_through` in `photos_backup_status_controller_test.dart` and `a_refused_sign_in_says_that_nothing_is_lost_and_what_to_do` in `backup_words_test.dart`.

## 2. Photos app: the iOS background upload (scope `app-photos`)

- [x] 2.1 Resend a refused chunk once per wake with a forced token, and stop when that is refused: `a_refused_fresh_chunk_stops_the_handing_over` in `backup/native_chunk_handoff_test.dart` and `a_refused_background_chunk_stops_the_third_wake` in `backup/foreground_backup_test.dart`.
- [x] 2.2 Keep refused sends out of the stalled count: `refused_sends_do_not_stall_an_upload` in `backup/native_chunk_handoff_test.dart`.
- [x] 2.3 Run the focused checks; CI passes on the PR.
- [x] 2.4 Resend nothing in a wake whose refresh could not happen: `a_background_refresh_that_could_not_happen_resends_nothing` in `backup/foreground_backup_test.dart`.

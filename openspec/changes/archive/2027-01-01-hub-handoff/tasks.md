## 1. Open any page an app declares from a Hub link

- [x] 1.1 Keep a further app's routes in `withApps` and read a page address against the declared routes. Prove with `an_app_of_a_module_is_a_destination_of_its_own` in `stube_core` and `declared_pages_are_read` and `other_addresses_are_not_pages` in `files_link_test.dart`.
- [x] 1.2 Open the page from `ModuleShell`. Prove with `shortcut_opens_a_hosted_page`, `shortcut_opens_a_native_page` and `shortcut_refuses_undeclared_pages` in `scheme_link_test.dart`. Amend the private-use link requirement in `mobile-apps` and update `docs/general-links.md`. Run the focused checks.

## 2. Handoff on iPhone and iPad

- [x] 2.1 Offer the open page from the shell. Prove with the `handoff` group of `scheme_link_test.dart`: `the_open_page_is_offered_without_its_query`, `undeclared_routes_offer_the_start_page`, `home_and_settings_offer_nothing`, `leaving_the_shell_withdraws_the_page` and `switching_household_never_offers_the_old_page`.
- [x] 2.2 Publish and accept the activity in the iOS runner. Prove on a Mac with `PageHandoffTests` cases `anOfferedPageCarriesOnlyItsAddress`, `anotherAddressIsNotOffered`, `theAppListsTheActivityType`, `aContinuedPageWaitsForDart` and `otherActivitiesAreNotClaimed`.

## 3. The exact page of Photos, Tasks and Tables

- [x] 3.1 Record the path a native module reports through `navigate`. Prove with `native_module_mount_test.dart` case `a_module_reports_its_page_without_an_echo`.
- [x] 3.2 Report the open list, table, album and photo. Prove with `tasks_offers_the_open_list`, `tables_offers_the_open_table` and `hub_browses_owned_album_and_previews_still`. Update the `stube-ui` skill.

## 4. Handoff on Mac

- [x] 4.1 Compile the shared Swift into the Mac runner, publish the page and accept one from a closed or running Hub. Prove on a Mac with the macOS build and `PageHandoffTests`, and with `mac_declares_the_page_activity`. Describe Handoff in `docs/general-links.md`.
- [x] 4.2 Record a run between an iPhone and a Mac on one Apple Account, in both directions, with Hub closed and running, in this change. Run the focused local checks and `verify` where the server changed, and pass every applicable required CI check.
  - Run on 2027-01-01: the maintainer continued pages between an iPhone and a Mac on one Apple Account and reported that it works.

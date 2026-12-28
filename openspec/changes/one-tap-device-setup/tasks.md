Each group is one PR. Tests come first and fail for the named reason.

## 1. Setup link and its redemption

- [x] 1.1 Migration `0019_device_setups.sql` and the service that creates, replaces and redeems a link. Prove with failing tests in `server/crates/stube-identity/tests/device_setup.rs`: `creates_no_password_before_redemption`, `two_redemptions_make_one_password`, `a_new_link_ends_the_last`, `an_expired_link_is_dead`, `ended_access_kills_the_link` (left, guest, app off, signed out), `the_old_password_ends_on_first_use`, `setups_never_used_leave_nothing_behind`, `a_repeated_request_is_noticed`, `a_sign_out_kills_the_link`, `an_open_link_follows_the_first_use`, `replaces_only_its_own`, `replaces_every_connection_of_the_device`, `replaces_no_connection_that_opens_more`, `a_narrower_setup_keeps_a_wider_one_that_waits`, `the_sign_out_of_its_session_kills_the_link`, `a_new_password_kills_the_link`, `returning_to_the_household_revives_no_link` and `access_that_ends_midway_makes_no_password`.
- [x] 1.2 `POST /api/v1/me/device-setups` with the generated clients (`make api-client`). Prove with failing tests in the same file: `needs_a_recent_sign_in`, `refuses_a_guest`, `refuses_an_app_without_an_account`, `refuses_an_address_a_phone_cannot_use`, `too_many_links_are_refused` and `a_retry_makes_a_new_link`.

This unblocks the setup page of group 2.

## 2. Setup page and Apple file

Requires group 1.

- [x] 2.1 The profile writer. Prove with failing unit tests beside it: `escapes_names`, `keeps_its_identifiers`, `holds_only_chosen_apps`, `can_be_removed`, `names_an_unusual_port` and `names_an_ipv6_address_without_brackets`.
- [x] 2.2 `GET` and `POST /device-setup` with the static script. Prove with failing tests `a_preview_does_not_use_the_link`, `the_details_need_a_living_token`, `the_page_is_not_framed`, `every_dead_link_looks_the_same`, `another_site_cannot_redeem`, `a_failure_keeps_the_link` and `wrong_tokens_are_limited` in `server/crates/stube-identity/tests/device_setup.rs`, and `the_token_leaves_the_address` in `web/system/test/browser/device-setup.test.ts`, which runs the script in Chromium with the cases of a reload, a second try and the warning.
- [x] 2.3 The file works against the real server. Prove with failing tests in `server/crates/stube/tests/device_setup.rs`: `the_file_signs_in_to_calendar_and_contacts`, `contacts_alone_opens_no_calendar`, `leaving_the_household_ends_both` and `no_secret_reaches_the_log`.

A person with a link can download a setup file that works.

## 3. The button on the web

Requires group 2.

- [x] 3.1 **Set up this device** on the connect page. Prove with failing tests in `web/system/test/settings/device-setup.test.ts`: `suggests_a_name`, `opens_the_setup_page`, `asks_before_replacing_a_device`, `keeps_a_connection_that_opens_an_app_not_chosen`, `says_what_to_do_first`, `makes_one_link_until_the_person_comes_back`, `shows_a_refusal`, `no_button_for_an_unusable_address`, `says_where_to_open_the_page_on_another_computer` and an axe check. Review it in Day and Evening at phone width.
- [x] 3.2 Put the setup steps, the removal from the device and the missing trial on real devices into `docs/calendar/README.md` and `docs/household-contacts.md`. Add the setup to the `verify` and `stube-ui` skills.

A member sets up an iPhone, iPad or Mac from the web.

## 4. The button in Hub

Requires group 2.

- [x] 4.1 `AppPasswordsClient` creates the link and `ConnectPhonePage` opens it in the system browser. Prove with failing tests in `clients/packages/stube_core/test/app_passwords_client_test.dart` and `clients/apps/general/test/connect_phone_test.dart`: `opens_the_setup_in_the_browser`, `signs_in_again_first`, `a_refusal_opens_nothing` and `asks_before_replacing_a_device`, also with large text, and `no_setup_for_an_unusable_address`. The request names the sign-in that ends the link: `the_link_ends_with_the_sign_in_it_names` in `server/crates/stube-identity/tests/device_setup.rs`. Run `make check-dart-visuals`.
- [x] 4.2 Add Hub to the steps in both guides.

A member does the same inside Hub.

## 5. QR code from a computer

Requires group 3.

- [x] 5.1 The answer carries the code, and the web shows it with its expiry. Prove with a failing test `the_code_holds_the_link` that reads the code back in `server/crates/stube-identity/tests/device_setup.rs`, and `shows_a_code_until_it_expires` and `offers_another_device_beside_this_one` in `web/system/test/settings/device-setup.test.ts`. Update both guides.

A member sets up a phone from a computer.

## 6. Android

Requires group 2.

- [x] 6.1 The page's Android answer. Prove with failing tests `one_link_finds_both_apps` and `calendar_alone_finds_no_contacts` in `server/crates/stube/tests/device_setup.rs`, `sets_up_an_android_phone` on the web and in Hub, and the Android cases in `web/system/test/browser/device-setup.test.ts`. Update both guides.
- [x] 6.2 Run the focused checks and the `verify` skill, and make every applicable required CI check pass.

A member fills in DAVx5 with one tap.

## 7. Trial on real devices

- [ ] 7.1 Record the six open points of the design's risk list for an iPhone, a Mac and an Android phone with synthetic data in #2353, and correct the guides. The owner does this. Until then the guides say that no device was tried.

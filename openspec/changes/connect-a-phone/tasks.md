## 1. Phone setup in web Settings

- [x] 1.1 `AppPasswords.svelte` serves `/app-passwords?connect=<app>` with values, steps, the filtered list and one-app creation, and the Contacts address gets its slash. Prove with failing tests in `web/system/test/settings/connect-phone.test.ts`: `shows_address_username_and_steps`, `lists_only_this_app_and_household`, `creates_for_one_app_and_shows_it_once`, `denied_creation_shows_no_password`, `retry_reuses_the_key`, `disconnects_one_phone`, `follows_the_link_to_another_app` and `unknown_app_opens_the_ordinary_section`.
- [x] 1.2 A module opens Settings at a path through `ctx.openModule`. Prove with the failing test `a_module_opens_settings_at_a_path` in `web/shell/test/shell.test.ts`.

A member who opens the link can set up a phone. Group 3 puts the button in the apps.

## 2. Phone setup in Hub

- [x] 2.1 `AppPasswordsClient` in `stube_core` lists, creates and revokes, bound to one household. Prove with failing tests in `clients/packages/stube_core/test/app_passwords_client_test.dart`.
- [ ] 2.2 `ConnectPhonePage` in Hub with step-up. Prove with failing tests in `clients/apps/general/test/connect_phone_test.dart`: values, one-app creation, step-up, cancelled sign-in, denial, lost reply, disconnect and large text.
- [x] 2.3 The bridge passes `openModule` on and Hub accepts only the setup of the asking module. Prove with failing tests in `clients/packages/stube_module/test/module_bridge_open_module_test.dart` and `connect_phone_test.dart`.

This unblocks the button of group 3 inside Hub.

## 3. The button in Calendar and Contacts

- [ ] 3.1 **Connect a phone** in both windows. Prove with failing tests `connect_a_phone_opens_settings` and `connect_a_phone_needs_access` in each module's `web/test`.
- [ ] 3.2 Update `docs/household-contacts.md`, `docs/calendar/README.md` and the `stube-module` and `stube-ui` skills. Run the focused checks and the `verify` skill, and make every applicable required CI check pass.

## 1. Review the current household in Hub

- [x] 1.1 Add the roster to Settings. Prevent overlapping refreshes. Prove with `roster_reload_is_single_flight` and `household_switch_test.dart::household_roster_clears_on_denial`. Run Flutter tests, analysis, visual and spec checks, verify and applicable PR checks.

## 2. Remove a member in Hub

- [x] 2.1 Offer removal where the server allows it, behind a confirmation, and read the roster again afterwards. Prove with `household_member_actions_test.dart`. Run analysis, visual and spec checks and applicable PR checks.

## 3. Leave the household in Hub

- [x] 3.1 Let a member leave behind a confirmation, sign out once the server confirms it, and explain the last owner's refusal. Prove with `household_member_actions_test.dart` and `household_switch_test.dart::leaving_the_open_household_signs_out_and_says_why`.

## 4. Ask for a fresh sign-in in a Stube app

- [x] 4.1 Add the step-up to the shared client. Prove with `step_up_test.dart`. Run analysis, spec checks and applicable PR checks.

## 5. Sign a member out in Hub

- [x] 5.1 Offer signing out of all devices where the server allows it, with a fresh sign-in when asked. Prove with `household_member_sign_out_test.dart`. Run analysis, visual and spec checks and applicable PR checks.

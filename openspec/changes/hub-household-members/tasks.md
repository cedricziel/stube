## 1. Review the current household in Hub

- [x] 1.1 Add the roster to Settings. Prevent overlapping refreshes. Prove with `roster_reload_is_single_flight` and `household_switch_test.dart::household_roster_clears_on_denial`. Run Flutter tests, analysis, visual and spec checks, verify and applicable PR checks.

## 2. Remove a member in Hub

- [x] 2.1 Offer removal where the server allows it, behind a confirmation, and read the roster again afterwards. Prove with `household_member_actions_test.dart`. Run analysis, visual and spec checks and applicable PR checks.

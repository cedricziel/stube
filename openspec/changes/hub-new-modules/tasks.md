## 1. Reach modules added after sign-in

- [x] 1.1 Ask for the current modules' scopes. Prove with `oauth_client_test.dart::scopes_follow_the_modules_the_server_serves_now` and `scopes_fall_back_to_the_saved_modules`.
- [x] 1.2 Explain an older sign-in. Prove with `open_link_test.dart::a_session_older_than_a_module_is_asked_to_sign_in_again`.

## 2. Turn a module on in Hub

- [ ] 2.1 Add **Turn on** for off modules. Prove with `modules_index_test.dart::a_manager_turns_an_off_module_on` and `a_refused_turn_on_is_explained`. Run Flutter tests, analysis, visual and spec checks and applicable PR checks.

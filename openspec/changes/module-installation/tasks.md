# Tasks

One group per PR, in order. Write each named failing test first.

## 1. Fetch and check a version

Unblocks the administrator, who today needs the server's files to get a module onto it. Ends with a version that is ready for review over REST.

- [x] 1.1 Fail `core_client_reaches_only_its_hosts_also_after_a_redirect` and `core_client_allows_a_full_component` before adding the second constructor to `stube-egress`.
- [x] 1.2 Fail `module_packages_are_instance_scoped` before adding the migration. State the rollback in the file.
- [x] 1.3 Fail `exact_version_becomes_ready`, `changeable_release_is_refused`, `wrong_digest_keeps_nothing`, `other_version_in_the_manifest_is_refused`, `path_as_an_id_writes_nothing`, `unfit_component_names_what_does_not_fit`, `taken_id_is_refused`, `unreachable_github_fails_after_its_retries` and `check_that_ended_the_server_is_not_repeated` before adding the job. Use a fake GitHub behind `HttpOutbound`.
- [x] 1.4 Fail `household_admin_cannot_manage_packages`, `old_sign_in_is_asked_again`, `repeated_request_fetches_once`, `range_or_other_host_is_refused`, `sixth_waiting_version_is_refused`, `waiting_version_can_be_discarded_in_any_state` and `no_tool_manages_packages` before adding the list, request and discard routes. State the missing MCP tools in the module's documentation, as `instance_audit.rs` does. Regenerate the API clients.

## 2. Approve it and run it

Ends with a household using a module that came from a release.

- [x] 2.1 Fail `approval_of_another_digest_is_refused`, `repeated_approval_is_recorded_once`, `two_approvals_leave_one_version`, `another_repository_cannot_take_over_an_id` (also with both versions ready) and `first_approval_turns_old_choices_off` (two households, and a rollback) before adding approval and the audit entries. Regenerate the API clients.
- [x] 2.2 Fail `deletion_asks_although_changes_are_allowed` before setting `always_confirm` on every deleting action in `stube-wasm`. Correct the guide.
- [x] 2.3 Fail `approved_version_runs_after_a_restart_without_github`, `damaged_package_is_left_out`, `folder_wins_over_an_approved_version`, `install_off_loads_none`, `restored_database_decides_what_runs`, `late_database_restarts_the_server`, `known_section_is_accepted_and_a_typo_refused` and `recovery_link_works_while_an_approval_waits` before reading the approved versions at startup. Update the `stube-core-extension` and `verify` skills.
- [x] 2.4 Fail `stopped_module_keeps_its_records`, `stopping_an_update_keeps_the_version_before`, `only_the_last_two_approved_versions_stay` and `clock_that_went_back_does_not_change_what_stays` before adding stop. `previous_version_runs_again` shows that approving an older version, which 2.1 allows, leads back to it. Regenerate the API clients.

## 3. Do it in the browser

Ends with an administrator who installs, updates, goes back and stops without the server's files.

- [x] 3.1 Fail the component tests for the review, the marks on a later version, the sign-in prompt, a failed version and the restart notice before adding **Admin → Modules**. Follow `stube-ui` and `ui-components`.
- [x] 3.2 Rewrite the installation part of `docs/build-a-module.md` for the page, keep the folder for offline servers, and add a picture of the review with its command.

## 4. Publish one yourself

Ends with the outcome in the proposal.

- [x] 4.1 Fail `fitting_module_is_described_without_a_server` and `module_that_a_server_refuses_ends_with_the_reason` before adding `stube module check`. Fail `scripts/tests/test_module_action.py` before adding `actions/module`, which builds and checks, and `actions/module-publish`, which refuses a repository without immutable releases. Use both in the inventory example.
- [ ] 4.2 Describe publishing in the guide. Change steps 2 to 5 of `docs/apps.md` from plan to fact, and say there that author signatures were left out and why.
- [ ] 4.3 Publish two versions from a repository outside Stube and run the proposal's sequence on a real server. The owner allowed `cedricziel/stube-inventory` on 2027-01-01.
- [ ] 4.4 Run the focused checks and `verify`, and record the evidence, including denied access, a restart without internet and a restore.
- [x] 4.5 Fail `account_export_has_the_records_it_owns`, `household_export_has_no_records_of_members` and `records_of_someone_who_left_stay_out` before the core exports the records of modules without an exporter. The sequence of 4.3 showed that the household could not take its inventory out.

# Tasks

One group per PR, in order. Write each named failing test first.

## 1. Fetch and check a version

Unblocks the administrator, who today needs the server's files to get a module onto it. Ends with a version that is ready for review over REST.

- [ ] 1.1 Fail `core_client_reaches_only_its_hosts_also_after_a_redirect` and `core_client_allows_a_full_component` before adding the second constructor to `stube-egress`.
- [ ] 1.2 Fail `module_packages_are_instance_scoped` before adding the migration. State the rollback in the file.
- [ ] 1.3 Fail `exact_version_becomes_ready`, `changeable_release_is_refused`, `wrong_digest_keeps_nothing`, `other_version_in_the_manifest_is_refused`, `unfit_component_names_what_does_not_fit`, `taken_id_is_refused` and `unreachable_github_fails_after_its_retries` before adding the job. Use a fake GitHub behind `HttpOutbound`.
- [ ] 1.4 Fail `household_admin_cannot_manage_packages`, `old_sign_in_is_asked_again`, `repeated_request_fetches_once`, `range_or_other_host_is_refused` and `no_tool_manages_packages` before adding the list, request and discard routes. Regenerate the API clients.

## 2. Approve it and run it

Ends with a household using a module that came from a release.

- [ ] 2.1 Fail `approval_of_another_digest_is_refused`, `repeated_approval_is_recorded_once`, `two_approvals_leave_one_version` and `another_repository_cannot_take_over_an_id` before adding approval and the audit entries.
- [ ] 2.2 Fail `approved_version_runs_after_a_restart_without_github`, `changed_copy_is_left_out`, `folder_wins_over_an_approved_version`, `install_off_loads_none` and `restore_runs_after_one_more_start` before writing and reading the folder of D1.
- [ ] 2.3 Fail `previous_version_runs_again`, `stopped_module_keeps_its_records` and `only_the_last_retired_version_keeps_its_files` before adding stop and the way back.

## 3. Do it in the browser

Ends with an administrator who installs, updates, goes back and stops without the server's files.

- [ ] 3.1 Fail the component tests for the review, the marks on a later version, the sign-in prompt, a failed version and the restart notice before adding **Admin → Modules**. Follow `stube-ui` and `ui-components`.
- [ ] 3.2 Rewrite the installation part of `docs/build-a-module.md` for the page, keep the folder for offline servers, and add a picture of the review with its command.

## 4. Publish one yourself

Ends with the outcome in the proposal.

- [ ] 4.1 Add a release workflow to the inventory example that builds both files and refuses a repository without immutable releases. Fail a CI check that runs its build steps and compares the file names with what the server expects.
- [ ] 4.2 Describe publishing in the guide. Change steps 2 to 5 of `docs/apps.md` from plan to fact, and say there that author signatures were left out and why.
- [ ] 4.3 Publish two versions from a repository outside Stube and run the proposal's sequence on a real server. Ask the owner for that repository first.
- [ ] 4.4 Run the focused checks and `verify`, and record the evidence, including denied access, a restart without internet and a restore.

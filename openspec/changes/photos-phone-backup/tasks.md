## 1. Private reports in Photos

- [x] 1.1 Store and erase reports. Extend photos_tables_enforce_tenant_rls, deleted_contributor_leaves_no_row and default_purge_empties_every_shipped_module_for_one_household.
- [x] 1.2 Publish observations and read them over REST and MCP. Prove with phone_backup_reports_are_private_and_monotone and photos_route_shapes_match_the_client_contract. Regenerate OpenAPI and Dart and update stube-module. Run focused checks and verify. Track required CI under 3.2.

## 2. Phone publication and app recovery

- [x] 2.1 Publish ledger summaries after runs without affecting uploads. Prove with phone_report_failure_keeps_upload_result, no_report_when_saved_policy_is_unavailable and the folder and household refusal tests in foreground_backup_continue_test. Keep local refusals off the network.
- [x] 2.2 Show reports and recovery in Backup. Prove with phone_reports_clear_on_denial, interrupted_phone_shows_recovery, phone_reports_without_local_enrollment and refresh_finds_first_phone_report.

## 3. Web recovery and evidence

- [ ] 3.1 Show reports from Photos and document recovery. Prove with stale_phone_shows_recovery and phone_reports_clear_on_denial.
- [ ] 3.2 Check the same account across clients, including contributor removal, private controls and revocation. Record remaining physical trials under #1599. Run verify and required CI for each group.

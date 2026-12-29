## 1. Register and build the Stube iOS apps

- [x] 1.1 Add `scripts/tests/test_fastlane_config.py::test_build_lanes_match_runner_targets`, `::test_release_lanes_are_readonly`, and `::test_local_archive_lanes_do_not_upload`; confirm they fail before Fastlane configuration exists.
- [x] 1.2 Confirm the current team and missing records in the shared browser, then register App IDs `dev.stube.photos` and `dev.stube.general` with Associated Domains and create App Store Connect records named `Stube Photos` and `Stube Personal Cloud`; verify both records against their bundle IDs after creation.
- [x] 1.3 Pin the Ruby and Flutter versions, add the Fastlane Gemfile and lockfile, and define one local archive lane per app; prove with `test_build_lanes_match_runner_targets` and `bundle exec fastlane lanes`.
- [x] 1.4 Configure the existing match repository, team ID, and bundle IDs; keep routine lanes read-only and make profile creation explicit; prove with `test_release_lanes_are_readonly`, `test_local_archive_lanes_do_not_upload`, and `test_signing_preflight_checks_team_certificate_files_in_match_storage`.
- [x] 1.5 Use the existing match password from 1Password and a Stube-scoped write credential to add only the two missing profiles to match storage. Never reuse another app's deploy key or print a secret.
- [x] 1.6 Update `.claude/skills/verify/SKILL.md` with isolated Fastlane lane and unsigned iOS build checks; prove with `scripts/tests/test_fastlane_config.py::test_verify_skill_covers_mobile_builds`.
- [x] 1.7 Run the signed Photos and General archive workflow in GitHub Actions with the existing team certificate and profiles. Preserve signing assets.
- [x] 1.8 Run `make check` and the project `verify` skill; record any host or credential limit without exposing secret values.
- [ ] 1.9 Add `scripts/tests/test_fastlane_config.py::test_testflight_release_uses_release_version_and_next_build_number`, `::test_testflight_upload_stays_internal_unless_external_is_asked_for`, and `::test_release_please_runs_testflight_only_for_a_new_release`; run them in GitHub CI.
- [ ] 1.10 Run GitHub CI for the signed archive workflow and the release workflow source checks. Confirm the TestFlight job is gated on Release Please creating a release, uses the matching tag and version, and does not submit for App Store review.

## 2. Manual internal Photos TestFlight builds

- [x] 2.1 Let `lane :testflight` take an optional `app:` option and share one strict version pattern; prove with `scripts/tests/test_fastlane_config.py::test_testflight_lane_defaults_to_both_apps_and_accepts_one_known_app` and `::test_release_version_pattern_is_strict`.
- [x] 2.2 Add the request check to `ios-signing.yml`, before the signing credentials, so an upload needs a manual dispatch on `main`, app `photos` and a strict version; prove with `::test_signing_workflow_testflight_request_check`.
- [x] 2.3 Add the opt-in `testflight` and `version` inputs, gate the archive step on them, add the Photos upload step and serialize manual Photos uploads in one concurrency group that leaves archive-only runs alone; prove with `::test_signing_workflow_uploads_only_photos_on_explicit_main_dispatch`. Document the steps in `clients/TESTING.md`.
- [ ] 2.4 Dispatch the workflow once from main with the Photos opt-in and confirm the build reaches internal testers only (owner: coordinator).
- [x] 2.5 Name the Photos iOS bundle and display name `Stube Photos` so App Store Connect accepts the upload (ITMS-90129); prove with `scripts/tests/test_fastlane_config.py::test_photos_ios_names_are_not_taken`.

## 3. Verify the signed Photos entitlements before upload

- [x] 3.1 Add `clients/fastlane/signed_entitlements.rb`, which reads the app-link domain from the Release xcconfig and lists mismatches in a signed app's application identifier, team and associated domains; prove with `scripts/tests/test_fastlane_config.py::test_signed_entitlements_helper_accepts_matching_and_rejects_mismatches` and `::test_signed_entitlements_domain_comes_from_release_xcconfig`.
- [x] 3.2 Make `lane :testflight` inspect the signed Photos IPA after the build and before `upload_to_testflight`, stopping on any mismatch or command failure; prove with `::test_testflight_lane_verifies_each_app_before_upload`.
- [ ] 3.3 Confirm on the next authorized Photos upload that the lane logs the verification line before upload (owner: coordinator).

## 4. Manual internal Hub TestFlight builds

- [x] 4.1 Allow one of Photos or Hub per manual upload and queue by app. Prove with `test_signing_workflow_testflight_request_check` and `test_signing_workflow_uploads_selected_app_on_explicit_main_dispatch`.
- [ ] 4.2 Dispatch Hub from main and confirm the build reaches internal TestFlight.
- [x] 4.3 Verify the signed Hub IPA before upload just like Photos. Prove with `test_testflight_lane_verifies_each_app_before_upload` and `test_signed_entitlements_domain_comes_from_release_xcconfig`.
- [ ] 4.4 Confirm the signed Hub entitlement check in the next authorized TestFlight run.

## 5. Public TestFlight links from a release

- [x] 5.1 Send a release's builds to the public group with Apple's review details, and to internal testers when a detail is missing. Prove with `test_testflight_upload_stays_internal_unless_external_is_asked_for`, `test_public_beta_needs_every_review_detail`, `test_public_beta_upload_options_carry_no_review_detail` and `test_only_a_waiting_build_of_the_same_platform_is_replaced`.
- [x] 5.2 Create releases as pre-releases, upload Hub for Mac too and add the join links to the release. Prove with `test_releases_start_as_pre_releases`, `test_a_release_sends_all_three_builds_to_the_public_beta` and `test_beta_links_are_added_to_the_release_once`.
- [ ] 5.3 Set the review secrets, cut a release and confirm that Apple approves both apps and that a person outside the team can install them from the links (owner: maintainer).
- [ ] 5.4 Put the links in `README.md` and on the website after 5.3.

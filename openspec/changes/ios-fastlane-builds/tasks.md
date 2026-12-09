## 1. Register and build the Stube iOS apps

- [x] 1.1 Add `scripts/tests/test_fastlane_config.py::test_build_lanes_match_runner_targets`, `::test_release_lanes_are_readonly`, and `::test_local_archive_lanes_do_not_upload`; confirm they fail before Fastlane configuration exists.
- [x] 1.2 Confirm the current team and missing records in the shared browser, then register App IDs `dev.stube.photos` and `dev.stube.general` with Associated Domains and create App Store Connect records named `Stube Photos` and `Stube Personal Cloud`; verify both records against their bundle IDs after creation.
- [x] 1.3 Pin the Ruby and Flutter versions, add the Fastlane Gemfile and lockfile, and define one local archive lane per app; prove with `test_build_lanes_match_runner_targets` and `bundle exec fastlane lanes`.
- [x] 1.4 Configure the existing match repository, team ID, and bundle IDs; keep routine lanes read-only and make profile creation explicit; prove with `test_release_lanes_are_readonly`, `test_local_archive_lanes_do_not_upload`, and `test_signing_preflight_checks_team_certificate_files_in_match_storage`.
- [x] 1.5 Use the existing match password from 1Password and a Stube-scoped write credential to add only the two missing profiles to match storage. Never reuse another app's deploy key or print a secret.
- [x] 1.6 Update `.claude/skills/verify/SKILL.md` with isolated Fastlane lane and unsigned iOS build checks; prove with `scripts/tests/test_fastlane_config.py::test_verify_skill_covers_mobile_builds`.
- [ ] 1.7 Run the signed Photos and General archive workflow in GitHub Actions with the existing team certificate and profiles. Preserve signing assets.
- [x] 1.8 Run `make check` and the project `verify` skill; record any host or credential limit without exposing secret values.
- [ ] 1.9 Add `scripts/tests/test_fastlane_config.py::test_testflight_release_uses_release_version_and_next_build_number`, `::test_testflight_upload_stays_internal`, and `::test_release_please_runs_testflight_only_for_a_new_release`; run them in GitHub CI.
- [ ] 1.10 Run GitHub CI for the signed archive workflow and the release workflow source checks. Confirm the TestFlight job is gated on Release Please creating a release, uses the matching tag and version, and does not submit for App Store review.

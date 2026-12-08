## 1. Register and build the Stube iOS apps

- [x] 1.1 Add `scripts/tests/test_fastlane_config.py::test_build_lanes_match_runner_targets`, `::test_release_lanes_are_readonly`, and `::test_release_lanes_do_not_upload`; confirm they fail before Fastlane configuration exists.
- [x] 1.2 Confirm the current team and missing records in the shared browser, then register App IDs `dev.stube.photos` and `dev.stube.general` with Associated Domains and create App Store Connect records named `Stube Photos` and `Stube Personal Cloud`; verify both records against their bundle IDs after creation.
- [x] 1.3 Pin the Ruby and Flutter versions, add the Fastlane Gemfile and lockfile, and define one local archive lane per app; prove with `test_build_lanes_match_runner_targets` and `bundle exec fastlane lanes`.
- [x] 1.4 Configure the existing match repository, team ID, and bundle IDs; keep routine lanes read-only and make profile creation explicit; prove with `test_release_lanes_are_readonly`, `test_release_lanes_do_not_upload`, and `test_signing_preflight_checks_team_certificate_files_in_match_storage`.
- [ ] 1.5 Use the existing match password from 1Password and a Stube-scoped write credential for any required match update; request a missing credential through the secure secret flow. Never reuse another app's deploy key or print a secret.
- [x] 1.6 Update `.claude/skills/verify/SKILL.md` with isolated Fastlane lane and unsigned iOS build checks; prove with `scripts/tests/test_fastlane_config.py::test_verify_skill_covers_mobile_builds`.
- [x] 1.7 Run the Fastlane lane checks and unsigned iOS builds for Photos and General. Run signed local archives only if the existing team certificate and new profiles are available. Do not upload or submit.
- [ ] 1.8 Run `make check` and the project `verify` skill; record any host or credential limit without exposing secret values.

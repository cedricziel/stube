# Tasks

## 1. Buildable macOS Hub shell

- [x] 1.1 First add failing tests `macos_account_storage_requests_native_exclusion`, `macos_account_storage_refuses_unconfirmed_exclusion`, and `macos_runner_answers_the_shared_storage_channel`. Add the Flutter macOS runner to `clients/apps/general`, register the shared storage method channel, and confirm backup exclusion before account storage is granted.
- [x] 1.2 First add failing tests `macos_uses_shared_browser_authenticator` and `macos_launch_shows_server_entry`. Ensure the shared Hub sign-in, account restore and module shell build for macOS without changing iOS or Android behavior. Export the approved house mark into the macOS icon catalog using the existing brand exporter.
- [x] 1.3 Run the full General app test suite, macOS debug and release builds, Dart analysis, `make check-dart-visuals`, strict OpenSpec validation and the verify skill. Record host process startup and widget-screen evidence separately; do not use a personal account or data.

## 2. Install Hub from internal TestFlight on macOS

- [x] 2.1 Fail `test_signing_workflow_testflight_request_check` for the Mac choice and `test_mac_testflight_dispatch` for platform routing. Fail `test_mac_build_number_continues_across_version_bumps` before removing the version filter. Add the signed native build, internal upload and operator instructions.
- [x] 2.2 Fail `test_apple_silicon_only` before limiting the Mac archive to arm64 and checking the exported executable.
- [ ] 2.3 Run the Fastlane tests, strict spec validation, disposable verify and required CI. Verify native build and record App Store Connect processing separately.
- [x] 2.4 Fail `the_signed_mac_app_claims_the_callback_domain`, `test_mac_lane_signs_and_verifies_the_sign_in_domain` and `test_native_signed_hub_only` before the signed Mac app claims the callback domain. Without it macOS ends every sign-in at once.
- [ ] 2.5 Sign in from the next internal TestFlight build on a real Mac and record the macOS version.

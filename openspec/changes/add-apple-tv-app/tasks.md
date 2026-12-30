## 1. Browse and play on Apple TV

- [x] 1.1 Start with failing MediaTests for authenticated pages, IDs, denied reads and ranges. Connect native album and track views and remote playback to those reads.
- [ ] 1.2 Run MediaTests, build for tvOS, review remote navigation, run spec-check and verify before PR, and pass applicable CI.

## 2. Install a developer beta on Apple TV

- [x] 2.1 Extend test_mac_testflight_dispatch and test_signing_workflow_testflight_request_check to fail until the TV upload is routed to Fastlane only on a versioned manual main dispatch. Verify the signed archive and keep the Apple toolchain and update configuration current.

## 3. Approve on a phone

- [x] 3.1 Start with failing PhoneTests (approval, polling delays, refusal, expiry, server compatibility, rotation, offline retry and revocation). Replace manual tokens with phone sign-in and update the guide. Run Swift tests, tvOS build, spec-check, verify and CI.

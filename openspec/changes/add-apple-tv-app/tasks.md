## 1. Browse and play on Apple TV

- [x] 1.1 Start with failing MediaTests for authenticated pages, IDs, denied reads and ranges. Connect native album and track views and remote playback to those reads.
- [ ] 1.2 Run MediaTests, build for tvOS, review remote navigation, run spec-check and verify before PR, and pass applicable CI.

## 2. Install a developer beta on Apple TV

- [x] 2.1 Extend test_mac_testflight_dispatch and test_signing_workflow_testflight_request_check to fail until the TV upload is routed to Fastlane only on a versioned manual main dispatch. Verify the signed archive and keep the Apple toolchain and update configuration current.

## 3. Approve on a phone

- [x] 3.1 Start with failing PhoneTests (approval, polling delays, refusal, expiry, server compatibility, rotation, offline retry and revocation). Replace manual tokens with phone sign-in and update the guide. Run Swift tests, tvOS build, spec-check, verify and CI.

## 4. Browse an album with the remote

- [x] 4.1 Start with failing PhotoSequenceTests for mixed media, boundaries and slideshow completion. Add the full-screen viewer and restore grid focus on Back.
- [x] 4.2 Extend libraryPages to fail on missing visible counts. Feature the selected album and clear stale cover imagery. Verify synthetic rendering, Swift tests and tvOS build.
- [x] 4.3 Start with failing slideshowWaitsForPreview. Give each still six seconds on screen after loading, ignoring stale completions.
- [x] 4.4 Start with failing viewerStatusTracksPlaybackAndBoundaries. Keep position and playback state available to VoiceOver after visual cues fade.
- [x] 4.5 Start with failing playAtLastRestartsFromFirstStill, replayWaitsForFirstPreview, replaySkipsVideosAndKeepsBoundaries and singleAlbumIgnoresReplay. Restart a slideshow from the first loaded still on Play/Pause at the last photo, name the cue and VoiceOver action Replay slideshow, update the remote guide and run PhotoSequenceTests and spec-check.

## 5. See what this TV can open

- [x] 5.1 Start with failing accountNamesServerAndLibraries. Show the server, approved and missing libraries and the app version on Account, and ask before signing out. Read no further account data, because a TV has no `core:read`. Update the guide.

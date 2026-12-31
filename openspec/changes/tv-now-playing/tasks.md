# Tasks

## 1. Enable remote playback controls

- [x] 1.1 Start with failing finiteProgressTracksPlaybackAndPause, seekingIsBoundedAndIgnoresInvalidDuration, endAndReplayRestartFromBeginning and stoppingCleansEveryObservation. Add audio progress and transport to Stream to support the Now Playing controls. Check background, sign-out, denied reads and video isolation.

## 2. Now Playing on Apple TV

- [x] 2.1 Use the playback tests above and the existing artwork denial fixtures. Share the Music cover and connect the track destination. Check the signed build, review sample layouts and update the guide.
- [x] 2.2 Run Swift tests, spec-check and the automated Apple TV verify checks. Require applicable CI checks before merge.
- [x] 2.3 Start with failing playbackTimeUsesWholeSpokenUnits. Give VoiceOver localized elapsed and total times, and keep the visual clock compact for long tracks.

# Tasks

One group, one PR, commit scope `ui` (and `sdk` for the generated Swift client). Each task names the failing test that proves it, written first.

## 1. Track artwork on Apple TV

- [x] 1.1 Start with failing `swift_test.dart` coverage for a binary `getMusicArtwork` request and failing `MediaTests` (`authenticatedRequests`, `libraryPages`, artwork denial) proving album title/artwork mapping, the full artwork ID path, size 600, bearer token, invalid ID rejection and 401/403 denial. Expose `getMusicArtwork` in `clients/tools/stube_api_gen/lib/src/swift.dart` and run `make api-client`.
- [x] 1.2 Start with the failing `MediaTests` above, extend `Entry` and `Media.Route` for track artwork, add one reusable `MusicTrackCard` tvOS view and use it in the existing Music `NavigationLink` label in `TV.swift` without altering title order, scopes, paging or playback.
- [x] 1.3 Run the focused generator and Swift tests, the signed tvOS simulator build, `make spec-check`, the isolated `verify` skill and applicable required CI checks before opening the PR.
- [x] 1.4 Start with failing `blankTrackDetailsUseFileNameAndDropEmptyLines`; trim display strings, fall back from blank title to `fileName` then localized "Untitled", drop blank artists and hide empty artist/album lines without changing ordering or access checks. Rerun focused tests, signed tvOS simulator build and spec-check.

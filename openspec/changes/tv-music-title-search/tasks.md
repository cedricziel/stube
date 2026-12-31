# Tasks

One group, one PR. Commit scope `ui` for the TV app and `openspec` for this change. Each task names the failing test that proves it, written first.

## 1. Search Music by title on Apple TV

- [ ] 1.1 Start with failing `MediaTests` (`trackTitleSearchSendsTrimmedQueryAndPages`) and `TrackSearchTests` proving the existing generated `listTracks` request receives trimmed `q` with title sort, cursor pages keep `q`, blank or cleared queries omit `q`, Photos requests stay unchanged and 401/403 still map to `MediaError.denied`. Add `TrackTitleSearch` and `Media.page` query support.
- [ ] 1.2 Start with failing `TrackSearchTests` (`musicTitleSearchResetsAndLoadsFirstPageOnSubmitAndClear`, `musicTitleSearchRetainsQueryForRetryAndCursorForPagingRetry`, `musicTitleSearchIgnoresStaleResults`, `musicTitleSearchDeniedClearsSessionAndResults`) proving new searches reset results and cursor, paging and retry retain the trimmed query and cursor, late answers from an older search cannot replace newer results, and denial clears the session. Add `TrackBrowser` with cancellation and generation guards, and replace the Music shelf with `TracksShelf` search field, Search and Clear controls, no-match empty state and remote focus; keep Music cards, Now Playing and Photos/video unchanged.
- [ ] 1.3 Start with the tests above; update `clients/apps/tv/README.md`, the Apple TV guidance in `.claude/skills/stube-ui/SKILL.md` and the TV verification step in `.claude/skills/verify/SKILL.md`.
- [ ] 1.4 Run `xcrun swift test --jobs 2` from `clients/apps/tv`, `xcrun swift-format format --in-place` with 4 spaces and 115 columns on changed Swift files, and `make spec-check`. Report the signed tvOS build and simulator remote check for the parent; do not run a simulator, server or Xcode build here.

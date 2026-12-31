# Tasks

One group, one PR. Commit scope `ui` for the TV app and `openspec` for this change. Each task names the failing test that proves it, written first.

## 1. Search Music by title on Apple TV

- [x] 1.1 Start with failing `MediaTests` (`trackTitleSearchSendsTrimmedQueryAndPages`) and `TrackSearchTests` proving the existing generated `listTracks` request receives trimmed `q` with title sort, cursor pages keep `q`, blank or cleared queries omit `q`, Photos requests stay unchanged and 401/403 still map to `MediaError.denied`. Add `TrackTitleSearch` and `Media.page` query support.
- [x] 1.2 Start with failing `TrackSearchTests` (`musicTitleSearchResetsAndLoadsFirstPageOnSubmitAndClear`, `musicTitleSearchRetainsQueryForRetryAndCursorForPagingRetry`, `musicTitleSearchIgnoresStaleResults`) proving new searches reset results and cursor, paging and retry retain the trimmed query and cursor, and late answers from an older search cannot replace newer results. `trackTitleSearchSendsTrimmedQueryAndPages` proves denial. Add the `TrackBrowser` value and its numbered requests, and replace the Music shelf with `TracksShelf` search field, Search and Clear controls, no-match empty state and remote focus; keep Music cards, Now Playing and Photos/video unchanged.
- [x] 1.3 Start with the tests above; update `clients/apps/tv/README.md`, the Apple TV guidance in `.claude/skills/stube-ui/SKILL.md` and the TV verification step in `.claude/skills/verify/SKILL.md`.
- [x] 1.4 Run `xcrun swift test --jobs 2` from `clients/apps/tv`, `xcrun swift-format format --in-place` with 4 spaces and 115 columns on changed Swift files, and `make spec-check`. Run the Apple TV verify checks, including the signed tvOS build, before opening the PR.
- [x] 1.5 Start with failing `musicTitleSearchResetsAndLoadsFirstPageOnSubmitAndClear` and `musicTitleSearchIgnoresStaleResults`. Test out-of-order results directly and focus the first new track after paging.

# Tasks

## 1. Leaving a household share (scope `core`)

- [x] 1.1 `core.share_declines`, `POST /api/v1/shares/{id}/leave` and the type's opt-in; prove with `share_leave_*` tests in `stube-authz`.
- [x] 1.2 A left share grants nothing in checks, lists, subject lists, search and `shares?with=me`; prove with `share_leave_*` tests comparing every other member before and after, and a second household.

## 2. Leaving an album (scope `photos`)

Requires: photos-album-leave-household group 1

- [x] 2.1 `photos/album` allows leaving and hides the leaver's added photos; prove with `left_household_*` tests in `stube-photos`.
- [x] 2.2 "Leave album" and its dialog; prove with `viewer-album.test.ts` and `contributor-album.test.ts`.

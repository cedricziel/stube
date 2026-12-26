# Tasks

## 1. Frame (scope `photos`)

- [x] 1.1 Sidebar with views and albums; prove with `server/crates/stube-photos/web/tests/frame.test.ts` (`opens_an_album_from_the_sidebar`, `marks_what_is_new_in_shared_albums`, `a_guest_sees_views_and_no_albums`, `creates_an_album_from_the_sidebar`).
- [x] 1.2 Phone backup line; prove with `frame.test.ts` (`says_up_to_date_only_when_every_phone_is`).
- [x] 1.3 One-line toolbar and narrow layout; prove with `tests/browser/frame.browser.test.ts` (`the_first_photo_is_high_on_a_phone`, `the_sidebar_leaves_with_the_width`).
- [x] 1.4 Run `make web-check`, `make spec-check` and the `verify` skill; every applicable required CI check passes.

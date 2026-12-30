# Tasks

Each group is one pull request or a short stack, each under about 500 changed lines. Each task names the test that fails first.

## 1. The shared helper, and Photos on it (scope `photos`)

A member does with a photo, or with all selected photos, what the bar offers.

- [x] 1.1 `itemMenu` in `@stube/ui`; prove with `web/packages/ui/test/browser/item-menu.test.ts`, with mouse, keyboard and real touch input in a shadow root.
- [x] 1.2 `Menu` walks its actions inside a shadow root; prove with `walks_its_actions_with_the_arrow_keys_inside_a_shadow_root`.
- [x] 1.3 One list for the bar and the menu, **Select**, and the menu in a selection; prove with `server/crates/stube-photos/web/tests/browser/item-menu.browser.test.ts`.
- [x] 1.4 Update the `stube-ui` and `ui-components` skills and amend `photos-web-grid`.

## 2. Albums, Contacts, Tasks and Music (scopes `photos`, `server`, `music`)

Requires: item-menus group 1

- [x] 2.1 The menu of an album in Photos, in the lists and the sidebar; prove with `server/crates/stube-photos/web/tests/browser/album-menu.browser.test.ts`, for its owner, a person who may only look and a person who may add.
- [x] 2.2 The menus of a person and an address book; prove with `server/crates/stube-contacts/web/test/menu.test.ts`, by mouse, keyboard and touch. Every member may change every contact they see, so the denied case is access that ended.
- [x] 2.3 The menus of a task and a list; prove with `server/crates/stube-tasks/web/test/menu.test.ts`. A list that cannot be deleted does not offer it.
- [x] 2.4 The menus of a track, an album and an artist; prove with `server/crates/stube-music/web/test/menu.test.ts`. They change nothing.

## 3. Files and notes (scope `files`)

Requires: item-menus group 1

- [x] 3.1 The menu of a file, folder and note, alone and in a selection, with press and hold still selecting; prove with `server/crates/stube-files/web/tests/browser/item-menu.test.ts`.
- [x] 3.2 The menu of an item shared with the person, and what a person who may only look and an external disk are offered; prove in the same file. An item in the trash offers **Restore**, a disabled `Checking…` or denial while its permission check waits or answers false, or **Try again** after failure, alone and for a selection, by right click, keyboard and touch, with the same action in a visible control; prove in the same file. A version keeps its **Restore** button, its only action.

## 4. Calendar (scope `server`)

Requires: item-menus group 1

- [x] 4.1 The menus of an event, a day, an empty time among the hours and a calendar in the list, in one component that every view uses; prove with `server/crates/stube-calendar/web/test/menu.test.ts`, with a person who has no calendar.

## 5. The Photos app and Hub (scope `app-photos`)

Requires: item-menus group 2

- [x] 5.1 One menu in `stube_ui`, on photos and albums; prove with `clients/packages/stube_ui/test/layout/stube_item_menu_test.dart` for right click, keyboard, press and hold and named actions, and in the app with `album_menu_test.dart`, `album_selection_test.dart` and `photos_library_continuous_test.dart`.
- [ ] 5.2 Press and hold in Hub's web view on a phone opens the web menu and no system menu; record what was checked in the pull request.
- [x] 5.3 Update the user guides, run the focused checks, and pass every applicable required CI check. Contacts, Tasks and Music arrived in #2501 (c4e6f1ac5, 77ef6119d, 7c6f66558) and were checked again against these rules: nothing was missing on the web. No server code changed, so the `verify` skill had nothing to exercise.
- [x] 5.4 The menus of a task and a list in Hub, which draws Tasks itself; prove with `clients/apps/general/test/tasks_corrections_test.dart` for right click, keyboard, press and hold and named actions, with a private list, which offers nothing, and with an older server.

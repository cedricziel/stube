# Tasks

Each group is one PR (< ~500 changed lines). Task counts exclude nested subtasks. This change adds no feature work: every group sequences work that an existing group owns and names the check that proves it. `Requires:` lines name blockers only; `References:` lines name groups a task reads from, which do not block it. Work from existing components needs no board (see the `design-process` spec).

## 1. Register and boards section (scope `openspec`)

- [x] 1.1 Keep the register in `docs/design/README.md` true to `main`; check: for each row labelled shipped or partly built the named path exists on `main` and the quoted ticked counts match the group's `tasks.md`, and `openspec validate design-refresh --strict` passes. Proof: every register path was looked up on `main` at c13cf7663 and the quoted counts match each `tasks.md`; `openspec validate design-refresh --strict` passes.
- [x] 1.2 Map every designed surface to a titled round 4 board or to the interactive journey, and rename anything that does not match; check: each board title in the register is one of the ten titles in the README. Proof: every board title in the register is one of the ten in the README's Boards section.
- [x] 1.3 Keep the scope gaps accurate: the persisted mobile data decision is mobile-apps D5 and D6, files group 31 is the OpenAPI and Dart client while the iPad Files work is mobile-apps group 31, and no group builds a phone Music screen or a web sign-in screen; check: each statement matches the group titles in the named changes. Proof: mobile-apps D5 and D6, files group 31, mobile-apps group 31, music 26, mobile-apps 33 and client-architecture 13 carry the titles the scope gaps state.

## 2. Token path for new motifs (scope `ui`)

Requires: client-architecture group 2 ("Design tokens: source and generator")

- [ ] 2.1 For each new motif (arch motif, date chips, filled rows, the queue, Android variants), list the tokens it reuses and the tokens it adds; check: `make tokens-check` fails when `tokens.json` and the generated CSS and Dart differ.
- [ ] 2.2 Add each new value to `docs/design/tokens.json` with a `$description` that names its contrast pairs, and regenerate in the same pull request; check: `make tokens` leaves no diff, and the contrast check passes in both themes.
- [ ] 2.3 Promote a mobile component into `stube_ui` on its second consumer; check: `make check-dart-visuals` and the component's widget tests in light and dark at text scale 1x and 2x.

## 3. Photos phone: retrofit (scope `app-photos`)

References: mobile-apps group 17 ("Photos app: onboarding (scope `app-photos`)")

- [ ] 3.1 Bring the connect screen, the sign-in step and the signed-in screen to the interactive journey; check: widget tests at 320 dp with text scale 2x (no overflow), 48 dp targets, and focus on the result or error. This does not wait on group 17.
- [ ] 3.2 Keep the retrofit to presentation; check: `flutter test` for the app passes unchanged.
- [x] 3.3 Commission a board for an account or sign-in state only when it introduces a motif that no `stube_ui` component or token covers. The account choice and "Open <other>" choices, the pending-server exits and "Don't follow", the in-flight, abandoned and cancelled sign-in, quiet notices and Back use existing components and tokens, so none needs a board; check: `clients/apps/photos/lib/sign_in_step.dart`, `sign_in_panel.dart` and `app_root.dart` take every colour, size and spacing from `StubeTokens` and the theme, `make check-dart-visuals` passes, and the result is "none needed": `scripts/check-dart-visuals.py` exits 0 and those files hold no literal colour, text style or spacing.

## 4. Photos phone: boards and builds (scope `app-photos`)

References: mobile-apps group 17 ("Photos app: onboarding (scope `app-photos`)"); mobile-apps group 18 ("Photos app: backup status, errors and notifications (scope `app-photos`)"); mobile-apps group 19 ("stube_photos: timeline and search (scope `app-photos`)"); mobile-apps group 20 ("stube_photos: viewer and share (scope `app-photos`)"); mobile-apps group 21 ("stube_photos: albums and NativeModule (scope `app-photos`)"); photos group 10 ("Asset reads, originals and lookup"); search-and-activity group 10 ("Search REST, MCP and discovery")

- [ ] 4.1 Build onboarding, "Library", "Backup", "Backup · interrupted", "Viewer · set cover" and "Album · compact" to their boards inside the owning groups; check: each owning group's own failing tests, plus no overflow at 320 dp with text scale 2x.
- [ ] 4.2 Commission boards for start-date counts, continue on this device (reference 17), failed, retry, processing, not-backed-up and the pause notification (reference 18), search (mobile-apps 19.3 and search-and-activity 10) and info (mobile-apps 20.1 and photos 10); check: each is a named board or the journey in the README before its screen is built.
- [ ] 4.3 Backup copy states what each platform does (mobile-apps D7 and D8); check: a widget test per branch, covering Android 14 and later, Android 10 to 13, iOS 26 and later, and iOS 17 to 25.

## 5. Photos phone: sharing (scope `app-photos`)

Requires: authorization group 11 ("Share links: create, list, revoke")

- [ ] 5.1 Share albums with household members (`photos-album-contributors`) and a single photo by link; no invitations by address; check: a test that Share album lists household members and takes no address.
- [x] 5.2 Share has no board of its own: the approved web link window and the approved phone plan are the design, and the pictures in the phone pull request are the reference (amended; was "commission a board for share before it is built"); check: those pictures.

## 6. Photos web (scope `ui`)

References: photos group 22 ("Web UI: viewer, selection and albums (scope `ui`)")

- [ ] 6.1 Retrofit the viewer and albums to "Photos album"; check: Playwright at 1440, 1280, 712 and 390 px and a keyboard-only pass.
- [ ] 6.2 Commission boards for map, people, search and the link views; check: each is named in the README before its screen is built.

## 7. Link views and the public share page (scope `ui`)

Requires: client-architecture group 38 ("Public share page"); photos group 23 ("Web UI: map, people, search, shared album and phone layout (scope `ui`)")

- [ ] 7.1 A link visitor sees no faces or people; a single-asset link shows no location, place name or face, and an album link shows a location only with `link_show_location` (default false); check: denied-variant tests where a link principal asks for faces and persons and is denied (photo-intelligence face recognition), where a single-asset link shows no location with the album option on, and where an album link shows none with the option off. The page adds no permission to show more than those rules.

## 8. Shell (scope `ui`)

References: client-architecture group 19 ("Window manager"); client-architecture group 25 ("Background surfaces and mini-player host"); music group 27 ("Web UI: player, queue and mini-player background surface"); command-palette group 4 ("Palette UI and entry points"); command-palette group 5 ("Quick search over the core search service"); client-architecture group 34 ("Search app and launcher results")

- [ ] 8.1 Retrofit the windows, dock and launcher to the "Photos album" and "Files and search" boards; check: Playwright at the four widths and contrast in both themes.
- [ ] 8.2 Build the mini-player and the search palette to those boards inside their groups; check: each group's own failing tests.
- [ ] 8.3 Commission boards for compact and keyboard flows, shortcuts and commands, the queue, and the desktop-shell surfaces; check: each is named in the README before its screen is built.

## 9. General app, phone Music and tablet (scopes `ui`, `app-photos`)

References: mobile-apps group 25 ("General app: shell, module index and household switcher (scope `ui`)"); mobile-apps group 30 ("Shared iPad layout and input (scope `ui`)"); mobile-apps group 21 ("stube_photos: albums and NativeModule (scope `app-photos`)")

- [x] 9.1 Build "Home" (task 25.1) and "Albums · tablet" (task 21.1 with group 30) to their boards inside the owning groups; check: widget tests at 834 dp and 320 dp with text scale 2x, light and dark. The Home half is built in `hub-home`. The albums half: `on_a_tablet_the_list_is_headed_below_the_large_card`, `the_card_darkens_from_above_the_middle_without_an_edge` and `the_albums_fit_834_at_2x_in_dark` in `clients/apps/photos/test/albums_feature_card_test.dart`.
- [ ] 9.2 Commission boards for the module index, household switcher and More (25.2), links and share intents (mobile-apps 26), and the iPad Photos grid and Music (32, 33); check: each is named in the README before its screen is built.
- [x] 9.3 "Music playlist" has no group to build it; check: the README states that gap until a group exists, and no group number is guessed. Proof: the register row "Phone Music: playlist" says no group builds a phone Music screen and names no group for it.

## 10. Settings, Admin, sign-in and music web (scope `ui`)

References: client-architecture group 30 ("Settings app"); client-architecture group 31 ("Admin app: household"); client-architecture group 32 ("Instance storage overview and Admin app: instance"); client-architecture group 40 ("Admin app: system, mail and external storage"); client-architecture group 41 ("Household Apps admin: content access"); identity group 6 ("Sessions and login pages")

- [ ] 10.1 Commission boards for Settings, Admin and the login pages, then retrofit each; check: each is named in the README before its screen changes.
- [ ] 10.3 Retrofit Music web without a board, from the patterns of Photos web and Files web: rows and views, a player outside the Music window, sidebar and page bar, album page, covers that arrive later; check: each part is its own draft whose pictures, light and dark at 1280 and 320 px, are the design and are reviewed there.
- [x] 10.2 Web sign-in pages, decided without a board: one shared frame for sign-in, password and recovery; then invitation, setup and codes; then app approval and the rest; prove with failing tests `stube-identity/tests/pages.rs::the_sign_in_pages_share_one_frame` and one per later group.

## 11. Files visual retrofit

References: mobile-apps group 31 ("iPad Files browser and operations (scope `ui`)")

- [x] 11.1 The retrofit of Files web to "Files and search" is planned by `files-web-frame`; this change starts none of it, and it is distinct from the iPad Files work in mobile-apps group 31; check: the README names `files-web-frame` for Files web. Proof: the register row "Files web" names `files-web-frame`.
- [x] 11.2 Previews in Files rows need a shared thumbnail step used by both Photos and Files, not a second Files-owned one; check: a change that names both modules exists before either builds it. Proof: `openspec/changes/shared-thumbnails` names Files and Photos.

## 12. Verify

- [ ] 12.1 Run `openspec validate design-refresh --strict` and the link check; each implementing pull request runs the checks of its own scope, and CI coordinates the full set.

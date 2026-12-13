# Tasks

Each group is one PR (< ~500 changed lines). This change adds no feature work: every group below sequences work that an existing group owns, and names the check that proves the group done. A group starts only after the board for its surface exists (see the `design-process` spec); the check named first is the failing check to write or run first.

## 1. Surface register and boards section (scope `openspec`)

- [ ] 1.1 Add the "Boards" section to `docs/design/README.md` with the status register; check: `openspec validate design-refresh --strict` and a relative-link check that every link in the changed files resolves.
- [ ] 1.2 Name the owning task group beside each surface and mark each `blocked-on-implementation-prerequisite` surface with the group it waits on; check: every `Requires:` line in this file names a group and title that exist in `openspec/changes/<change>/tasks.md`.
- [ ] 1.3 Resolve the open references below before any group that depends on them starts; check: each is replaced by a real group or removed.
  - TODO-REQUIRES: the owning decision for persisted mobile data (the brief calls it D7; mobile-apps D7 is Android scheduling).
  - TODO-REQUIRES: the Home and Music groups in the General app (mobile-apps groups 25 and 26 are the shell and links; music 25 and 26 are the client and web library).
  - TODO-REQUIRES: the tablet Albums group (mobile-apps groups 30 and 32 are the shared iPad layout and the iPad Photos grid and viewer).
  - TODO-REQUIRES: a web sign-in UI group (client-architecture group 13 is the BFF sign-in, not a screen).

## 2. Token path for new motifs (scope `ui`)

Requires: client-architecture group 2 ("Design tokens: source and generator")

- [ ] 2.1 For each new motif (arch motif, date chips, filled rows, the queue, Android variants), list the tokens it reuses and the tokens it adds; check: `make tokens-check` fails when `tokens.json` and the generated CSS and Dart differ.
- [ ] 2.2 Add each new value to `docs/design/tokens.json` with a `$description` that names its contrast pairs, and regenerate in the same pull request; check: `make tokens` leaves no diff, and the contrast check passes in both themes.
- [ ] 2.3 Promote a mobile component into `stube_ui` on its second consumer, and no later than the fourth; check: `make check-dart-visuals` and the component's widget tests in light and dark at text scale 1x and 2x.

## 3. Photos phone: retrofit (scopes `app-photos`, `ui`)

Requires: mobile-apps group 17 ("Photos app: onboarding (scope `app-photos`)")

- [ ] 3.1 Bring connect, sign-in and signed-in to their boards; check: widget tests for each screen at 320 dp with text scale 2x (no overflow), 48 dp targets, and semantics and focus on the result or error.
- [ ] 3.2 Keep the retrofit separate from sign-in and server-switch behaviour; check: the pull request touches only presentation, and `flutter test` for the app passes unchanged.

## 4. Photos phone: designed journey (scopes `app-photos`, `ui`)

Requires: mobile-apps group 17 ("Photos app: onboarding (scope `app-photos`)"); mobile-apps group 18 ("Photos app: backup status, errors and notifications (scope `app-photos`)"); mobile-apps group 19 ("stube_photos: timeline and search (scope `app-photos`)"); mobile-apps group 21 ("stube_photos: albums and NativeModule (scope `app-photos`)"); mobile-apps group 20 ("stube_photos: viewer and share (scope `app-photos`)")

- [ ] 4.1 Welcome and permissions, then the backup interruption screen, built to their boards in group order 17, 18, 19, 21, 20; check: the acceptance matrix of the `design-process` spec, reported in each pull request.
- [ ] 4.2 Library, select, name and album built to their boards; check: the same matrix, plus the shared-view invariants for any screen that shows places or faces.
- [ ] 4.3 Backup copy states what each platform does (Android jobs; iOS 26 and later; iOS 17 to 25); check: a widget test per platform branch.

## 5. Photos phone: boards needed first

Requires: mobile-apps group 18 ("Photos app: backup status, errors and notifications (scope `app-photos`)"); mobile-apps group 19 ("stube_photos: timeline and search (scope `app-photos`)"); mobile-apps group 20 ("stube_photos: viewer and share (scope `app-photos`)")

- [ ] 5.1 Commission boards for start-date counts, continue on this device, failed, retry, processing and not-backed-up states, the pause notification, search, and info and share; check: each surface is `designed` in the README and the board is named there.
- [ ] 5.2 Build only after the matching board exists; check: the pull request names the board and reports the acceptance matrix.
- [ ] 5.3 Mark share `blocked-on-implementation-prerequisite` until the sharing backend exists; check: no member or invitation UI in the pull request.

## 6. Photos web (scope `ui`)

Requires: photos group 22 ("Web UI: viewer, selection and albums (scope `ui`)"); photos group 23 ("Web UI: map, people, search, shared album and phone layout (scope `ui`)")

- [ ] 6.1 Build the desktop album and the cover menu to their boards; check: Playwright at 1440, 1280, 712 and 390 px and a keyboard-only pass.
- [ ] 6.2 Commission boards for map, people, mobile web and share; check: each is `designed` in the README before its screen is built.

## 7. Shell and background surfaces (scope `ui`)

Requires: client-architecture group 19 ("Window manager"); client-architecture group 23 ("Keyboard model and accessibility"); client-architecture group 26 ("Compact mode"); client-architecture group 25 ("Background surfaces and mini-player host"); music group 27 ("Web UI: player, queue and mini-player background surface"); command-palette group 4 ("Palette UI and entry points")

- [ ] 7.1 Build or retrofit the window manager, keyboard model, compact mode and background surfaces to their boards; check: the acceptance matrix and the existing keyboard tests of each group.
- [ ] 7.2 Build the Music mini-player and the command palette search board to their boards; check: Playwright at the four widths and contrast in both themes.
- [ ] 7.3 Run a desktop-shell design round before any desktop-shell group is restyled; check: the desktop-shell surfaces are listed in the README with a status.

## 8. General app and tablet (scopes `ui`, `app-photos`, `music`)

Requires: mobile-apps group 25 ("General app: shell, module index and household switcher (scope `ui`)"); mobile-apps group 30 ("Shared iPad layout and input (scope `ui`)"); mobile-apps group 32 ("iPad Photos grid and viewer (scope `app-photos`)"); mobile-apps group 33 ("iPad Music library and Now Playing (scope `music`)")

- [ ] 8.1 Home and Music screens in the General app, tablet Albums, and tablet Music to their boards, once the group references in task 1.3 are resolved; check: widget tests at 834 dp and 320 dp with text scale 2x.

## 9. Settings, admin, sign-in and share web (scope `ui`)

Requires: client-architecture group 30 ("Settings app"); client-architecture group 31 ("Admin app: household"); client-architecture group 32 ("Instance storage overview and Admin app: instance"); client-architecture group 38 ("Public share page"); client-architecture group 40 ("Admin app: system, mail and external storage"); client-architecture group 41 ("Household Apps admin: content access")

- [ ] 9.1 Commission boards for each surface, then retrofit it; check: each surface moves from `needs-design` to `designed` before its screen changes.
- [ ] 9.2 The public share page shows no faces, people or location unless the link allows locations; check: a denied-variant test for a link view without the location option.

## 10. Files visual retrofit (deferred)

Requires: mobile-apps group 31 ("iPad Files browser and operations (scope `ui`)")

- [ ] 10.1 No starts in this change. Files stays `shipped-needs-retrofit` and gates nothing; check: the README lists it with that status.

## 11. Verify

- [ ] 11.1 Run `make check` and the `verify` skill; check: both pass, and `openspec validate design-refresh --strict` passes.

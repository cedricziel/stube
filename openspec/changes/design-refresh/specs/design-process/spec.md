# Spec Delta: design-process

## Purpose

Defines how Stube tracks the state of each surface's design, how new visual motifs enter the design system, how visual work is accepted, and which privacy and truthfulness rules every board and screen keeps. It is a process specification: it adds no endpoint, table or component.

## ADDED Requirements

### Requirement: Every surface carries one design status

Every surface listed in the roadmap section of `docs/design/README.md` SHALL carry exactly one status: `designed` (a board exists), `shipped-needs-retrofit` (built to an older look, with a board available), `needs-design` (no board yet) or `blocked-on-implementation-prerequisite` (a board exists, but a named task group must land first). The README SHALL name that group beside a blocked surface.


#### Scenario: A surface has no board

- **WHEN** a surface is `needs-design`
- **THEN** UI work on it does not start until its board exists, and the status moves to `designed` in the same change that adds the board reference

#### Scenario: A surface waits on another group

- **WHEN** a board exists for sign-in but the group that provides the sign-in flow has not landed
- **THEN** the surface is `blocked-on-implementation-prerequisite` and the README names that group

#### Scenario: An unlisted surface

- **WHEN** a person proposes UI work on a surface that has no status in the README
- **THEN** the proposal adds the surface to the README with a status before any screen code is written

### Requirement: A retrofit never gates unrelated work

A `shipped-needs-retrofit` surface SHALL be tracked as a task, and SHALL NOT block a pull request that does not change that surface. A pull request that changes a retrofit surface SHALL either bring it to its board or leave the surface's status unchanged and say so.

#### Scenario: Unrelated PR near an old screen

- **WHEN** a pull request adds a Music queue row while the Files browser is `shipped-needs-retrofit`
- **THEN** review does not ask for the Files browser to be restyled

#### Scenario: A PR touches a retrofit surface

- **WHEN** a pull request changes the Photos sign-in screen, which is `shipped-needs-retrofit`
- **THEN** the description either shows the screen matches its board or states that the status is unchanged

### Requirement: New visual motifs enter through the tokens

A new visual motif (the arch motif, date chips, filled rows, the queue, Android variants) SHALL be expressed as tokens in `docs/design/tokens.json`. The generated CSS and Dart output SHALL be regenerated in the same pull request, and the contrast check SHALL be re-run for both themes. A motif SHALL reuse the existing semantic colours and Atkinson Hyperlegible.


#### Scenario: Date chips need a colour pair

- **WHEN** the date chip needs a background and text colour that the semantic colours already provide
- **THEN** the pull request reuses those tokens and adds none

#### Scenario: A motif needs a new value

- **WHEN** the arch motif needs a radius that no token holds
- **THEN** the value is added to `tokens.json`, `make tokens` regenerates the CSS and Dart output in the same pull request, and `make tokens-check` passes

#### Scenario: A literal value in a screen

- **WHEN** a screen sets a colour, text size or inset as a literal instead of a token
- **THEN** the existing visual checks (`make check-dart-visuals` for Flutter, the web lint for the shell) fail the pull request

### Requirement: Shared mobile components are promoted on later consumers

A mobile component SHALL stay local to its first screen, SHALL be promoted into `stube_ui` when a second screen needs it, and SHALL be promoted no later than the fourth consumer, following the `ui-components` skill.

#### Scenario: Second consumer of a mobile component

- **WHEN** the General app needs a component that only the Photos app has used
- **THEN** the component is promoted into `stube_ui` as one implementation with variants, and the Photos app switches to it

### Requirement: Visual acceptance uses one matrix

A screen built to a board SHALL be accepted against one matrix, in addition to the acceptance its owning change defines: Day and Evening themes; Flutter at 320, 390 and 430 dp at text scale 1x and 2x on iOS and Android, and a tablet at 834 dp; web through Playwright at 1440, 1280, 712 and 390 px; keyboard focus; contrast; VoiceOver and TalkBack. The matrix SHALL point at mobile-apps groups 28, 29 and 34, photos group 24 and client-architecture group 37, and SHALL NOT restate their steps.


#### Scenario: A phone screen is accepted

- **WHEN** a phone screen is proposed for merge
- **THEN** its description reports the Day and Evening result at 320 dp with text scale 2x showing no overflow, 48 dp targets, and the semantics and focus move to a result or error

#### Scenario: A web screen is accepted

- **WHEN** a web screen is proposed for merge
- **THEN** its description reports a Playwright run at 1440, 1280, 712 and 390 px and a keyboard-only pass

#### Scenario: A check is not available

- **WHEN** a device or screen reader result cannot be produced in CI
- **THEN** the description says which check was not run, and the group's acceptance names the manual checklist that covers it

### Requirement: Boards and screens keep the privacy and truthfulness invariants

Every board and every screen built from one SHALL keep the invariants below, and a board that breaks one SHALL be sent back to the designer. They concern Photos and sharing views (XMP pairing, library-only paths, faces and places), the truth of what a screen offers (no sharing UI ahead of its backend, background copy that matches the platform) and input rules (the device name).


#### Scenario: A shared album board shows a map

- **WHEN** a board for a link view shows place names while the album's `link_show_location` option is off, or on a single-asset link
- **THEN** the board is sent back, and the screen shows no location

#### Scenario: A person without the library relation

- **WHEN** a link principal or a caller who lacks the `library` relation on a source opens an asset's info
- **THEN** the info view shows no file path, source file or folder, because the photos design gives those only to callers who hold `library`

#### Scenario: A link visitor sees people

- **WHEN** a board for a link view lists faces or people
- **THEN** the board is sent back, because a link principal gets 404 for faces and persons

#### Scenario: Sharing before its backend

- **WHEN** a board for album share lists members and invitations while albums are owner-only
- **THEN** the surface is `blocked-on-implementation-prerequisite` and no member UI is built

#### Scenario: A sidecar from another space

- **WHEN** an XMP sidecar sits in a space different from its asset's
- **THEN** the asset's info does not show the sidecar's metadata

#### Scenario: Background copy on iOS

- **WHEN** the backup status screen runs on iOS 17 to 25
- **THEN** it does not promise that the first backup continues after the app is closed

#### Scenario: Persisted data in a board

- **WHEN** a board needs data kept on the phone
- **THEN** it cites the decision that owns persisted mobile data and does not define its own model

#### Scenario: A device name with a path separator

- **WHEN** a person enters a device name that Files would refuse as a folder name
- **THEN** the field shows the same refusal before the name becomes the folder `Photos/<device name>`

#### Scenario: Background copy on Android

- **WHEN** the backup status screen runs on Android
- **THEN** it describes scheduled jobs, not a continued task

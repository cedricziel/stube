# Spec Delta: design-process

## Purpose

Defines how Stube records what exists, what is designed and what depends on what, how new visual motifs enter the design system, which targets visual work is checked against, and which privacy and truthfulness rules every board and screen keeps. It is a process specification: it adds no endpoint, table or component.

## ADDED Requirements

### Requirement: A surface records implementation, board and dependencies apart

Each surface in the register of `docs/design/README.md` SHALL state three separate facts: its implementation (shipped, partly built with the built part named, or not built), its board (a named round 4 board, the interactive journey, or none), and its dependencies, split into references that do not block it and blockers that must land first. Every combination SHALL be allowed.

#### Scenario: Shipped with no board

- **WHEN** a surface exists in code and no board covers it
- **THEN** the register shows it as shipped with board none, and nothing in the process blocks work on it

#### Scenario: A board for something not built

- **WHEN** a board exists for a screen whose group has no ticked task
- **THEN** the register shows the board and marks the implementation not built

#### Scenario: A retrofit with a reference

- **WHEN** a Photos phone screen exists and mobile-apps group 17 is unfinished
- **THEN** group 17 is listed as a reference, and retrofitting the existing screen does not wait on it

### Requirement: An implementation label needs evidence

A surface SHALL be labelled shipped or partly built only when its source exists on `main` and the tasks of its owning group, or of a supporting group, are ticked for that part. A board, a spec or unticked tasks SHALL NOT count as evidence. A surface whose source is absent SHALL be labelled not built, even when its group is planned.

#### Scenario: A planned group

- **WHEN** a group is planned, has no ticked task and has no source on `main`
- **THEN** its surface is labelled not built

#### Scenario: Part of a group exists

- **WHEN** only a phone bottom tab bar of a larger web group is built
- **THEN** the surface is labelled partly built and the register names the tab bar

### Requirement: No blanket design gate

Work built from the existing `ui-components` and tokens SHALL NOT need a board, a README entry, a matrix run or a design review. A retrofit SHALL be tracked as a task and SHALL NOT block a pull request that does not change that surface. New design work SHALL apply only to the surfaces it affects.

#### Scenario: A feature from existing components

- **WHEN** a pull request builds a settings page from existing components and no board covers it
- **THEN** it needs no board and no register entry to merge

#### Scenario: Unrelated pull request near an old screen

- **WHEN** a pull request adds a Music queue row while the Files browser awaits a retrofit
- **THEN** review does not ask for the Files browser to be restyled

### Requirement: New visual motifs enter through the tokens

A new visual motif (the arch motif, date chips, filled rows, the queue, Android variants) SHALL be expressed as tokens in `docs/design/tokens.json`, with the generated CSS and Dart output regenerated in the same pull request and the contrast check re-run for both themes. A motif SHALL reuse the existing semantic colours and Atkinson Hyperlegible. A shared mobile component SHALL be promoted into `stube_ui` on its second consumer, following the `ui-components` skill.

#### Scenario: Date chips need a colour pair

- **WHEN** the date chip needs a background and text colour that the semantic colours already provide
- **THEN** the pull request reuses those tokens and adds none

#### Scenario: A motif needs a new value

- **WHEN** the arch motif needs a radius that no token holds
- **THEN** the value is added to `tokens.json`, `make tokens` regenerates the CSS and Dart output in the same pull request, and `make tokens-check` passes

#### Scenario: A literal value in a screen

- **WHEN** a screen sets a colour, text size or inset as a literal instead of a token
- **THEN** the existing visual checks (`make check-dart-visuals` for Flutter, the web lint for the shell) fail the pull request

#### Scenario: Second consumer of a mobile component

- **WHEN** the General app needs a component that only the Photos app has used
- **THEN** the component is promoted into `stube_ui` as one implementation with variants, and the Photos app switches to it

### Requirement: Visual checks use stated targets

Widths of 320, 390 and 430 dp for Flutter, 834 for tablet, and 1440, 1280, 712 and 390 px for the web SHALL be targets that a screen is built to, in Day and Evening themes. Manual VoiceOver and TalkBack checks SHALL happen at the milestones of the owning groups (mobile-apps groups 28, 29 and 34, photos group 24, client-architecture group 37), not on every pull request, and this requirement SHALL NOT restate their steps.

#### Scenario: A phone screen at the compact target

- **WHEN** a phone screen is proposed for merge
- **THEN** its tests show no overflow at 320 dp with text scale 2x in both themes, with 48 dp targets and focus moved to a result or error

#### Scenario: A screen reader check is not run

- **WHEN** a screen reader result is not produced for a pull request
- **THEN** the pull request is not blocked, and the owning group's milestone checklist covers it

### Requirement: Boards and screens keep the privacy and truthfulness invariants

Every board and every screen built from one SHALL keep the invariants below, and a board that breaks one SHALL be sent back to the designer. They concern the Photos and sharing views, what a screen may promise, and input rules.

#### Scenario: Link views show no faces or people

- **WHEN** a board for a link view lists faces or people
- **THEN** the board is sent back, because a link principal is denied faces and persons (photo-intelligence face recognition)

#### Scenario: Single-asset links show no location

- **WHEN** a board for a single-asset link shows a location or place name, even with the album location option on
- **THEN** the board is sent back, because a single-asset link principal never sees location, place names or faces (photos library)

#### Scenario: An album link shows a location

- **WHEN** a board for an album link shows a location while `link_show_location` is off
- **THEN** the board is sent back, because that option defaults to off and governs album links only

#### Scenario: A caller without the library relation

- **WHEN** a link principal or a caller without the `library` relation opens an asset's info
- **THEN** no file path, source file or folder appears, because the photos design gives those only to callers who hold `library`

#### Scenario: A sidecar with no known space

- **WHEN** an XMP sidecar has no known Files space (`space_id` NULL) or sits in another space
- **THEN** it pairs with nothing and its metadata is not shown (photos design D3, ingestion; XMP space pairing SA-1 to SA-4)

#### Scenario: Sharing before its backend

- **WHEN** a board lists share links or invitations by address while share links are not built
- **THEN** no link or invitation UI is built; albums are shared with household members, and links wait for authorization group 11

#### Scenario: Persisted data in a board

- **WHEN** a board needs data kept on the phone
- **THEN** it follows mobile-apps D5 (local store and sync cursors) and D6 (the backup ledger) and defines no model of its own

#### Scenario: Network policy copy

- **WHEN** a screen describes the network policy on Android
- **THEN** it says Wi-Fi only is the default, a metered Wi-Fi network counts as cellular, and roaming never uploads (mobile-apps D7)

#### Scenario: Scheduled and user-started backup on Android

- **WHEN** a screen describes Android backup
- **THEN** it keeps scheduled backup (periodic and new media) apart from "Back up now" and the first backup, which run as a user-initiated data transfer job with a progress notification on Android 14 and later, and as a foreground service of type `dataSync` on Android 10 to 13 (D7)

#### Scenario: Backup copy on iOS

- **WHEN** a screen describes the first backup or "Back up now" on iOS
- **THEN** it follows D8: a continued processing task on iOS 26 and later, and the foreground and then a background session on iOS 17 to 25

#### Scenario: A device name that Files would refuse

- **WHEN** a person enters a device name that Files would refuse as a folder name
- **THEN** the field shows the same refusal before the name becomes the folder `Photos/<device name>`

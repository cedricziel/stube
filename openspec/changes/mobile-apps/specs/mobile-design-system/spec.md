# Spec Delta: mobile-design-system

## Purpose

Gives both Flutter apps and native module packages one look and one set of accessible components, built only from the generated design tokens, so the phone apps match the web desktop and no app hard-codes visual values.

## ADDED Requirements

### Requirement: The theme comes from generated tokens

`stube_ui` SHALL build `ThemeData` for light and dark mode and a `StubeTokens` theme extension only from client-architecture's generated `stube_tokens` package, and apps and module packages SHALL read colours, type, spacing, radius, elevation and motion only through them. The generated file SHALL NOT be edited by hand.

#### Scenario: Token change

- **WHEN** the token source changes the primary colour role and the pipeline regenerates `stube_tokens`
- **THEN** both apps pick up the new colour without code changes

#### Scenario: Hard-coded colour

- **WHEN** a pull request adds `Color(0xFF…)` in an app or in `stube_photos`
- **THEN** the visuals check in `make check` fails and names the file

#### Scenario: Dark mode

- **WHEN** the phone switches to dark mode
- **THEN** the apps and the hosted web modules switch to the dark token values

### Requirement: Shared components cover every screen state

`stube_ui` SHALL provide components for the empty, loading, offline, problem and populated states, and every app screen SHALL use them for those states.

#### Scenario: Empty timeline

- **WHEN** a household has no photos
- **THEN** the timeline shows `StubeEmptyState` with a message and, in the Photos app, a "Set up backup" action

### Requirement: Problems are shown from their type, title and detail

`StubeProblemView` SHALL render a problem's `title` and `detail` and choose its icon and actions by problem `type`, never by status code alone, and SHALL show the `trace_id` extension when present.

#### Scenario: Forbidden

- **WHEN** a screen receives 403 `urn:stube:problem:forbidden` with title "Forbidden"
- **THEN** it shows the title, a "No access" icon and no retry button

#### Scenario: Rate limited

- **WHEN** a screen receives 429 `urn:stube:problem:rate-limited` with `Retry-After: 30`
- **THEN** it shows the title and a retry button that is enabled after 30 seconds

### Requirement: A long title in a bar stands on two lines
A bar title that does not fit one line SHALL take two in the smaller title style. At 1.3x and 2x text the words SHALL neither be cut off nor overlap: the bar grows, or a bar of fixed height draws them smaller. A name inside a title MAY end in an ellipsis after the second line.

#### Scenario: A long German page title
- **WHEN** a page titled „Von einem anderen Gerät beenden“ is shown on a phone at 2x text
- **THEN** all of the title is in the bar, and the page starts below it

### Requirement: Components are accessible

Every interactive `stube_ui` component SHALL have a semantics label, a touch target of at least 48 by 48 logical pixels, text contrast meeting WCAG 2.2 AA for its token roles, support text scaling to 200% without clipping, and honour reduce-motion.

#### Scenario: Screen reader on the media grid

- **WHEN** a screen reader focuses a photo in `StubeMediaGrid`
- **THEN** it announces the capture date and "video" for videos, and selection mode announces the selected state

#### Scenario: Large text

- **WHEN** the system text scale is 200%
- **THEN** settings tiles wrap their text and nothing is clipped, as verified by golden tests

#### Scenario: A page at large text on a narrow phone

- **WHEN** a page or a question is shown 320 wide with text at 200%
- **THEN** no text is cut short or broken inside a word, the page scrolls, buttons that do not fit below the words follow them in the same scroll, and a label that wraps keeps room inside its button
- **AND** an open keyboard keeps a form's buttons above it

#### Scenario: A server address on a screen

- **WHEN** a screen, a question or a label in a shipped app names a server
- **THEN** the address is shown without `https://` and keeps `http://`, so two addresses that differ only in that still read differently, and when it is wider than its line it breaks after a dot, while a screen reader hears it whole
- **AND** the address that is stored, compared, copied, shared or opened stays complete

#### Scenario: A field to type into

- **WHEN** a shipped app shows a field to type into
- **THEN** the field is boxed, while a search or filter field keeps its single line

#### Scenario: One short question

- **WHEN** a person is asked for the server's address or an invitation link on a tall phone
- **THEN** the action comes right after the field, and stays there while the keyboard is open if there is room, otherwise above the keyboard

### Requirement: Primary workflows support touch, keyboard, and pointer

Primary workflows SHALL expose visible action controls for touch, keyboard, and pointer input. Across resize, keyboard focus SHALL stay visible on the same control or move to the corresponding visible control. Screen readers SHALL announce selection changes and relevant playback state.

#### Scenario: Keyboard and pointer in a resized window

- **WHEN** the person traverses the app with Tab, navigates a collection with arrows, activates a control with Enter or Space, and dismisses a sheet with Escape after resizing
- **THEN** focus remains visible or returns to the control that opened the sheet, and the same actions are available from pointer clicks and visible touch controls

#### Scenario: Screen reader reports selection and track changes

- **WHEN** a person changes a Files or Photos selection or advances the track in Music
- **THEN** the screen reader announces the updated selection count or the new track title and artist

### Requirement: Navigation icons come from the shared icon set

`StubeIcon` SHALL render every name in `stube_tokens`' generated icon set from its SVG source, and a module's `NavEntry.icon` SHALL be rendered through it, falling back to a generic module icon for unknown names.

#### Scenario: Unknown icon name

- **WHEN** a module declares `NavEntry.icon` `"telescope"` that the icon set does not contain
- **THEN** the General app shows the generic module icon for it

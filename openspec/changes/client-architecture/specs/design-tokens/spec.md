# Spec Delta

## Purpose

Keeps colours, typography, fonts, spacing, motion, sizes, layers and icons in one source, the Claude Design handoff, so the web shell, module UIs and the Flutter apps look and behave as one product, and checks contrast before anything ships.

## ADDED Requirements

### Requirement: Token values come from the design handoff

`docs/design/tokens.json` SHALL be the only place where design values are edited. `make tokens-import` SHALL derive `design/tokens/base`, `semantic.light` (Day `$value`) and `semantic.dark` (Evening `dev.stube.modes` value) from it, and `make tokens-check` SHALL fail when those files differ from a fresh import.

#### Scenario: Handoff changed without import

- **WHEN** `accent` changes in `docs/design/tokens.json` and `design/tokens/` is not re-imported
- **THEN** `make tokens-check` fails naming `color.accent`

#### Scenario: Evening value

- **WHEN** the handoff gives `accent` the Day value `#1b6b62` and the Evening value `#72c6b8`
- **THEN** `semantic.light` holds `#1b6b62` and `semantic.dark` holds `#72c6b8` for `color.accent`

#### Scenario: Hand-written file shadows the handoff

- **WHEN** `shell.tokens.json` defines `color.accent`
- **THEN** `make tokens-check` fails naming the file and the token

#### Scenario: Hard-coded colour

- **WHEN** a shell or `@stube/ui` stylesheet uses a literal colour value instead of a token custom property
- **THEN** the lint step of `make web-check` fails naming the file and line

### Requirement: Semantic roles are complete in every theme

Every role of the handoff and of the hand-written shell tokens SHALL resolve to a value in the light, dark and more-contrast themes, without alias cycles.

#### Scenario: Role missing in dark

- **WHEN** a contrast-more override aliases `color.ink-strong`, which no file defines
- **THEN** `make tokens-check` fails naming the role and the theme

#### Scenario: Alias cycle

- **WHEN** two tokens refer to each other
- **THEN** `make tokens-check` fails naming both

### Requirement: Tokens generate CSS, TypeScript and Dart

`make tokens` SHALL generate CSS custom properties with the handoff's names (`color.surface-raised` → `--surface-raised`) per theme, typography classes, TypeScript names and values, and a pure Dart package `stube_tokens`, and `make tokens-check` SHALL fail when committed outputs differ.

#### Scenario: Dark scheme from the system

- **WHEN** the operating system prefers a dark scheme and the person left the theme on "system"
- **THEN** `--surface` resolves to the Evening value

#### Scenario: Explicit light theme

- **WHEN** the root element has `data-theme="light"` and the system prefers dark
- **THEN** the CSS custom properties resolve to the Day values

#### Scenario: Dart values match

- **WHEN** a token's light value is `#1b6b62`
- **THEN** the generated Dart field `StubeColors.light.accent` is `0xFF1B6B62`

#### Scenario: Stale outputs

- **WHEN** a token source changes and the generated files are not regenerated
- **THEN** `make tokens-check` fails naming the stale file

### Requirement: Contrast is checked per theme

The token check SHALL compute WCAG 2.x contrast for every pair in `design/tokens/contrast-pairs.json`, which lists every text and ground pair named in a handoff `$description`, in every theme, and fail below 4.5:1 for text pairs and 3:1 for non-text pairs such as `focus`, `line-strong` and `glow` marks.

#### Scenario: Weak secondary text

- **WHEN** `ink-muted` on `surface-sunken` reaches 3.9:1 in the dark theme
- **THEN** `make tokens-check` fails naming the pair, the theme and the ratio

### Requirement: Fonts are self-hosted

The shell SHALL serve Atkinson Hyperlegible Next and Atkinson Hyperlegible Mono as vendored woff2 files from its own origin with the OFL licence beside them, and `make tokens-check` SHALL fail when a file's SHA-256 differs from `fonts.lock.json`.

#### Scenario: No font CDN

- **WHEN** the desktop loads
- **THEN** every font request goes to `/assets/` on the same origin

#### Scenario: Swapped font file

- **WHEN** a vendored woff2 file is replaced by another file
- **THEN** `make tokens-check` fails naming the file

### Requirement: Icons come from one registry

Icons SHALL be Lucide icons (ISC) mapped by name in `design/icons/icons.json`, or custom 24×24 SVGs in `design/icons/custom/` for names Lucide lacks; generation SHALL draw them with `currentColor` at stroke 1.75, refuse scripts, event attributes, literal colours and external references, and produce a web sprite with a TypeScript name type, the Rust list of icon names, and Dart SVG sources.

#### Scenario: Script in an icon

- **WHEN** a custom icon file contains a `<script>` element or an `onload` attribute
- **THEN** `make tokens-check` fails naming the file

#### Scenario: Unknown Lucide name

- **WHEN** `icons.json` maps `files` to a name the pinned Lucide release lacks
- **THEN** `make tokens-check` fails naming `files` and the Lucide name

#### Scenario: Unknown icon in code

- **WHEN** shell code renders an icon named `filez`
- **THEN** type checking fails because `filez` is not an icon name

### Requirement: Module icons must exist in the registry

The server SHALL refuse to start when a module's navigation entry names an icon that is not in the icon registry.

#### Scenario: Unknown nav icon

- **WHEN** module `notes` declares the nav icon `notebook-fancy` that the registry lacks
- **THEN** startup fails naming `notes` and the icon name

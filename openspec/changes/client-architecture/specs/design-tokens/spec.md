# Spec Delta

## Purpose

Keeps colours, typography, spacing, motion, sizes, layers and icons in one source so the web shell, module UIs and the Flutter apps look and behave as one product, and checks contrast before anything ships.

## ADDED Requirements

### Requirement: Tokens have one source in the DTCG format

Design tokens SHALL live only in `design/tokens/` in the W3C Design Tokens Community Group format, with a base file and semantic files for light, dark and more-contrast themes. Apps and modules SHALL read tokens only from the generated outputs.

#### Scenario: Hard-coded colour

- **WHEN** a shell or `@stube/ui` stylesheet uses a literal colour value instead of a token custom property
- **THEN** the lint step of `make web-check` fails naming the file and line

### Requirement: Semantic roles are complete in every theme

Every semantic role (surface, content, border, accent, status, selection, focus, window, dock, drop target, snap preview, typography, space, radius, shadow, motion, size, layer, breakpoint) SHALL resolve to a value in the light, dark and more-contrast themes, without alias cycles.

#### Scenario: Role missing in dark

- **WHEN** `semantic.dark` lacks a value for `color.window.titlebar-active` that `base` does not provide
- **THEN** `make tokens-check` fails naming the role and the theme

#### Scenario: Alias cycle

- **WHEN** two tokens refer to each other
- **THEN** `make tokens-check` fails naming both

### Requirement: Tokens generate CSS, TypeScript and Dart

`make tokens` SHALL generate CSS custom properties per theme (selected by `data-theme`, `data-contrast` and the matching media queries), TypeScript names and values, and a pure Dart package `stube_tokens`, and `make tokens-check` SHALL fail when committed outputs differ.

#### Scenario: Dark scheme from the system

- **WHEN** the operating system prefers a dark scheme and the person left the theme on "system"
- **THEN** the CSS custom properties resolve to the dark values

#### Scenario: Explicit light theme

- **WHEN** the root element has `data-theme="light"` and the system prefers dark
- **THEN** the CSS custom properties resolve to the light values

#### Scenario: Dart values match

- **WHEN** a token's light value is `#1A1C1E`
- **THEN** the generated Dart constant for it is `0xFF1A1C1E`

#### Scenario: Stale outputs

- **WHEN** a token source changes and the generated files are not regenerated
- **THEN** `make tokens-check` fails naming the stale file

### Requirement: Contrast is checked per theme

The token check SHALL compute WCAG 2.x contrast for every pair in `design/tokens/contrast-pairs.json` in every theme and fail below 4.5:1 for text pairs and 3:1 for non-text pairs such as focus rings, strong borders and status colours.

#### Scenario: Weak secondary text

- **WHEN** `content.secondary` on `surface.base` reaches 3.9:1 in the light theme
- **THEN** `make tokens-check` fails naming the pair, the theme and the ratio

### Requirement: Icons come from one registry

Icons SHALL be 24×24 SVG files in `design/icons/` that use `currentColor` and contain no scripts, event attributes or external references; generation SHALL produce a web sprite with a TypeScript name type, the Rust list of icon names, and Dart SVG sources.

#### Scenario: Script in an icon

- **WHEN** an icon file contains a `<script>` element or an `onload` attribute
- **THEN** `make tokens-check` fails naming the file

#### Scenario: Unknown icon in code

- **WHEN** shell code renders an icon named `filez`
- **THEN** type checking fails because `filez` is not an icon name

### Requirement: Module icons must exist in the registry

The server SHALL refuse to start when a module's navigation entry names an icon that is not in the icon registry.

#### Scenario: Unknown nav icon

- **WHEN** module `notes` declares the nav icon `notebook-fancy` that the registry lacks
- **THEN** startup fails naming `notes` and the icon name

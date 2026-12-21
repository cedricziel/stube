# Spec Delta

## Purpose

Defines the approved identity shared by Stube's native apps and web shell, including distinct product marks and consistent launch and install surfaces.

## ADDED Requirements

### Requirement: Product marks have an approved canonical source
Stube General and web surfaces MUST use the canonical glazed-tile green Stube mark, a house with an arched doorway, and Photos MUST use its sibling mark, a cloud with a sun behind it and the same doorway. Export generation MUST wait until reviewers approve both small-size legibility and the monochrome silhouette.

#### Scenario: Mark exports are approved before generation
- **WHEN** a contributor prepares to generate platform exports
- **THEN** the canonical source and review record show approval for both small-size legibility and the monochrome silhouette

#### Scenario: A mark fails either approval check
- **WHEN** either product mark has not passed one of the two approval checks
- **THEN** no platform export is accepted as a shippable brand asset

### Requirement: Native app identity is consistent across launch surfaces
The Photos and General apps MUST use their approved product marks on supported launcher icons and launch surfaces, with platform-required light, dark, adaptive, legacy, tinted, and monochrome variants where supported.

#### Scenario: Photos launches on iOS
- **WHEN** Photos is installed and launched on iOS
- **THEN** the home-screen icon and launch surface show the approved Photos identity, including supported dark or tinted icon treatments

#### Scenario: Photos launches on Android
- **WHEN** Photos is installed or launched on Android
- **THEN** legacy and adaptive launcher icons use the approved Photos identity, Android 13 and later monochrome icons use its approved silhouette, and the API 31+ splash uses the Photos mark

#### Scenario: General launches on a supported native platform
- **WHEN** General is installed or launched on iOS or Android
- **THEN** its launcher icon and launch surface use the canonical Stube identity and supported platform variants

### Requirement: Web brand entry points use the canonical mark
The web shell MUST expose the canonical Stube mark through its SVG, favicon, PNG fallback, touch icon, and install manifest, including both `any` and `maskable` PWA purposes.

#### Scenario: Browser opens the shell
- **WHEN** a browser loads the shell entry document
- **THEN** browser tab and touch-icon metadata resolve to generated assets from the canonical mark

#### Scenario: Browser installs the shell
- **WHEN** a browser reads the web app manifest
- **THEN** it receives valid `any` and `maskable` icons and brand colors from the design tokens

### Requirement: Shell identity and first frame remain coherent
Shell identity entry points and the first visible frame MUST use Stube's canonical identity and render coherently in Day and Evening themes without showing a stale, unbranded, or wrong-product mark.

#### Scenario: Shell starts in Day theme
- **WHEN** the web shell starts with Day selected
- **THEN** its identity entry point and first rendered frame show the canonical Stube mark with the Day surface treatment

#### Scenario: Shell starts in Evening theme
- **WHEN** the web shell starts with Evening selected
- **THEN** its identity entry point and first rendered frame show the canonical Stube mark with the Evening surface treatment

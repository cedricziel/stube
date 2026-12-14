# Proposal

## Why

Stube already has a canonical green tile mark for the web shell, but the General and Photos apps still ship unrelated default artwork and the Photos product mark is not defined. A single approved identity across app icons, launch screens, web entry points and shell startup will make the two apps recognizable while keeping their marks distinct and reproducible.

## What Changes

- Establish the existing glazed-tile green Stube General/web mark as canonical and define a related Photos mark: an ochre arch with a horizon and sun.
- Require design approval of legibility at small sizes and a monochrome silhouette before any export or platform asset generation.
- Replace app and web brand surfaces in dependency order: Photos iOS, Photos Android, General native surfaces, then web SVG, favicon, PNG fallback, touch icon, PWA any/maskable icons, shell identity entry points and startup/first frame in Day and Evening themes.
- Define generated asset provenance and reproducible regeneration; keep the functional icon registry separate, with a narrowly scoped follow-up audit after the Photos album work.

## Capabilities

### New Capabilities

- `product-brand-surfaces`: approved product marks, generated platform exports and consistent app, web and shell identity surfaces.

### Modified Capabilities

None.

## Impact

Design source and generated assets in `docs/design/`, `clients/apps/photos`, `clients/apps/general`, and `web/shell`; focused asset, manifest, native configuration, and startup tests. No REST endpoints, MCP tools or resources are added or changed. This is a cross-client presentation concern, not a core or module capability. No external branding or icon standard fits; platform-specific asset catalog and manifest formats remain the required delivery formats. Non-goals include changing the functional icon registry, Photos album behavior, signing, release workflows, generated runtime data, or other mobile-app task groups.

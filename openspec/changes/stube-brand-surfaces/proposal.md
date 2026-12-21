# Proposal

## Why

Stube has a green tile mark for the web shell, but the General and Photos apps still ship unrelated default artwork and the Photos product mark is not defined. A single approved identity across app icons, launch screens, web entry points and shell startup will make the two apps recognizable while keeping their marks distinct and reproducible.

## What Changes

- Define the Stube mark as a house and its Photos sibling as a cloud with a sun behind it: linen silhouettes with the same arched doorway, an ochre roof or sun, on the glazed-tile green tile. cedricziel selected this pair on 2026-12-21 from a home-and-cloud exploration; it replaces the earlier ochre-arch candidate. The existing `docs/design/stube-mark.svg` is kept unchanged as the legacy copy that the web manifest pins until the web group replaces it.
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

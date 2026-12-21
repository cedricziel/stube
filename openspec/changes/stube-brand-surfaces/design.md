# Design

## Context

There are no main OpenSpec specs yet. `docs/design/stube-mark.svg` is the current green Stube tile, arch, and baseline mark, the legacy copy. `web/shell/vite/pwa.ts` copies it into a generated manifest with one SVG icon, while both Flutter apps contain static PNG launcher icons and splash assets. The functional icon registry in `design/icons/` and `@stube/tokens` serves UI glyphs and is not the product identity source.

## Goals / Non-Goals

**Goals:** Define one reviewed source for the Stube mark and one related Photos mark; generate required native and web renditions reproducibly; replace brand entry points and verify launch presentation in both web themes.

**Non-Goals:** Change app workflows, Photos album work, functional UI glyphs, signing, release distribution, or API behavior. The final group is a limited audit of registry references after the album work; it does not redesign or expand that registry.

## Decisions

- The canonical marks are two editable SVGs: `docs/design/stube-mark-candidate.svg` (a house with an ochre roof and an arched doorway) and `docs/design/photos-mark-candidate.svg` (a cloud with a sun behind it and the same doorway). Layers whose id starts with `cut` are punched out of one-colour and transparent renditions. `docs/design/stube-mark.svg` stays byte-identical as the legacy copy the web manifest pins (`web/shell/vite/pwa.ts` checks its digest); the web group replaces that pin when it adopts the house mark. The approval validator covers the two candidates, not the legacy file.
- Treat small-size legibility and monochrome silhouette approval as a hard pre-export gate. Review source art in representative launcher, toolbar, favicon, adaptive-mask, and monochrome sizes; record approval alongside the sources. A failed review returns to vector design and does not produce replacements.
- Keep authoring sources editable SVG and store review evidence as lightweight design documentation. Generate PNGs and platform catalogs from these sources using a repository-pinned deterministic tool and a checked-in command. Record source path, generator version, and command; CI fails on stale generated files. Do not edit generated PNGs by hand.
- Generate platform-specific bundles from the same product source: iOS app icon variants with supported appearance/tint configuration and splash imagery; Android legacy density icons, adaptive foreground/background, API 31+ splash and API 33+ monochrome; web favicon, touch icon, PNG fallback and manifest `any`/`maskable` entries. Respect each platform's safe area and mask rather than stretching one raster size.
- Preserve implementation order as reviewable groups: (1) Photos iOS, (2) Photos Android, (3) General iOS and Android, (4) web head metadata, PWA assets, shell identity entry points and first frame, and (5) the limited functional registry audit. Each group stays below roughly 500 changed text lines and can be reviewed and validated alone.
- Keep album functionality work independent. Group 5 starts only after the Photos album implementation group is complete on main; it checks only whether album-related UI has incorrectly used product identity artwork where a functional glyph is required, and records findings without folding album changes into this proposal.
- Use focused checks per group: source approval and generator checks; iOS catalog completeness and image dimensions; Android manifest/resource mapping and density/adaptive/monochrome coverage; web entry metadata and manifest purposes; and web startup screenshots or browser tests under Day and Evening. An asset checker regenerates every output and compares it with the committed file: byte-for-byte for text, and by decoded pixels for PNGs, because the compressed stream depends on the installed zlib while the pixels do not. A malformed committed PNG is reported as stale.

## Risks / Trade-offs

- [A mark may read poorly as a favicon or OS monochrome icon] → Require actual size and silhouette approval before generating any platform asset, and keep independent compact variants where a literal scaled mark fails.
- [Platform catalog formats vary by OS version] → Declare the supported variants in the design source and validate every referenced resource; retain legacy Android PNGs as well as adaptive icons.
- [Generator drift can create noisy binaries] → Pin its version, document one regeneration command, and fail focused checks when committed output differs from regeneration.
- [Brand work can collide with active Photos album implementation] → Keep album functionality out of this change and defer only the small registry audit until that work lands.

## Migration Plan

Land the ordered implementation groups independently. No data migration or server rollout is required. Each group replaces only its corresponding existing static assets or shell references and can be reverted by restoring that group's assets and metadata. The source approval record remains the source of truth for subsequent regeneration.

# Tasks

Each implementation group is independently reviewable and targets fewer than 500 changed text lines. Tests named in a task are written and observed failing before production asset generation or metadata changes. No task edits `openspec/changes/mobile-apps/`.

## 1. Photos iOS identity (scope `app-photos`)

- [x] 1.1 Add an approval record for both canonical marks covering small-size legibility and monochrome silhouette; prove exports are gated with `scripts/tests/test_brand_assets.py::test_exports_require_approved_small_and_monochrome_review`.
- [x] 1.2 Add the pinned deterministic SVG export command and source provenance; prove regeneration is reproducible with `scripts/tests/test_brand_assets.py::test_generated_assets_match_pinned_regeneration`.
- [x] 1.3 Generate Photos iOS app icon and launch assets from the approved cloud-and-sun Photos mark, including supported dark and tinted appearance metadata; prove with `clients/apps/photos/test/brand_assets_test.dart::photos_ios_icon_slots_and_launch_sources_use_approved_mark` and exact pixel dimensions for every catalog entry.
- [x] 1.4 Run this group’s focused asset checks, `openspec validate stube-brand-surfaces --strict`, and whitespace checks before its PR is complete.

## 2. Photos Android identity (scope `app-photos`)

Requires: stube-brand-surfaces group 1 ("Photos iOS identity (scope `app-photos`)").

- [ ] 2.1 Add a failing resource mapping test `clients/apps/photos/test/brand_assets_test.dart::photos_android_legacy_and_adaptive_resources_are_complete` for all legacy density PNGs and adaptive foreground/background resources, then generate those resources from the approved Photos source.
- [ ] 2.2 For the API 29+ app, add Android 10–11 (API 29–30) branded launch drawable and day/night theme wiring alongside API 31+ splash and API 33+ monochrome resources; prove the legacy launch/theme wiring, manifest/resource references, and monochrome silhouette with `clients/apps/photos/test/brand_assets_test.dart::photos_android_legacy_launch_and_day_night_theme_wiring_are_valid` and `clients/apps/photos/test/brand_assets_test.dart::photos_android_splash_and_monochrome_resources_are_valid`.
- [ ] 2.3 Run this group’s focused asset checks, `openspec validate stube-brand-surfaces --strict`, and whitespace checks before its PR is complete.

## 3. General native identity (scopes `ui`, `app-photos`)

Requires: stube-brand-surfaces group 2 ("Photos Android identity (scope `app-photos`)").

- [ ] 3.1 Add failing completeness checks for General iOS catalog slots and launch assets in `clients/apps/general/test/brand_assets_test.dart::general_ios_icon_slots_and_launch_sources_use_stube_mark`, then regenerate them from the canonical green mark.
- [ ] 3.2 For the API 29+ app, add failing Android resource checks for API 29–30 branded launch drawable and day/night theme wiring, legacy density and adaptive resources, API 31+ splash, and API 33+ monochrome resources in `clients/apps/general/test/brand_assets_test.dart::general_android_legacy_launch_theme_adaptive_splash_and_monochrome_are_complete`, then generate them from the canonical Stube mark.
- [ ] 3.3 Run this group’s focused asset checks, `openspec validate stube-brand-surfaces --strict`, and whitespace checks before its PR is complete.

## 4. Web identity and startup (scope `ui`)

Requires: stube-brand-surfaces group 3 ("General native identity (scopes `ui`, `app-photos`)").

- [ ] 4.1 Add failing shell entry-point coverage in `web/shell/test/brand-assets.test.ts::entry_document_has_favicon_touch_and_png_fallback`, then emit favicon, touch icon, PNG fallback, and source SVG from the canonical mark.
- [ ] 4.2 Add failing manifest coverage in `web/shell/test/pwa.test.ts::manifest_provides_any_and_maskable_brand_icons`, then provide both purposes with token-derived colors and verify generated URLs resolve.
- [ ] 4.3 Add startup identity tests in `web/shell/test/brand-startup.test.ts::first_frame_uses_stube_identity_in_day_and_evening`, then add canonical shell identity entry points and verify Day and Evening first-frame presentation.
- [ ] 4.4 Run this group’s focused asset checks, `openspec validate stube-brand-surfaces --strict`, and whitespace checks before its PR is complete.

## 5. Photos album icon registry audit (scope `ui`)

Requires: stube-brand-surfaces group 4 ("Web identity and startup (scope `ui`)"); mobile-apps group 38 ("Photos app: still preview from owner album contents (scope `app-photos`)")

Complete this group only after mobile-apps group 38 is complete on `origin/main`.

- [ ] 5.1 Inspect album-related app call sites directly for accidental product asset use, and audit functional glyph registry entries; prove product marks stay out of functional icon definitions with `web/tools/tokens/test/icons.test.ts::product_marks_are_not_registered_as_functional_glyphs`. Record any follow-up outside this change; do not edit the mobile-apps change or expand the icon registry.
- [ ] 5.2 Run this group’s focused checks, `openspec validate stube-brand-surfaces --strict`, and whitespace checks before its PR is complete.

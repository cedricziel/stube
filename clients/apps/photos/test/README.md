# Photos screen exports

`screen_export_test.dart` captures settled production widgets at 393 × 852 logical pixels, 3× pixel ratio, light theme, and 1× text scale. It maps the macOS system Arial font at `/System/Library/Fonts/Supplemental/Arial.ttf` to Stube's Atkinson Hyperlegible Next theme family for readable host output. The font is supplied by macOS, is not copied into the repository, and this renderer therefore runs on a Mac host. Captures use the production `AppRoot` and `SignedInScreen` with the shipped theme, with Flutter's debug-only banner disabled.

Captures are real-widget renders using only the app's fake storage, a synthetic Alex account at `https://home.example.org`, synthetic album metadata, and generated synthetic thumbnails. They are not golden baselines or screenshots of a person's account. Routine test runs skip the exporter and write no output.

From `clients/`, choose a screen and an explicit destination. This command regenerates the empty owned-albums state; replace `albums-empty` with `find-your-stube`, `connected-sign-in`, `albums`, or `album-contents` to select another screen:

```sh
PHOTOS_SCREEN_EXPORT_DIR=/tmp/photos-screen-exports /Users/cedricziel/development/flutter/bin/flutter test apps/photos/test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=albums-empty
```

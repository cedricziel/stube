# Photos screen exports

`screen_export_test.dart` captures settled production widgets (393 × 852 unless noted below) logical pixels, 3× pixel ratio, light theme, and 1× text scale. It maps the macOS system Arial font at `/System/Library/Fonts/Supplemental/Arial.ttf` to Stube's Atkinson Hyperlegible Next theme family for readable host output. The font is supplied by macOS, is not copied into the repository, so by default this renderer runs on a Mac host; see Library captures for the font override. It also explicitly loads Flutter's cached `MaterialIcons-Regular.otf` (CC BY 4.0) from `FLUTTER_ROOT` so icon glyphs render in host tests. Run `flutter precache --material` if that font is missing. Captures use the production `AppRoot` and `SignedInScreen` with the shipped theme, with Flutter's debug-only banner disabled.

Captures are real-widget renders using only the app's fake storage, a synthetic Alex account at `https://home.example.org`, synthetic album metadata, and generated synthetic thumbnails. They are not golden baselines or screenshots of a person's account. Routine test runs skip the exporter and write no output.

From `clients/`, choose a screen and an explicit destination. This command regenerates the empty owned-albums state; replace `albums-empty` with `find-your-stube`, `connected-sign-in`, `albums`, `album-contents`, or `album-still-preview` to select another screen:

```sh
PHOTOS_SCREEN_EXPORT_DIR=/tmp/photos-screen-exports "${FLUTTER_BIN:-flutter}" test apps/photos/test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=albums-empty
```

Use a Flutter SDK with its Material Icons font cached and `FLUTTER_ROOT` set (the `flutter` command does this). If `flutter` is not on `PATH`, set `FLUTTER_BIN` to that SDK's `bin/flutter` executable before running the command.

## Library captures

The online Library has six more screens: `library` (390 × 844, two months of synthetic photos with the Older action), `library-320-short` (320 × 480), `library-empty` and `library-error` (390 × 844), and the two still-viewer screens `still-viewer` (390 × 844) and `still-viewer-320-short` (320 × 480). Each still-viewer screen opens the third still of the newest month from the Library and shows the viewer with its back button, the "Still preview" title, the Previous photo and Next photo controls and the "Photo 3 of 7" label, with no Reset zoom control because the photo is not zoomed. They render the production `AppRoot` signed in to the synthetic account, through `support/library_capture_fixture.dart`. `photos_library_capture_test.dart` renders the same fixture in every normal test run and asserts the layout, the navigation, the empty and error states, that every id and string is synthetic, and that no permission or plugin channel is called.

Set `PHOTOS_SCREEN_EXPORT_FONT` to any TrueType font file to replace the macOS Arial default, for example on a Linux host:

```sh
PHOTOS_SCREEN_EXPORT_DIR=/tmp/photos-screen-exports \
PHOTOS_SCREEN_EXPORT_FONT=/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf \
"${FLUTTER_BIN:-flutter}" test apps/photos/test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=library
```

The exporter loads the font under `Roboto` as well as the Stube family, because Material text roles that `StubeTheme` leaves undefined, such as the Library's month and day headings and the navigation labels, fall back to it. Glyph shapes follow the font you pass, so captures from different fonts differ in text width and weight. The committed `library`, `library-320-short`, `library-empty` and `library-error` images in `docs/images/photos-online-library/` were rendered with DejaVu Sans, and the two still-viewer images with the system Arial of a Mac; the "Reproduce the captures" section of `docs/photos-online-library.md` has the loop for each.

# Photos screen exports

`screen_export_test.dart` captures settled production widgets (393 × 852 unless noted below) logical pixels, 3× pixel ratio, light theme, and 1× text scale. It maps the macOS system Arial font at `/System/Library/Fonts/Supplemental/Arial.ttf` to Stube's Atkinson Hyperlegible Next theme family for readable host output. The font is supplied by macOS, is not copied into the repository, so by default this renderer runs on a Mac host; see Library captures for the font override. It also explicitly loads Flutter's cached `MaterialIcons-Regular.otf` (CC BY 4.0) from `FLUTTER_ROOT` so icon glyphs render in host tests. Run `flutter precache --material` if that font is missing. Captures use the production `AppRoot` and `SignedInScreen` with the shipped theme, with Flutter's debug-only banner disabled.

Captures are real-widget renders using only the app's fake storage, a synthetic Alex account at `https://home.example.org`, synthetic album metadata, and generated synthetic thumbnails. They are not golden baselines or screenshots of a person's account. Routine test runs skip the exporter and write no output.

From `clients/`, choose a screen and an explicit destination. This command regenerates the empty owned-albums state; replace `albums-empty` with `find-your-stube`, `connected-sign-in`, `albums`, `album-contents`, `album-still-preview`, or `shared-album-photo` to select another screen:

```sh
PHOTOS_SCREEN_EXPORT_DIR=/tmp/photos-screen-exports "${FLUTTER_BIN:-flutter}" test apps/photos/test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=albums-empty
```

The album screens also take a window and a text size: `--dart-define=PHOTOS_SCREEN_SIZE=320x568 --dart-define=PHOTOS_SCREEN_TEXT=2`.

Use a Flutter SDK with its Material Icons font cached and `FLUTTER_ROOT` set (the `flutter` command does this). If `flutter` is not on `PATH`, set `FLUTTER_BIN` to that SDK's `bin/flutter` executable before running the command.

## Library captures

The online Library has six more screens: `library` (390 × 844, two months of synthetic photos; July has two favourites and one video with a length of 1:23), `library-320-short` (320 × 480), `library-empty` and `library-error` (390 × 844), and the two still-viewer screens `still-viewer` (390 × 844) and `still-viewer-320-short` (320 × 480). Each still-viewer screen opens the third still of the newest month from the Library and shows the viewer with its back button, the date and time the photo was taken as its title, the Previous photo and Next photo controls and the "Photo 3 of 7" label, with no Reset zoom control because the photo is not zoomed. They render the production `AppRoot` signed in to the synthetic account, through `support/library_capture_fixture.dart`. `photos_library_capture_test.dart` renders the same fixture in every normal test run and asserts the layout, the navigation, the empty and error states, that every id and string is synthetic, and that no permission or plugin channel is called.

Set `PHOTOS_SCREEN_EXPORT_FONT` to any TrueType font file to replace the macOS Arial default, for example on a Linux host:

```sh
PHOTOS_SCREEN_EXPORT_DIR=/tmp/photos-screen-exports \
PHOTOS_SCREEN_EXPORT_FONT=/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf \
"${FLUTTER_BIN:-flutter}" test apps/photos/test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=library
```

The exporter loads the font under `Roboto` as well as the Stube family, because Material text roles that `StubeTheme` leaves undefined, such as the Library's month and day headings and the navigation labels, fall back to it. Glyph shapes follow the font you pass, so captures from different fonts differ in text width and weight. The committed images in `docs/images/photos-online-library/` were all rendered with the system Arial of a Mac; the "Reproduce the captures" section of `docs/photos-online-library.md` has the loop.

## Search captures

The online search screen has 32 captures: ten states, each at 390 × 844 and at 320 × 480 (a short phone) in the Day theme, and at 390 × 844 in the Evening theme. The screen names are `search-<state>`, `search-<state>-320-short` and `search-<state>-evening`, where `<state>` is one of `idle`, `results`, `no-matches`, `denied`, `preview`, `cannot-confirm`, `turned-off`, `not-available`, `foreground-return`, and `albums` (with the albums group above the photos). The `albums` state also has `search-albums-320-large-text` and `search-albums-320-large-text-evening`, a 320 × 568 phone at twice the text size. They render the production `StubeApp` signed in to the synthetic account, over a fake server that answers generated pictures and canned search results, through `support/search_capture_fixture.dart`. `photos_search_capture_test.dart` renders the same scenes in every normal test run and asserts the grid columns, the reachable Back button, that no control is inactive and that every disabled field says why, that every string, id, query and request is synthetic, and that no permission or plugin channel is called.

The exporter needs the app's own assets (the Material ink shader), so run it from `clients/apps/photos`, not from `clients/`. Set `TZ=UTC` so the held time in the cannot-confirm capture reads the same on every machine:

```sh
cd clients/apps/photos
TZ=UTC PHOTOS_SCREEN_EXPORT_DIR=/tmp/photos-search-captures \
"${FLUTTER_BIN:-flutter}" test test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=search-results
```

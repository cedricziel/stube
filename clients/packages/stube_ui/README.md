# stube_ui

`stube_ui` holds Stube's Flutter design system (mobile-apps design D1, D6).

Run the workspace checks from the repository root: `make dart-check`.

Golden tests (`test/states/goldens/`) are made and compared on Linux CI with the
Flutter SDK pinned in `.github/workflows/ci.yml`, so other platforms skip them.
Regenerate them in a Linux checkout with `flutter test --update-goldens test/states/`;
a Mac renders the same layout with slightly different pixels, so a run there is a
preview, not the file to commit.

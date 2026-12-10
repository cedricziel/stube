import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_ui/stube_ui.dart';

// Goldens compare pixel for pixel, so they are made and compared on Linux CI with the pinned
// Flutter SDK (mobile-apps design D14); macOS renders the same layout to slightly different
// pixels. Other platforms skip them, unless the run updates them (`flutter test
// --update-goldens`), which writes a file a person can look at but must not commit.
final bool skipGolden = !Platform.isLinux && !autoUpdateGoldenFiles;

/// The one boundary a golden captures, so the four states are one image.
const goldenArea = Key('state components');

/// An internal problem with a trace id, so the golden shows the extension as well as the retry.
const problem = StubeProblem(
  type: 'urn:stube:problem:internal',
  title: 'Something went wrong',
  status: 500,
  detail: 'The server could not finish this request. Try again in a moment.',
  extensions: <String, Object?>{'trace_id': '0f3a9c2e'},
);

/// The four screen states stacked in one screen: offline, empty, loading and failed.
///
/// Each state sits in a bounded region the size it needs at 200% text, so the same frame shows
/// it at 100% with room to spare; text that does not fit overflows the region and fails the test
/// instead of hiding behind a golden (mobile-apps design D14).
Widget screen(ThemeData theme, double textScale) => MaterialApp(
  theme: theme,
  builder: (context, child) => MediaQuery(
    data: MediaQuery.of(context)
        .copyWith(textScaler: TextScaler.linear(textScale)),
    child: child!,
  ),
  home: Scaffold(
    body: SingleChildScrollView(
      // Unbounded height, so the boundary below is as tall as the four states and the golden
      // has no blank tail at either text scale.
      child: RepaintBoundary(
        key: goldenArea,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            StubeOfflineBanner(onRetry: () {}),
            SizedBox(
              height: 600,
              child: StubeEmptyState(
                icon: 'photos',
                title: 'No photos yet',
                description: 'Photos you back up from this phone appear here.',
                action: FilledButton(
                  onPressed: () {},
                  child: const Text('Set up backup'),
                ),
              ),
            ),
            const SizedBox(
              height: 220,
              child: StubeLoading(label: 'Loading your photos'),
            ),
            SizedBox(
              height: 680,
              child: StubeProblemView(problem: problem, onRetry: () {}),
            ),
          ],
        ),
      ),
    ),
  ),
);

/// Pumps one golden screen and compares it with the file made for the same theme and scale.
Future<void> expectGolden(
  WidgetTester tester, {
  required ThemeData theme,
  required double textScale,
  required String name,
}) async {
  tester.view.physicalSize = const Size(400, 2000);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);

  await tester.pumpWidget(screen(theme, textScale));
  // The spinner never stops, so settle a few frames instead of waiting for it to.
  for (var frame = 0; frame < 5; frame++) {
    await tester.pump(const Duration(milliseconds: 100));
  }

  await expectLater(
    find.byKey(goldenArea),
    matchesGoldenFile('goldens/$name.png'),
  );
}

void main() {
  testWidgets(
    'state_components_light_1x',
    (tester) => expectGolden(
      tester,
      theme: StubeTheme.light(),
      textScale: 1,
      name: 'state_components_light_1x',
    ),
    skip: skipGolden,
  );

  testWidgets(
    'state_components_light_2x',
    (tester) => expectGolden(
      tester,
      theme: StubeTheme.light(),
      textScale: 2,
      name: 'state_components_light_2x',
    ),
    skip: skipGolden,
  );

  testWidgets(
    'state_components_dark_1x',
    (tester) => expectGolden(
      tester,
      theme: StubeTheme.dark(),
      textScale: 1,
      name: 'state_components_dark_1x',
    ),
    skip: skipGolden,
  );

  testWidgets(
    'state_components_dark_2x',
    (tester) => expectGolden(
      tester,
      theme: StubeTheme.dark(),
      textScale: 2,
      name: 'state_components_dark_2x',
    ),
    skip: skipGolden,
  );
}

import 'dart:async';

import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../support/bundled_font.dart';
import 'host_app.dart';

/// A page opened from another one, on a narrow phone.
Future<void> _opened(
  WidgetTester tester,
  PreferredSizeWidget bar, {
  double textScale = 1,
}) async {
  tester.view.physicalSize = const Size(320, 640);
  tester.view.devicePixelRatio = 1;
  tester.platformDispatcher.textScaleFactorTestValue = textScale;
  addTearDown(tester.view.reset);
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  await tester.pumpWidget(app(const Scaffold()));
  unawaited(
    tester
        .state<NavigatorState>(find.byType(Navigator))
        .push(
          MaterialPageRoute<void>(
            builder: (_) => Scaffold(appBar: bar, body: const Text('body')),
          ),
        ),
  );
  await tester.pumpAndSettle();
}

/// [words] stand at their own size inside the bar, above the page.
void _inTheBar(WidgetTester tester, String words) {
  final text = find.text(words);
  final bar = tester.getRect(find.byType(AppBar));
  final shown = tester.getRect(text);
  expect(shown.height, closeTo(tester.getSize(text).height, 0.1));
  expect(shown.top, greaterThanOrEqualTo(bar.top));
  expect(shown.bottom, lessThanOrEqualTo(bar.bottom));
  expect(
    tester.getTopLeft(find.text('body')).dy,
    greaterThanOrEqualTo(bar.bottom),
  );
}

bool _cut(WidgetTester tester, String words) => tester
    .renderObject<RenderParagraph>(
      find.descendant(of: find.text(words), matching: find.byType(RichText)),
    )
    .didExceedMaxLines;

void main() {
  setUpAll(loadBundledFont);

  const long = 'Von einem anderen Gerät beenden';

  for (final scale in [1.0, 1.3, 2.0]) {
    testWidgets('a_long_title_is_whole_on_two_lines_at_${scale}x', (
      tester,
    ) async {
      await _opened(tester, const StubeAppBar(title: long), textScale: scale);
      expect(find.byType(BackButton), findsOneWidget);
      expect(_cut(tester, long), isFalse);
      _inTheBar(tester, long);
      expect(tester.takeException(), isNull);
    });

    testWidgets('a_long_name_has_two_lines_over_its_count_at_${scale}x', (
      tester,
    ) async {
      const name = 'Unser langer Sommer am See mit der ganzen Familie';
      await _opened(
        tester,
        StubePageBar(
          title: name,
          subtitle: '12 items',
          backLabel: 'Back',
          onBack: () {},
        ),
        textScale: scale,
      );
      expect(
        tester.getSize(find.text(name)).height,
        greaterThan(tester.getSize(find.text('12 items')).height * 1.5),
      );
      _inTheBar(tester, name);
      _inTheBar(tester, '12 items');
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('a_title_beside_a_close_button_and_an_action_is_whole', (
    tester,
  ) async {
    const words = 'Einstellungen der Sicherung';
    await _opened(
      tester,
      StubeAppBar(
        title: words,
        leading: const CloseButton(),
        actions: [
          IconButton(onPressed: () {}, icon: const Icon(Icons.more_vert)),
        ],
      ),
      textScale: 1.3,
    );
    expect(find.byType(CloseButton), findsOneWidget);
    expect(find.byType(BackButton), findsNothing);
    expect(_cut(tester, words), isFalse);
    _inTheBar(tester, words);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a_title_that_fits_only_without_bold_text_takes_two_lines', (
    tester,
  ) async {
    // 231 px in the normal weight and 234 in bold, in 232 px of room.
    const words = 'Geteilte Fotos ansehen';
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(boldText: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await _opened(tester, const StubeAppBar(title: words));
    expect(_cut(tester, words), isFalse);
    _inTheBar(tester, words);
  });

  testWidgets('a_grown_bar_keeps_room_above_and_below_its_words', (
    tester,
  ) async {
    await _opened(tester, const StubeAppBar(title: long), textScale: 2);
    final bar = tester.getRect(find.byType(AppBar));
    final words = tester.getRect(find.text(long));
    final room = StubeTheme.light().extension<StubeTokens>()!.space1;
    expect(bar.height, greaterThan(kToolbarHeight));
    expect(words.top - bar.top, greaterThanOrEqualTo(room));
    expect(bar.bottom - words.bottom, greaterThanOrEqualTo(room));
  });

  testWidgets('a_short_title_keeps_the_bar_low', (tester) async {
    await _opened(
      tester,
      const StubeAppBar(title: 'Open a link'),
      textScale: 2,
    );
    expect(tester.getSize(find.byType(AppBar)).height, kToolbarHeight);
  });
}

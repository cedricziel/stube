// While Search is off, the field is disabled and Material draws its helper text in the disabled
// style, which is dimmer than body text. The reason is therefore also stated, at full contrast, in
// the notice under the field. These tests read the real rendered colours in Day and in Evening
// (WCAG AA, 4.5:1 for text) so that the notice stays the readable explanation.

import 'dart:math' as math;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/search_capture_fixture.dart';
import 'support/search_session.dart';

const _aa = 4.5;

double _channel(double value) => value <= 0.03928
    ? value / 12.92
    : math.pow((value + 0.055) / 1.055, 2.4).toDouble();

double _luminance(Color color) =>
    0.2126 * _channel(color.r) +
    0.7152 * _channel(color.g) +
    0.0722 * _channel(color.b);

/// The WCAG contrast ratio of [foreground], blended over [background] when translucent.
double contrastRatio(Color foreground, Color background) {
  final shown = Color.alphaBlend(foreground, background);
  final a = _luminance(shown);
  final b = _luminance(background);
  return (math.max(a, b) + 0.05) / (math.min(a, b) + 0.05);
}

/// The notice that says why Search is off, per disabled state.
const _notice = {
  SearchCaptureState.notAvailable:
      "Search isn't available on this server right now",
  SearchCaptureState.cannotConfirm: "Can't check whether search is available",
  SearchCaptureState.foregroundReturn: 'Checking search',
};

void main() {
  late SignedInSearch app;
  setUp(() async => app = await SignedInSearch.create());
  tearDown(() => app.dispose());

  /// The colour [text] is painted in and the colour behind it, as rendered.
  ({Color text, Color behind}) paint(WidgetTester tester, String text) {
    final finder = find.text(text);
    expect(finder, findsOneWidget, reason: text);
    final element = tester.element(finder);
    final style = DefaultTextStyle.of(element).style
        .merge(tester.widget<Text>(finder).style);
    return (
      text: style.color!,
      behind: Theme.of(element).scaffoldBackgroundColor,
    );
  }

  for (final evening in [false, true]) {
    for (final entry in _notice.entries) {
      testWidgets('photos_search_disabled_reason_is_readable_${entry.key.slug}_'
          '${evening ? 'evening' : 'day'}', (tester) async {
        final scene = SearchCaptureScene(
          app,
          SearchCapture(entry.key, evening: evening),
        );
        await scene.show(tester);
        expect(
          tester.widget<TextField>(find.byType(TextField)).enabled,
          isFalse,
          reason: 'Search is off, so the field is disabled',
        );

        final notice = paint(tester, entry.value);
        await scene.release(tester);
        expect(
          contrastRatio(notice.text, notice.behind),
          greaterThanOrEqualTo(_aa),
          reason: '"${entry.value}" must be readable',
        );
      });
    }
  }

  test('the contrast function tells body text from disabled text', () {
    for (final theme in [StubeTheme.light(), StubeTheme.dark()]) {
      final scheme = theme.colorScheme;
      expect(
        contrastRatio(scheme.onSurface, scheme.surface),
        greaterThanOrEqualTo(_aa),
        reason: 'body text is readable in ${scheme.brightness.name}',
      );
      expect(
        contrastRatio(scheme.onSurface.withValues(alpha: 0.38), scheme.surface),
        lessThan(_aa),
        reason: 'Material disabled text, 38% of the ink, fails AA',
      );
    }
  });
}

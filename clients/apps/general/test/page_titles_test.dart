// A long page title stands on two lines in the bar, also in large text.
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:general/mac_remote_stop.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/bundled_font.dart';

void main() {
  setUpAll(loadBundledFont);

  for (final scale in [1.0, 1.3, 2.0]) {
    testWidgets('a_german_page_title_is_whole_at_${scale}x', (t) async {
      t.view.physicalSize = const Size(390, 844);
      t.view.devicePixelRatio = 1;
      t.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(t.view.reset);
      addTearDown(t.platformDispatcher.clearTextScaleFactorTestValue);
      await t.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: StubeLanguageScope(
            language: StubeLanguage.german,
            chosen: StubeLanguage.german,
            child: StubeTranslated(
              child: MacRemoteStopPage(
                folder: 'Reise',
                others: const [],
                allow: (_) {},
                cancel: () {},
              ),
            ),
          ),
        ),
      );

      final title = find.descendant(
        of: find.byType(AppBar),
        matching: find.text('Von einem anderen Gerät beenden'),
      );
      final line = t.renderObject<RenderParagraph>(
        find.descendant(of: title, matching: find.byType(RichText)),
      );
      expect(line.didExceedMaxLines, isFalse);
      expect(
        t.getRect(title).bottom,
        lessThanOrEqualTo(t.getRect(find.byType(AppBar)).bottom),
      );
      expect(t.takeException(), isNull);
    });
  }
}

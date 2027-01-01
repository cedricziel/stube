import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../support/bundled_font.dart';
import 'host_app.dart';

void main() {
  setUpAll(loadBundledFont);

  testWidgets('progress_row_reports_value_to_semantics', (tester) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(
      app(
        const StubeProgressRow(
          label: 'Backing up',
          done: 4,
          total: 10,
          detail: 'IMG_0042.HEIC',
        ),
      ),
    );

    expect(
      tester.getSemantics(find.byType(StubeProgressRow)),
      isSemantics(label: 'Backing up', value: '40%'),
    );
    // The visible text is decoration; the announcement above already carries it.
    expect(find.text('IMG_0042.HEIC'), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('progress_row_without_total_is_indeterminate', (tester) async {
    final semantics = tester.ensureSemantics();
    for (final total in <int?>[null, 0]) {
      await tester.pumpWidget(
        app(StubeProgressRow(label: 'Scanning', done: 3, total: total)),
      );

      final bar = tester.widget<LinearProgressIndicator>(
        find.byType(LinearProgressIndicator),
      );
      expect(bar.value, isNull, reason: 'total $total');
      expect(find.textContaining('%'), findsNothing);
      // No percentage to read: the label alone, never "0%".
      final node = tester.getSemantics(find.byType(StubeProgressRow));
      expect(node.label, 'Scanning');
      expect(node.value, '');
    }
    semantics.dispose();
  });

  testWidgets('progress_row_keeps_a_long_label_off_the_share', (tester) async {
    await tester.pumpWidget(
      app(
        const SizedBox(
          width: 220,
          child: StubeProgressRow(
            label: 'Uploading goes on where it stopped before',
            done: 2,
            total: 10,
          ),
        ),
      ),
    );

    final label = tester.getRect(find.textContaining('Uploading goes on'));
    final share = tester.getRect(find.text('20%'));
    expect(share.left - label.right, greaterThanOrEqualTo(8));
  });

  testWidgets('progress_row_shows_the_share_and_clamps_it', (tester) async {
    await tester.pumpWidget(
      app(const StubeProgressRow(label: 'Uploading', done: 12, total: 10)),
    );

    expect(find.text('100%'), findsOneWidget);
    final bar = tester.widget<LinearProgressIndicator>(
      find.byType(LinearProgressIndicator),
    );
    expect(bar.value, 1);
  });

  testWidgets('a_long_second_line_takes_two_lines', (tester) async {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    const detail = 'Wartet auf WLAN. Tippe, um Geteilte Fotos zu öffnen.';
    await tester.pumpWidget(
      app(
        const Scaffold(
          body: StubeProgressRow(
            label: 'Upload',
            done: 1,
            total: 4,
            detail: detail,
          ),
        ),
      ),
    );

    final line = tester.renderObject<RenderParagraph>(
      find.descendant(of: find.text(detail), matching: find.byType(RichText)),
    );
    expect(line.didExceedMaxLines, isFalse);
  });
}

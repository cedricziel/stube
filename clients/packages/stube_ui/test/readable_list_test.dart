import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  for (final (width, left) in [(360.0, 0.0), (1200.0, 240.0)]) {
    testWidgets(
      'a_page_of_${width.round()}_is_readable_and_clear_of_the_system',
      (tester) async {
        tester.view.physicalSize = Size(width, 600);
        tester.view.devicePixelRatio = 1;
        tester.view.padding = const FakeViewPadding(top: 20, bottom: 34);
        addTearDown(tester.view.reset);
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            home: const Material(
              child: StubeReadableList(
                children: [
                  SizedBox(key: ValueKey('first'), height: 500),
                  SizedBox(key: ValueKey('last'), height: 500),
                ],
              ),
            ),
          ),
        );
        final first = tester.getRect(find.byKey(const ValueKey('first')));
        expect(first.topLeft, Offset(left, 20));
        expect(first.width, width - 2 * left);

        await tester.drag(find.byType(ListView), const Offset(0, -2000));
        await tester.pumpAndSettle();
        final last = tester.getRect(find.byKey(const ValueKey('last')));
        expect(last.bottom, 600 - 34);
      },
    );
  }
}

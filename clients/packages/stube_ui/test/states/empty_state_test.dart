import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  for (final dark in [false, true]) {
    testWidgets(
      'empty_state_scrolls_instead_of_overflowing_in_a_short_region_at_text_scale_2_${dark ? 'evening' : 'day'}',
      (tester) async {
        await tester.pumpWidget(
          MaterialApp(
            theme: dark ? StubeTheme.dark() : StubeTheme.light(),
            builder: (context, child) => MediaQuery(
              data: MediaQuery.of(context)
                  .copyWith(textScaler: const TextScaler.linear(2)),
              child: child!,
            ),
            home: Scaffold(
              body: SizedBox(
                width: 300,
                height: 120,
                child: StubeEmptyState(
                  title: 'Nothing here yet',
                  description: 'Photos that match will show up here.',
                  action: FilledButton(
                    onPressed: () {},
                    child: const Text('Retry'),
                  ),
                ),
              ),
            ),
          ),
        );

        expect(tester.takeException(), isNull);
        expect(find.byType(SingleChildScrollView), findsOneWidget);
        await tester.drag(
          find.byType(SingleChildScrollView),
          const Offset(0, -300),
        );
        await tester.pump();
        expect(
          find.text('Retry'),
          findsOneWidget,
          reason: 'reachable by scrolling',
        );
      },
    );
  }

  testWidgets(
    'empty_state_in_an_unbounded_height_is_not_wrapped_in_a_scroll_view',
    (tester) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: const Scaffold(
            body: SingleChildScrollView(
              child: StubeEmptyState(title: 'Nothing'),
            ),
          ),
        ),
      );
      expect(find.byType(SingleChildScrollView), findsOneWidget);
    },
  );
}

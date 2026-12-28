import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  Future<void> show(WidgetTester tester, int count) => tester.pumpWidget(
    MaterialApp(
      theme: StubeTheme.light(),
      home: Scaffold(
        body: StubeCountBadge(count: count, child: const StubeIcon('bell')),
      ),
    ),
  );

  testWidgets('nothing_is_shown_below_one', (tester) async {
    await show(tester, 0);
    expect(find.byType(Badge), findsNothing);
    expect(find.byType(StubeIcon), findsOneWidget);
  });

  testWidgets('shows_the_number_up_to_99', (tester) async {
    await show(tester, 99);
    expect(find.text('99'), findsOneWidget);
  });

  testWidgets('shows_99_plus_from_100', (tester) async {
    await show(tester, 100);
    expect(find.text('99+'), findsOneWidget);
  });
}

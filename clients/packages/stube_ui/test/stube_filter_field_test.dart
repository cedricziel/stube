import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  testWidgets('a_slim_field_is_lower_and_has_a_search_icon', (tester) async {
    final text = TextEditingController();
    addTearDown(text.dispose);
    Future<Size> show({required bool slim}) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: StubeFilterField(
              controller: text,
              label: 'Filter',
              clearTooltip: 'Clear',
              onChanged: () {},
              slim: slim,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      return tester.getSize(find.byType(TextField));
    }

    final usual = await show(slim: false);
    expect(
      find.byWidgetPredicate((w) => w is StubeIcon && w.name == 'search'),
      findsNothing,
    );
    final slim = await show(slim: true);
    expect(
      find.byWidgetPredicate((w) => w is StubeIcon && w.name == 'search'),
      findsOneWidget,
    );
    expect(slim.height, lessThanOrEqualTo(usual.height));
    expect(slim.height, greaterThanOrEqualTo(48));
  });
}

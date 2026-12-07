import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'host_app.dart';

void main() {
  testWidgets('settings_switch_tile_toggles_and_has_semantics', (tester) async {
    final semantics = tester.ensureSemantics();
    var value = false;
    await tester.pumpWidget(
      app(
        Scaffold(
          body: StatefulBuilder(
            builder: (context, setState) => StubeSwitchTile(
              title: 'Back up over Wi-Fi only',
              subtitle: 'Mobile data stays untouched.',
              value: value,
              onChanged: (next) => setState(() => value = next),
            ),
          ),
        ),
      ),
    );

    // One semantics node for the whole row: its label, its description and its state.
    expect(
      tester.getSemantics(find.byType(StubeSwitchTile)),
      isSemantics(
        label: 'Back up over Wi-Fi only\nMobile data stays untouched.',
        hasToggledState: true,
        isToggled: false,
      ),
    );

    await tester.tap(find.byType(Switch));
    await tester.pumpAndSettle();

    expect(value, isTrue);
    expect(
      tester.getSemantics(find.byType(StubeSwitchTile)),
      isSemantics(isToggled: true),
    );
    semantics.dispose();
  });

  testWidgets('settings_value_tile_opens_its_screen', (tester) async {
    var opened = 0;
    await tester.pumpWidget(
      app(
        Scaffold(
          body: StubeValueTile(
            title: 'Storage',
            value: '2.1 GB of 10 GB',
            icon: 'files',
            onTap: () => opened++,
          ),
        ),
      ),
    );

    expect(find.text('2.1 GB of 10 GB'), findsOneWidget);
    await tester.tap(find.text('Storage'));
    expect(opened, 1);
  });
}
